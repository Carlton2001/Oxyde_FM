"""Repeat native engine and worker requests on isolated, verified release copies."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import statistics
import struct
import subprocess
import tempfile
import zipfile
import zlib

import release_check
from perf_protocol import WINDOWS, context, digest, environment, order, require, validate_versions
from release_probe import PROBE

WORKERS = ("list", "image", "office")
ENGINES = ("copy-small", "copy-large", "search", "compress", "extract")
SCENARIOS = WORKERS + ENGINES
COUNT = 10_000
MIB = 1 << 20


def png():
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

    header = struct.pack(">IIBBBBB", 2, 1, 8, 6, 0, 0, 0)
    row = bytes([0] + [11, 22, 33, 255] * 2)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(row, 0)) + chunk(b"IEND", b""))


def package(path, entries):
    with zipfile.ZipFile(path, "x") as archive:
        for name, data in entries.items():
            entry = zipfile.ZipInfo(name, (2020, 1, 1, 0, 0, 0))
            entry.create_system = 3
            entry.external_attr = 0o100644 << 16
            archive.writestr(entry, data)


def corpus(base, scenarios):
    inputs = {}
    if "list" in scenarios:
        inputs["list"] = base / "sample.zip"
        package(inputs["list"], {"sample.txt": b"oxyde"})
    if "office" in scenarios:
        inputs["office"] = base / "sample.docx"
        package(inputs["office"], {"word/document.xml": (
            b'<w:document xmlns:w="w"><w:body><w:p><w:r><w:t>oxyde-needle</w:t>'
            b'</w:r></w:p></w:body></w:document>')})
    if "image" in scenarios:
        inputs["image"] = base / "sample.png"
        inputs["image"].write_bytes(png())
    if {"copy-small", "search"} & set(scenarios):
        folder = base / "small"
        folder.mkdir()
        for i in range(COUNT):
            word = "oxyde-needle" if i % 100 == 0 else "ordinary"
            (folder / f"{i:05}.txt").write_bytes(f"{i:05} {word}\n".encode().ljust(128))
        inputs["copy-small"] = inputs["search"] = folder
    if "copy-large" in scenarios:
        inputs["copy-large"] = base / "large.bin"
        block = hashlib.shake_256(b"oxyde-lot-0").digest(MIB)
        with inputs["copy-large"].open("xb") as stream:
            for _ in range(1024):
                stream.write(block)
    if {"compress", "extract"} & set(scenarios):
        entries = {f"{i:03}.txt": (f"line {i:03}\n".encode() * 512) for i in range(128)}
        folder = base / "archive"
        folder.mkdir()
        for name, data in entries.items():
            (folder / name).write_bytes(data)
        inputs["compress"] = folder
        inputs["extract"] = base / "input.zip"
        package(inputs["extract"], entries)
    return inputs


def manifest(path):
    require(not path.is_symlink(), f"unexpected link: {path}")
    if path.is_file():
        return {path.name: digest(path)}

    def entry(child):
        require(child.is_file() and not child.is_symlink(), f"unexpected entry: {child}")
        return child.name, digest(child)

    # All fixtures are flat. Finish every read before starting another probe.
    children = list(path.iterdir())
    if WINDOWS and len(children) >= 1000:
        with ThreadPoolExecutor(max_workers=8) as pool:
            return dict(pool.map(entry, children))
    return dict(map(entry, children))


def verify(scenario, dest, expected):
    if scenario == "compress":
        with zipfile.ZipFile(dest) as archive:
            members = [item for item in archive.infolist() if not item.is_dir()]
            actual = {item.filename: hashlib.sha256(archive.read(item)).hexdigest() for item in members}
            require(len(members) == len(expected) and
                    actual == {"archive/" + k: v for k, v in expected.items()}, "wrong ZIP contents")
    elif scenario in ("copy-small", "copy-large", "extract"):
        if scenario == "copy-small":
            require([child.name for child in dest.iterdir()] == ["small"], "wrong copy root")
            dest = dest / "small"
        require(manifest(dest) == expected, f"wrong {scenario} contents")


def throughput(scenario, ms):
    size = {"copy-small": COUNT * 128, "copy-large": 1024 * MIB, "search": COUNT * 128,
            "compress": 128 * 4096, "extract": 128 * 4096}[scenario]
    return size / MIB * 1000 / ms


def run_once(client, scenario, source, expected, temp):
    with tempfile.TemporaryDirectory(dir=temp) as work:
        work = Path(work)
        dest = work / ("output.zip" if scenario == "compress" else "output")
        if scenario not in ("compress", "extract"):
            dest.mkdir()
        env = dict(os.environ, TEMP=str(work), TMP=str(work), TMPDIR=str(work))
        with tempfile.TemporaryDirectory(dir=client.parent, prefix="profile-") as profile:
            # The executable selects portable mode only beside a directory named data.
            data = client.parent / "data"
            Path(profile).rename(data)
            try:
                result = subprocess.run([client, scenario, source, dest], cwd=work, env=env,
                                        capture_output=True, timeout=600, check=False)
            finally:
                data.rename(profile)
        require(result.returncode == 0, f"{scenario} exited {result.returncode}: {result.stderr!r}")
        ns, first, second = map(int, result.stdout.split())
        require(ns > 0 and first > 0, f"invalid probe output: {result.stdout!r}")
        verify(scenario, dest, expected)
        names = ("job_peak_bytes", "max_process_commit_bytes") if WINDOWS else (
            "parent_peak_rss_bytes", "child_peak_rss_bytes")
        metrics = {"ms": ns / 1e6, names[0]: first}
        if second:
            metrics[names[1]] = second
        if scenario in ENGINES:
            metrics["mib_per_s"] = throughput(scenario, metrics["ms"])
        return metrics


def stats(values):
    require(len(values) == 7, "expected seven timed samples")
    middle = statistics.median(values)
    mad = statistics.median(abs(v - middle) for v in values)
    return {"median": middle, "mad": mad, "mad_pct": 100 * mad / middle}


def summarize(rows, labels):
    summary = {}
    require(all(row["metrics"].keys() == rows[0]["metrics"].keys() for row in rows),
            "inconsistent memory counters")
    for key in rows[0]["metrics"]:
        series = {label: stats([row["metrics"][key] for row in rows
                                if row["label"] == label and row["round"] > 0]) for label in labels}
        baseline = series[labels[0]]["median"]
        for values in series.values():
            values["change_pct"] = 100 * (values["median"] / baseline - 1)
        summary[key] = series
    return summary


def stage(directory, target):
    info = json.loads((directory / "release.json").read_text(encoding="utf-8"))
    target.mkdir()
    files = {name: entry["sha256"] for name, entry in info["artifacts"].items()}
    files[PROBE] = info["probe_sha256"]
    for name, checksum in files.items():
        require(Path(name).name == name, f"invalid artifact name: {name}")
        shutil.copy2(directory / name, target / name)
        require(digest(target / name) == checksum, f"changed artifact: {name}")
    return info


def capture(directories, output, scratch, machine_file, scenarios, *, direct=False):
    require(len(scenarios) == len(set(scenarios)), "duplicate scenario")
    require(len(directories) in (2, 3), "supply two or three releases, baseline first")
    output.mkdir(parents=True, exist_ok=False)
    require(not direct or len(directories) == 2, "--direct expects baseline and candidate")
    labels = "AC" if direct else "ABC"[:len(directories)]
    info = {**context(), "os": platform.platform(), "machine": environment(machine_file.read_text(encoding="utf-8-sig")),
            "scratch": str(scratch), "cache": "fresh portable profile, OS cache not flushed",
            "python": platform.python_version(), "zlib": zlib.ZLIB_RUNTIME_VERSION,
            "driver_sha256": digest(Path(__file__)),
            "versions": {}, "scenarios": {}}
    if direct:
        info["direct"] = True
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        base = Path(root)
        for label, directory in zip(labels, directories):
            info["versions"][label] = stage(directory, base / label)
        validate_versions(info, "rustc", "probe_source", "driver", "build")
        for version in info["versions"].values():
            release_check.validate(version)
        inputs = corpus(base, scenarios)
        with (output / "samples.jsonl").open("x", encoding="utf-8") as log:
            for scenario in scenarios:
                source = inputs[scenario]
                expected = manifest(inputs["compress"] if scenario == "extract" else source)
                original = manifest(source) if scenario == "extract" else expected
                checksum = hashlib.sha256(json.dumps(original, sort_keys=True).encode()).hexdigest()
                rows = []
                for number in range(8):
                    for label in order(labels, number):
                        metrics = run_once(base / label / PROBE, scenario, source, expected, base)
                        row = {"scenario": scenario, "label": label, "round": number, "metrics": metrics}
                        print(json.dumps(row), file=log, flush=True)
                        print(scenario, label, number, metrics, flush=True)
                        rows.append(row)
                require(manifest(source) == original, f"source changed: {scenario}")
                info["scenarios"][scenario] = {"manifest_sha256": checksum, "samples": rows,
                                                "summary": summarize(rows, labels)}
    (output / "perf.json").write_text(json.dumps(info, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("release", type=Path, nargs="+")
    parser.add_argument("--direct", action="store_true", help="compare baseline and candidate only")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, default=Path(tempfile.gettempdir()))
    parser.add_argument("--environment", type=Path, required=True)
    parser.add_argument("--scenario", action="append", choices=SCENARIOS)
    args = parser.parse_args()
    capture(args.release, args.out, args.scratch.resolve(), args.environment, args.scenario or SCENARIOS, direct=args.direct)
