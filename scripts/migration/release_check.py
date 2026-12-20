"""Check native distribution manifests for added or lost imports, files and size growth."""
import argparse
import json
from pathlib import Path
import re
import sys

from perf_protocol import PROTOCOL, bins, limits, require


def artifacts(windows):
    names = {name + (".exe" if windows else "") for name in bins(windows)}
    if windows:
        names.update({"pdfium.dll", "oxyde_file_dialog.dll"})
    return names


def validate(build, legacy=False):
    windows = "windows" in build["rustc"]
    files = build["artifacts"]
    require(set(files) == artifacts(windows), f"wrong release files: {set(files) ^ artifacts(windows)}")
    if not legacy:
        require(build["protocol"] == PROTOCOL and re.fullmatch("[0-9a-f]{40}", build["sha"]),
                "invalid release revision or protocol")
        fields = ["lock", "dependencies", "probe_sha256", "probe_source", "driver", "layout_hash", "protocol_hash"]
        for field in fields + (["dialog_lock"] if windows else []):
            require(re.fullmatch("[0-9a-f]{64}", build[field]), f"invalid {field}")
    for name, file in files.items():
        imports = file["imports"]
        require(isinstance(imports, list) and imports and imports == sorted(set(imports))
                and all(isinstance(lib, str) and lib.strip() for lib in imports)
                and type(file["size"]) is int and file["size"] > 0 and file["sha256"]
                and (legacy or re.fullmatch("[0-9a-f]{64}", file["sha256"])), f"missing evidence: {name}")


def compare(versions, historical=False, *, direct=False):
    refs = "A" if direct else "AB"
    require(set(versions) == set(refs + "C"), "incomplete or unexpected release manifests")
    changes = {}
    candidate = versions["C"]
    for build in versions.values():
        require(("protocol" not in build) == historical, "different protocol generation")
        validate(build, historical)
    fields = ["rustc", "build"]
    if not historical:
        require(all(candidate["sha"] != versions[k]["sha"] for k in refs), "duplicate candidate revision")
        fields.extend(["dependencies", "driver", "probe_source", "layout_hash", "settings", "protocol_hash"])
        if "windows" in candidate["rustc"]:
            fields.append("dialog_lock")
    for label in refs:
        ref = versions[label]
        for field in fields:
            require(ref[field] == candidate[field], f"different release {field}")
        for name, new in candidate["artifacts"].items():
            old = ref["artifacts"][name]
            before, after = set(old["imports"]), set(new["imports"])
            delta = new["size"] - old["size"]
            limit, floor = limits("size_bytes", True)
            alerts = []
            if before != after:
                alerts.append("imports")
            if delta > floor and delta * 100 > old["size"] * limit:
                alerts.append("growth")
            changes[f"release/{name}/C-vs-{label}"] = dict(
                added=sorted(after - before), removed=sorted(before - after), bytes=delta,
                change_pct=round(100 * delta / old["size"], 3), alerts=alerts)
    return changes


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path, nargs="+", help="release.json: baseline, [previous], candidate")
    parser.add_argument("--direct", action="store_true", help="compare baseline and candidate only")
    parser.add_argument("--historical", action="store_true", help="diagnostic only for old manifests")
    args = parser.parse_args()
    try:
        if args.historical:
            print("Historical protocol only; not eligible for validation.", file=sys.stderr)
        labels = "AC" if args.direct else "ABC"
        require(len(args.manifest) == len(labels), "unexpected number of manifests")
        records = compare({label: json.loads(path.read_text(encoding="utf-8"))
                           for label, path in zip(labels, args.manifest)}, args.historical, direct=args.direct)
        print(json.dumps(records, indent=2))
        sys.exit(2 if any(r["alerts"] for r in records.values()) else 0)
    except (OSError, ValueError, KeyError, TypeError, AttributeError) as error:
        sys.exit(f"invalid release: {error}")
