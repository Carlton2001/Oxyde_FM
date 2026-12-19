"""Time clean and incremental Cargo builds in private exports of HEAD."""
import argparse
import json
import os
from pathlib import Path
import platform
import re
import shutil
import statistics
import subprocess
import tempfile
import time

from release_probe import ROOT, WINDOWS, BINS, digest, output

EDITS = {
    "ui": "src/ui/app/mod.rs",
    "copy": "src/systems/file_copy.rs",
    "protocol": "src/utils/archive_listing_protocol.rs",
    "native": f"src/platform/{'windows' if WINDOWS else 'linux'}_file_copy.rs",
}
FILTERS = {"oxyde_lib": "utils::archive_listing_protocol::", "oxyde": "ui::app::action_bar::"}
SUFFIX = ".exe" if WINDOWS else ""


def export(sha, folder):
    folder.mkdir()
    archive = folder / "source.tar"
    subprocess.run(["git", "archive", sha, "-o", archive], cwd=ROOT, check=True)
    subprocess.run(["tar", "-xf", archive], cwd=folder, check=True)
    archive.unlink()
    if WINDOWS:
        pdf = Path("vendor/pdfium")
        for name in ("pdfium.dll", "VERSION"):
            shutil.copyfile(ROOT / pdf / name, folder / pdf / name)
        shutil.copytree(ROOT / pdf / "licenses", folder / pdf / "licenses")
    if (folder / "target").exists():
        raise ValueError("target must be fresh")


def measure(folder, logs, label, scenario, index):
    tag = f"{scenario}-{index}-{label}"
    metrics = {}
    env = dict(os.environ, CARGO_TARGET_DIR=str(folder / "target"), CARGO_INCREMENTAL="1")

    def run(phase, cmd):
        path = logs / f"{tag}-{phase}.stdout"
        with path.open("wb") as out, path.with_suffix(".stderr").open("wb") as err:
            start = time.perf_counter()
            subprocess.run(cmd, check=True, cwd=folder, env=env, stdout=out, stderr=err)
            metrics[phase + "_s"] = time.perf_counter() - start
        return path

    print(tag, flush=True)
    opts = ["--offline", "--locked"]
    run("check", ["cargo", "check", *opts])
    run("build", ["cargo", "build", *opts, "--bins"])
    artifacts = run("tests", ["cargo", "test", *opts, "--no-run", "--lib", "--bin",
                              "oxyde", "--message-format=json"])
    programs = {}
    with artifacts.open(encoding="utf-8") as lines:
        for event in map(json.loads, lines):
            if event.get("executable") and event["profile"]["test"]:
                programs[event["target"]["name"]] = event["executable"]
    tests = []
    for name, prefix in FILTERS.items():
        path = run(name, [programs[name], prefix, "--test-threads=1"])
        passed = re.findall(r"^test (\S+) \.\.\. ok$", path.read_text(encoding="utf-8"), re.M)
        if not passed or not all(test.startswith(prefix) for test in passed):
            raise ValueError(f"invalid filtered tests in {path}")
        tests.extend(passed)
    for name in BINS:
        metrics[name + "_bytes"] = (folder / "target/debug" / (name + SUFFIX)).stat().st_size
    return dict(label=label, scenario=scenario, round=index, metrics=metrics, passed=sorted(tests))


def summarize(samples):
    summary = {}
    if any(row["passed"] != samples[0]["passed"] for row in samples):
        raise ValueError("filtered test names changed")
    for row in samples:
        if row["scenario"] != "clean" and not row["round"]:
            continue
        group = summary.setdefault(row["scenario"], {})
        series = group.setdefault("all" if row["scenario"] == "clean" else row["label"], {})
        for metric, value in row["metrics"].items():
            series.setdefault(metric, []).append(value)
    for scenario, group in summary.items():
        for series in group.values():
            for name, values in series.items():
                if len(values) != (3 if scenario == "clean" else 7) or min(values) <= 0:
                    raise ValueError(f"invalid samples: {scenario} {name}")
                median = statistics.median(values)
                mad = statistics.median(abs(value - median) for value in values)
                series[name] = dict(median=median, mad=mad, mad_pct=100 * mad / median)
    return summary


def collect(out, scratch, machine):
    sha = output("git", "rev-parse", "HEAD")
    report = dict(sha=sha, machine=machine, os=platform.platform(), rustc=output("rustc", "-vV"),
                  cargo=output("cargo", "-V"), lock=digest(ROOT / "Cargo.lock"),
                  driver=digest(Path(__file__)), scratch=str(scratch), edits=EDITS, filters=FILTERS,
                  profile="dev/test, incremental=1, cached dependencies, OS cache not flushed",
                  samples=[])
    out.mkdir(parents=True)
    logs = out / "logs"
    logs.mkdir()
    (out / "environment.json").write_text(json.dumps(report, indent=2), encoding="utf-8")

    def record(*args):
        row = measure(args[0], logs, *args[1:])
        with (out / "samples.jsonl").open("a", encoding="utf-8") as stream:
            print(json.dumps(row), file=stream)
        report["samples"].append(row)

    with tempfile.TemporaryDirectory(dir=scratch, prefix="build-") as tmp:
        for index, label in enumerate("ABC"):
            folder = Path(tmp) / label
            export(sha, folder)
            record(folder, label, "clean", index)
        for scenario, source in EDITS.items():
            # Keep each previous module unchanged throughout subsequent scenarios.
            for index in range(8):
                for label in "AB":
                    folder = Path(tmp) / label
                    path = folder / source
                    change = b"\nconst _: usize = 0;\n"
                    if index % 2:
                        original = path.read_bytes()
                        if not original.endswith(change):
                            raise ValueError("unexpected source")
                        path.write_bytes(original[:-len(change)])
                    else:
                        with path.open("ab") as stream:
                            stream.write(change)
                    record(folder, label, scenario, index)
    report["summary"] = summarize(report["samples"])
    (out / "perf.json").write_text(json.dumps(report, indent=2), encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--machine", type=Path, required=True)
    args = parser.parse_args()
    collect(args.out.resolve(), args.scratch.resolve(strict=True),
            args.machine.read_text(encoding="utf-8").strip())
