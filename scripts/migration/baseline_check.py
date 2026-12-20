"""Validate build or UI repeats and comparisons."""
import argparse
import json
import math
from pathlib import Path
import statistics
import sys

import build_perf
from perf_protocol import bins, compare_rows, comparison_labels, order, require, schedule, valid_metrics, validate_versions
from runtime_perf import summarize
from ui_perf import errors, frame_metrics


def audit_build(data, scenario=None):
    rows = data["samples"]
    legacy = "protocol" not in data
    labels = "AB" if legacy else validate_versions(data)
    expected = ([("clean", n, label) for n, label in enumerate("ABC")] if legacy else
                [("clean", n, label) for n in range(3) for label in order(labels, n)])
    require(data.get("scope") == scenario, "incremental scope mismatch")
    if scenario:
        require(not legacy and scenario in build_perf.EDITS, "unknown incremental scenario")
        expected = [("seed", 0, label) for label in labels]
    cases = [scenario] if scenario else build_perf.EDITS
    expected += [(name, n, label) for name in cases for n, label in schedule(labels, legacy)]
    require([(r["scenario"], r["round"], r["label"]) for r in rows] == expected, "build order")
    require(data["filters"] == build_perf.FILTERS, "unexpected test filters")
    passed = rows[0]["passed"]
    for prefix in data["filters"].values():
        require(any(name.startswith(prefix) for name in passed), f"empty filter: {prefix}")
    windows = "windows" in data["rustc"]
    metrics = {name + "_bytes" for name in bins(windows)}
    metrics.update({"check_s", "build_s", "tests_s", "oxyde_lib_s", "oxyde_s"})
    if not legacy:
        edits = {k: v.format(os="windows" if windows else "linux") for k, v in build_perf.LAYOUT["edits"].items()}
        require(data["edits"] == edits and data["cargo"] and data["profile"], "wrong build inputs")
    for row in rows:
        require(valid_metrics(row["metrics"], metrics), "bad build metric")
    summary = build_perf.summarize(rows, paired=not legacy)
    require(summary == data["summary"], "wrong build summary")
    for name, group in summary.items():
        for key in metrics:
            yield name, key, [series[key] for series in group.values()]


def audit_ui(data, logs):
    versions = data["versions"]
    legacy = "protocol" not in data
    if legacy:
        labels = "AB"
        require(set(versions) == set(labels) and versions["A"] == versions["B"], "different UI binaries")
    else:
        labels = validate_versions(data, "rustc", "probe", "driver", "command")
        require(1 <= data["refresh_hz"] <= 1000, "invalid refresh rate")
        windows = "windows" in versions["A"]["rustc"]
        files = {name + (".exe" if windows else "") for name in bins(windows)}
        if windows:
            files.add("pdfium.dll")
        for version in versions.values():
            require(version["driver"] == data["driver"] and set(version["artifacts"]) == files
                    and all(version["artifacts"].values()), "wrong UI build")
        counts = {f"{n}-{label}": errors(logs / f"{n}-{label}-application.log")
                  for n, label in schedule(labels)}
        require(counts == data["errors"] and not any(c["unexpected"] for c in counts.values()),
                "unexpected application errors or missing log evidence")
    require(versions["A"]["artifacts"] and data["manifest_sha256"], "missing UI evidence")
    require(set(data["scenarios"]) == {"first", "relaunch"}, "missing launch")
    dimensions = set()
    for name, record in data["scenarios"].items():
        rows = record["samples"]
        require([(row["round"], row["label"]) for row in rows] ==
                schedule(labels, legacy), "UI order")
        for row in rows:
            path = logs / f"{row['round']}-{row['label']}-{name}.json"
            raw = json.loads(path.read_text(encoding="utf-8"))
            if not legacy:
                for key in ("draw_ms", "scroll_ms"):
                    require(len(raw[key]) == 24 and all(0 < x < math.inf for x in raw[key]), "bad frames")
                require(frame_metrics(raw.copy(), data["refresh_hz"]) == row["metrics"], "different UI log")
                del raw["draw_ms"]
            frames = raw.pop("scroll_ms")
            require(len(frames) == 24 and all(0 < x < math.inf for x in frames), "invalid frames")
            require(set(raw) == {"ready_ms", "preview_ms", "peak_bytes", "width", "height"}
                    and all(0 < x < math.inf for x in raw.values()), "invalid UI metrics")
            dimensions.add((raw["width"], raw["height"]))
            require(not legacy or dict(**raw, frame_ms=statistics.median(frames), slowest_ms=max(frames)) ==
                    row["metrics"], "different frame log")
        summary = summarize(rows, labels)
        require(record["summary"] == summary, "wrong UI summary")
        for metric, series in summary.items():
            yield name, metric, list(series.values())
    require(len(dimensions) == 1, "window size changed")


def read(path, scenario=None):
    data = json.loads(path.read_text(encoding="utf-8"))
    require(data["machine"].strip() and data["driver"], "missing environment")
    require(not scenario or "edits" in data, "only builds have incremental scenarios")
    records = audit_build(data, scenario) if "edits" in data else audit_ui(data, path.parent / "logs")
    return data, {(name, key): series for name, key, series in records}


def grouped(data):
    if "edits" not in data:
        return {key: record["samples"] for key, record in data["scenarios"].items()}
    groups = {}
    for row in data["samples"]:
        if row["scenario"] != "seed":
            groups.setdefault(row["scenario"], []).append(row)
    return groups


def audit(path, previous=None, inventory=None, report=None, scenario=None):
    data, records = read(path, scenario)
    builds = "edits" in data
    if inventory:
        require(builds, "test inventory is for build captures")
        tests = json.loads(inventory.read_text(encoding="utf-8"))
        sha = data["versions"]["A"]["sha"] if "protocol" in data else data["sha"]
        require(sha == tests["sha"] and data["rustc"].strip() == tests["toolchain"].strip(),
                "different inventory revision or toolchain")
        expected = sorted(row["name"] for target in tests["targets"] for row in target["tests"]
                          if row["result"] == "ok" and row["name"].startswith(tuple(data["filters"].values())))
        require(data["samples"][0]["passed"] == expected, "different tests in native inventory")
    if previous:
        old, before = read(previous, scenario)
        for field in data.keys() | old.keys():
            if field not in ("scenarios", "samples", "summary", "errors"):
                require(data[field] == old[field], f"different {field} between runs")
        require(before.keys() == records.keys(), "different metrics")
        if builds:
            require(old["samples"][0]["passed"] == data["samples"][0]["passed"], "different tests")
        elif "protocol" in data:
            for field in ("width", "height"):
                require(records["first", field] == before["first", field], "window size changed between runs")
    if "protocol" in data:
        pairs = {}
        prior = grouped(old) if previous else {}
        for name, rows in grouped(data).items():
            labels = comparison_labels(data)
            values = compare_rows(rows, labels, build=builds, clean=name == "clean", previous=prior.get(name))
            pairs.update({f"{name}/{key}": result for key, result in values.items()})
        if report is not None:
            report.update(pairs)
        return {key: item["alerts"] for key, item in pairs.items() if item["alerts"]}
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
    parser.add_argument("--scenario", choices=build_perf.EDITS)
    try:
        args = parser.parse_args()
        report = {}
        alerts = audit(args.perf, args.previous, args.inventory, report, args.scenario)
        if report:
            print(json.dumps(report, indent=2))
        else:
            print("Historical protocol only; not eligible for validation.")
        print(json.dumps(alerts, indent=2, sort_keys=True))
        sys.exit(2 if alerts else 0)
    except (OSError, KeyError, TypeError, ValueError, AttributeError, ZeroDivisionError) as error:
        sys.exit(f"invalid capture: {error}")
