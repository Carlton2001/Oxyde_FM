"""Verify a repeat or a comparison against one or two references. Exit 2 if a valid series needs recalibration."""
import argparse
import json
import math
from pathlib import Path
import sys

import release_check
from perf_protocol import compare_rows, require, schedule, valid_metrics, validate_versions
from runtime_perf import ENGINES, SCENARIOS, WORKERS, summarize, throughput


def audit(data, scenarios=SCENARIOS, previous=None, report=None):
    versions = data["versions"]
    legacy = "protocol" not in data
    if legacy:
        require(set(versions) == {"A", "B"} and versions["A"] == versions["B"], "legacy repeat only")
        labels = "AB"
    else:
        labels = validate_versions(data, "rustc", "probe_source", "driver", "build")
    build = versions["A"]
    require(data["machine"].strip() and build["sha"] and build["lock"] and data["driver_sha256"],
            "missing environment")
    windows = "windows" in build["rustc"]
    for item in versions.values():
        release_check.validate(item, legacy)
    records = release_check.compare(versions, direct=labels == "AC") if "C" in labels else {}
    require(set(data["scenarios"]) == set(scenarios), "scenario set mismatch")
    if previous is not None:
        audit(previous, previous["scenarios"].keys())
        for field in (data.keys() | previous.keys()) - {"scenarios"}:
            require(data[field] == previous[field], f"different {field} between runs")
    alerts = {}
    for name, record in data["scenarios"].items():
        rows = record["samples"]
        order = schedule(labels, legacy)
        require([(row["round"], row["label"]) for row in rows] == order,
                f"{name}: unexpected measurement order")
        expected = {"ms"}
        if windows:
            expected.update({"job_peak_bytes", "max_process_commit_bytes"})
        else:
            expected.add("parent_peak_rss_bytes")
            if name in WORKERS or name in ("compress", "extract"):
                expected.add("child_peak_rss_bytes")
        if name in ENGINES:
            expected.add("mib_per_s")
        for row in rows:
            require(row["scenario"] == name and valid_metrics(row["metrics"], expected),
                    f"{name}: invalid measurement")
            if name in ENGINES:
                require(math.isclose(throughput(name, row["metrics"]["ms"]), row["metrics"]["mib_per_s"]),
                        f"{name}: inconsistent throughput")
        summary = summarize(rows, labels)
        require(record["manifest_sha256"] and summary == record["summary"], f"{name}: invalid summary")
        if previous is not None:
            old = previous["scenarios"][name]
            require(old["manifest_sha256"] == record["manifest_sha256"], f"{name}: corpus changed")
        if not legacy:
            paired = compare_rows(rows, labels, previous=old["samples"] if previous else None)
            records.update({f"{name}/{key}": value for key, value in paired.items()})
            continue
        for metric, series in summary.items():
            a, b = series["A"], series["B"]
            drift = [abs(b["change_pct"]), a["mad_pct"], b["mad_pct"]]
            if previous is not None:
                for label in ("A", "B"):
                    baseline = old["summary"][metric][label]["median"]
                    drift.append(abs(100 * (series[label]["median"] / baseline - 1)))
            if max(drift) > 5:
                alerts.setdefault(name, []).append(metric)
    if report is not None:
        report.update(records)
    return {key: value["alerts"] for key, value in records.items() if value["alerts"]} or alerts


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("perf", type=Path)
    parser.add_argument("--scenario", action="append", choices=SCENARIOS)
    parser.add_argument("--previous", type=Path, help="another run with the same driver and environment")
    args = parser.parse_args()
    try:
        data = json.loads(args.perf.read_text(encoding="utf-8"))
        previous = json.loads(args.previous.read_text(encoding="utf-8")) if args.previous else None
        report = {}
        alerts = audit(data, args.scenario or SCENARIOS, previous, report)
        if report:
            print(json.dumps(report, indent=2))
        else:
            print("Historical protocol only; not eligible for validation.")
        print(f"{data['versions']['A']['sha']}: {len(data['scenarios'])} scenarios")
        for name, metrics in alerts.items():
            print(f"{name}: repeat or stabilize {', '.join(metrics)}")
        sys.exit(2 if alerts else 0)
    except (OSError, KeyError, TypeError, ValueError, AttributeError, ZeroDivisionError) as error:
        sys.exit(f"invalid capture: {error}")
