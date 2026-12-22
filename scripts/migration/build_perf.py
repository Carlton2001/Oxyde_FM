"""Time clean and incremental Cargo builds in private exports of one or three commits."""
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

from perf_protocol import LAYOUT, WINDOWS, bins, context, digest, environment, export, order, output, validate_versions, version_info

BINS = bins(WINDOWS)
EDITS = {key: value.format(os="windows" if WINDOWS else "linux") for key, value in LAYOUT["edits"].items()}
FILTERS = LAYOUT["filters"]
SUFFIX = ".exe" if WINDOWS else ""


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


def summarize(samples, paired=False):
    summary = {}
    if any(row["passed"] != samples[0]["passed"] for row in samples):
        raise ValueError("filtered test names changed")
    for row in samples:
        if row["scenario"] != "clean" and not row["round"]:
            continue
        group = summary.setdefault(row["scenario"], {})
        series = group.setdefault("all" if not paired and row["scenario"] == "clean" else row["label"], {})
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


def revisions(refs):
    commits = [version_info(ref) for ref in refs]
    if len(commits) == 1:
        commits *= 2
    elif len(commits) != 3 or commits[2] in commits[:2]:
        raise ValueError("use one SHA or baseline, previous and distinct candidate SHAs")
    return dict(zip("ABC", commits))


def collect(out, scratch, machine, refs, scenario=None):
    versions = revisions(refs)
    labels = "".join(versions)
    report = dict(**context(), versions=versions, machine=environment(machine), os=platform.platform(),
                  rustc=output("rustc", "-vV"), cargo=output("cargo", "-V"),
                  driver=digest(Path(__file__)), scratch=str(scratch), edits=EDITS, filters=FILTERS,
                  scope=scenario, profile="dev/test, incremental=1, cached dependencies, OS cache not flushed",
                  samples=[])
    validate_versions(report)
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
        # Only the last clean round seeds incremental builds. Bound disk use to three targets.
        rounds = 1 if scenario else 3
        for index in range(rounds):
            for label in order(labels, index):
                folder = Path(tmp) / label
                export(versions[label]["sha"], folder)
                record(folder, label, "seed" if scenario else "clean", index)
                if index < rounds - 1:
                    if folder.resolve().parent != Path(tmp).resolve():
                        raise ValueError("unexpected build directory")
                    shutil.rmtree(folder)
        selected = {scenario: EDITS[scenario]} if scenario else EDITS
        for scenario, source in selected.items():
            # Keep each previous module unchanged throughout subsequent scenarios.
            for index in range(8):
                for label in order(labels, index):
                    folder = Path(tmp) / label
                    path = folder / source
                    if not path.exists() and source == EDITS["native"]:
                        path = folder / LAYOUT["legacy_native"].format(os="windows" if WINDOWS else "linux")
                    if not path.exists() and source == EDITS["copy"]:
                        path = folder / "crates/oxyde-fs" / source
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
    report["summary"] = summarize(report["samples"], paired=True)
    (out / "perf.json").write_text(json.dumps(report, indent=2), encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--machine", type=Path, required=True)
    parser.add_argument("--sha", action="append")
    parser.add_argument("--scenario", choices=EDITS, help="one incremental scenario, no clean comparison")
    args = parser.parse_args()
    collect(args.out.resolve(), args.scratch.resolve(strict=True),
            args.machine.read_text(encoding="utf-8-sig").strip(), args.sha or ["HEAD"], args.scenario)
