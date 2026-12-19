"""Verify a lot 0 A/B repeat. Exit 2 if a valid series needs recalibration."""
import argparse
import json
import math
from pathlib import Path
import sys

from runtime_perf import ENGINES, SCENARIOS, WORKERS, require, summarize


def audit(data, scenarios=SCENARIOS, previous=None):
    versions = data["versions"]
    require(set(versions) == {"A", "B"} and versions["A"] == versions["B"],
            "lot 0 requires two copies of the same build")
    build = versions["A"]
    require(data["machine"].strip() and build["sha"] and build["lock"], "missing environment")
    windows = "windows" in build["rustc"]
    suffix = ".exe" if windows else ""
    files = {"oxyde", "oxyde-archive-io-worker", "oxyde-archive-list-worker"}
    if windows:
        files.update({"oxyde-image-worker", "oxyde-folder-launcher"})
    required = {name + suffix for name in files}
    if windows:
        required.update({"pdfium.dll", "oxyde_file_dialog.dll"})
    require(set(build["artifacts"]) == required, "wrong release files")
    for name, file in build["artifacts"].items():
        require(file["imports"] and file["size"] > 0 and file["sha256"], f"missing evidence: {name}")
    require(set(data["scenarios"]) == set(scenarios), "scenario set mismatch")
    if previous is not None:
        audit(previous, previous["scenarios"].keys())
        for field in ("versions", "machine", "os", "driver_sha256", "scratch", "cache", "python", "zlib"):
            require(data[field] == previous[field], f"different {field} between runs")
    alerts = {}
    for name, record in data["scenarios"].items():
        rows = record["samples"]
        order = [(n, label) for n in range(8) for label in ("A", "B")]
        require([(row["round"], row["label"]) for row in rows] == order,
                f"{name}: expected warm-up and seven alternating pairs")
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
            require(row["scenario"] == name and row["metrics"].keys() == expected
                    and all(math.isfinite(x) and x > 0 for x in row["metrics"].values()),
                    f"{name}: invalid measurement")
        summary = summarize(rows, ["A", "B"])
        require(record["manifest_sha256"] and summary == record["summary"], f"{name}: invalid summary")
        if previous is not None:
            old = previous["scenarios"][name]
            require(old["manifest_sha256"] == record["manifest_sha256"], f"{name}: corpus changed")
        for metric, series in summary.items():
            a, b = series["A"], series["B"]
            drift = [abs(b["change_pct"]), a["mad_pct"], b["mad_pct"]]
            if previous is not None:
                for label in ("A", "B"):
                    baseline = old["summary"][metric][label]["median"]
                    drift.append(abs(100 * (series[label]["median"] / baseline - 1)))
            if max(drift) > 5:
                alerts.setdefault(name, []).append(metric)
    return alerts


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("perf", type=Path)
    parser.add_argument("--scenario", action="append", choices=SCENARIOS)
    parser.add_argument("--previous", type=Path, help="another run with the same driver and environment")
    args = parser.parse_args()
    try:
        data = json.loads(args.perf.read_text(encoding="utf-8"))
        previous = json.loads(args.previous.read_text(encoding="utf-8")) if args.previous else None
        alerts = audit(data, args.scenario or SCENARIOS, previous)
        print(f"{data['versions']['A']['sha']}: {len(data['scenarios'])} scenarios")
        for name, metrics in alerts.items():
            print(f"{name}: repeat or stabilize {', '.join(metrics)}")
        sys.exit(2 if alerts else 0)
    except (OSError, KeyError, TypeError, ValueError) as error:
        sys.exit(f"invalid capture: {error}")
