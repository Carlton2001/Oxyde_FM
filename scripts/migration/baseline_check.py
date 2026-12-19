"""Recompute lot 0 build or UI statistics, returning 2 for noisy measurements."""
import argparse
import json
import math
from pathlib import Path
import statistics
import sys

import build_perf
from runtime_perf import require, summarize


def audit_build(data):
    rows = data["samples"]
    expected = [("clean", n, label) for n, label in enumerate("ABC")]
    expected += [(name, n, label) for name in build_perf.EDITS for n in range(8) for label in "AB"]
    require([(r["scenario"], r["round"], r["label"]) for r in rows] == expected, "build order")
    require(data["filters"] == build_perf.FILTERS, "unexpected test filters")
    passed = rows[0]["passed"]
    for prefix in data["filters"].values():
        require(any(name.startswith(prefix) for name in passed), f"empty filter: {prefix}")
    bins = {"oxyde", "oxyde-archive-io-worker", "oxyde-archive-list-worker"}
    if "windows" in data["rustc"]:
        bins.update({"oxyde-folder-launcher", "oxyde-image-worker"})
    metrics = {name + "_bytes" for name in bins} | {"check_s", "build_s", "tests_s", "oxyde_lib_s", "oxyde_s"}
    for row in rows:
        require(row["metrics"].keys() == metrics, "missing build metric")
        require(all(0 < x < math.inf for x in row["metrics"].values()), "bad build metric")
    summary = build_perf.summarize(rows)
    require(summary == data["summary"], "wrong build summary")
    for name, group in summary.items():
        for key in metrics:
            yield name, key, [series[key] for series in group.values()]


def audit_ui(data, logs):
    versions = data["versions"]
    require(set(versions) == {"A", "B"} and versions["A"] == versions["B"], "different UI binaries")
    require(versions["A"]["artifacts"] and data["manifest_sha256"], "missing UI evidence")
    require(set(data["scenarios"]) == {"first", "relaunch"}, "missing launch")
    dimensions = set()
    for name, record in data["scenarios"].items():
        rows = record["samples"]
        require([(row["round"], row["label"]) for row in rows] ==
                [(n, label) for n in range(8) for label in "AB"], "UI order")
        for row in rows:
            path = logs / f"{row['round']}-{row['label']}-{name}.json"
            raw = json.loads(path.read_text(encoding="utf-8"))
            frames = raw.pop("scroll_ms")
            require(len(frames) == 24 and all(0 < x < math.inf for x in frames), "invalid frames")
            require(set(raw) == {"ready_ms", "preview_ms", "peak_bytes", "width", "height"}
                    and all(0 < x < math.inf for x in raw.values()), "invalid UI metrics")
            dimensions.add((raw["width"], raw["height"]))
            require(dict(**raw, frame_ms=statistics.median(frames), slowest_ms=max(frames)) ==
                    row["metrics"], "different frame log")
        summary = summarize(rows, "AB")
        require(record["summary"] == summary, "wrong UI summary")
        for metric, series in summary.items():
            yield name, metric, list(series.values())
    require(len(dimensions) == 1, "window size changed")


def read(path):
    data = json.loads(path.read_text(encoding="utf-8"))
    require(data["machine"].strip() and data["driver"], "missing environment")
    records = audit_build(data) if "edits" in data else audit_ui(data, path.parent / "logs")
    return data, {(name, key): series for name, key, series in records}


def audit(path, previous=None, inventory=None):
    data, records = read(path)
    builds = "edits" in data
    if inventory:
        require(builds, "test inventory is for build captures")
        tests = json.loads(inventory.read_text(encoding="utf-8"))
        require(data["sha"] == tests["sha"] and data["rustc"].strip() == tests["toolchain"].strip(),
                "different inventory revision or toolchain")
        expected = sorted(row["name"] for target in tests["targets"] for row in target["tests"]
                          if row["result"] == "ok" and row["name"].startswith(tuple(data["filters"].values())))
        require(data["samples"][0]["passed"] == expected, "different tests in native inventory")
    if previous:
        old, before = read(previous)
        for field in data.keys() | old.keys():
            if field not in ("scenarios", "samples", "summary"):
                require(data[field] == old[field], f"different {field} between runs")
        require(before.keys() == records.keys(), "different metrics")
        if builds:
            require(old["samples"][0]["passed"] == data["samples"][0]["passed"], "different tests")
    noise = {}
    for (name, key), series in records.items():
        threshold = 10 if builds else 5
        drift = max(max(s["mad_pct"], abs(100 * (s["median"] / series[0]["median"] - 1)))
                    for s in series)
        if previous:
            for now, then in zip(series, before[name, key], strict=True):
                if key in ("width", "height"):
                    require(now["median"] == then["median"], "window size changed between runs")
                drift = max(drift, abs(100 * (now["median"] / then["median"] - 1)))
        if drift > threshold:
            noise[f"{name}/{key}"] = round(drift, 2)
    return noise


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("perf", type=Path)
    parser.add_argument("--previous", type=Path)
    parser.add_argument("--inventory", type=Path)
    try:
        args = parser.parse_args()
        alerts = audit(args.perf, args.previous, args.inventory)
        print(json.dumps(alerts, indent=2, sort_keys=True))
        sys.exit(2 if alerts else 0)
    except (OSError, KeyError, TypeError, ValueError, AttributeError, ZeroDivisionError) as error:
        sys.exit(f"invalid capture: {error}")
