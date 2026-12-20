"""Shared scheduling, evidence and decision rules for the migration benchmarks."""
import hashlib
import math
import os
from pathlib import Path
import re
import shutil
from statistics import median
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[2]
WINDOWS = sys.platform == "win32"
PROTOCOL = 2
LAYOUT_TEXT = Path(__file__).with_name("perf-layout.toml").read_text(encoding="utf-8")
LAYOUT = tomllib.loads(LAYOUT_TEXT)


def require(condition, detail):
    if not condition:
        raise ValueError(detail)


def bins(windows):
    return LAYOUT["common"] + (LAYOUT["windows"] if windows else [])


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def output(*args):
    return subprocess.check_output(args, cwd=ROOT, encoding="utf-8").strip()


def revision(ref):
    return output("git", "rev-parse", "--verify", "--end-of-options", ref + "^{commit}")


def git_digest(sha, path="Cargo.lock"):
    return hashlib.sha256(subprocess.check_output(["git", "cat-file", "blob", f"{sha}:{path}"],
                                                cwd=ROOT)).hexdigest()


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


def version_info(ref):
    sha = revision(ref)
    lock = subprocess.check_output(["git", "cat-file", "blob", f"{sha}:Cargo.lock"], cwd=ROOT)
    # Workspace members may change. Pin third-party sources independently of those entries.
    packages = tomllib.loads(lock.decode())["package"]
    sources = sorted((p["name"], p["version"], p["source"], p.get("checksum", ""))
                     for p in packages if "source" in p)
    return dict(sha=sha, lock=hashlib.sha256(lock).hexdigest(),
                dependencies=hashlib.sha256(repr(sources).encode()).hexdigest())


def environment(text):
    # Host-side settings such as Defender exclusions and WSL limits are not
    # reliably observable from inside the guest. Keep the operator's raw evidence.
    required = {"cpu", "ram", "storage", "power", "gpu", "display", "defender", "wslconfig"}
    fields = {key for key, value in re.findall(r"^([a-z]+)=(.*)$", text, re.M) if value.strip()}
    require(required <= fields, f"missing machine fields: {sorted(required - fields)}")
    return text


def context():
    keys = ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER",
            "CARGO_BUILD_TARGET", "CARGO_BUILD_JOBS", "RUSTUP_TOOLCHAIN")
    return dict(protocol=PROTOCOL, settings={key: os.getenv(key) for key in keys},
                protocol_hash=digest(Path(__file__)), layout_hash=hashlib.sha256(LAYOUT_TEXT.encode()).hexdigest())


def order(labels, number):
    # In builds an edit is applied on even rounds and removed on odd rounds.
    # Rotate pairs over four rounds so the first label is independent of the edit.
    offset = (number + number // 2) % 2 if len(labels) == 2 else number % len(labels)
    return labels[offset:] + labels[:offset]


def schedule(labels, legacy=False):
    return [(n, label) for n in range(8) for label in (labels if legacy else order(labels, n))]


def comparison_labels(data):
    if data.get("direct") is True:
        return "AC"
    return "ABC" if "C" in data["versions"] else "AB"


def validate_versions(data, *common):
    environment(data["machine"])
    versions = data["versions"]
    labels = comparison_labels(data)
    require(set(versions) == set(labels), "incomplete or unexpected comparison versions")
    if labels == "AB":
        require(versions["A"] == versions["B"], "repeat requires identical builds")
    else:
        require(all(versions["C"]["sha"] != versions[k]["sha"] for k in labels[:-1]),
                "candidate must differ from each reference")
    for item in versions.values():
        require(re.fullmatch("[0-9a-f]{40}", item["sha"]) and re.fullmatch("[0-9a-f]{64}", item["lock"]),
                "invalid SHA or lock")
        require(re.fullmatch("[0-9a-f]{64}", item["dependencies"]), "invalid dependency digest")
        for key in ("dependencies", *common):
            require(item[key] and item[key] == versions["A"][key], f"incompatible {key}")
    require(data["protocol"] == PROTOCOL and re.fullmatch("[0-9a-f]{64}", data["protocol_hash"])
            and re.fullmatch("[0-9a-f]{64}", data["layout_hash"]) and isinstance(data["settings"], dict),
            "unknown measurement protocol")
    require(data["os"] and data["scratch"], "missing platform or volume")
    require(data.get("cache") or data.get("profile"), "missing build profile or cache policy")
    return labels


def limits(metric, build):
    if metric.endswith("_bytes"):
        return (10, 65536) if build else (5, 256 * 1024)
    if build:
        return (10, 0.1) if metric in ("build_s", "check_s", "tests_s") else (5, 0.005)
    if metric.endswith("_frames"):
        return 5, 0.5
    if metric == "draw_ms":
        return 5, 0.2
    return 5, 0.5


def compare_rows(rows, labels, *, build=False, clean=False, previous=None):
    """Report each decision, including differences hidden by a common slowdown."""
    measured = [r for r in rows if clean or r["round"]]
    report = {}
    for key in rows[0]["metrics"]:
        # Throughput is derived from a fixed byte count and checked against elapsed time.
        if key in ("child_peak_rss_bytes", "width", "height", "mib_per_s",
                   "frame_ms", "slowest_ms", "preview_ms"):
            continue
        limit, floor = limits(key, build)
        values = {label: [r["metrics"][key] for r in measured if r["label"] == label]
                  for label in labels}
        for ref in labels[:-1]:
            left, right = values[ref], values[labels[-1]]
            ratios = [100 * (y / x - 1) for x, y in zip(left, right, strict=True)]
            change = median(ratios)
            spread = median(abs(r - change) for r in ratios)
            base = median(left)
            absolute = median(y - x for x, y in zip(left, right))
            reason = []
            if (abs(change) if labels == "AB" else change) > limit + 1e-9 and abs(absolute) > floor:
                reason.append("drift" if labels == "AB" else "regression")
            if spread > limit and spread * base / 100 > floor:
                reason.append("noise")
            report[f"{key}/{labels[-1]}-vs-{ref}"] = dict(
                change_pct=round(change, 3), paired_mad_pct=round(spread, 3),
                delta=absolute, alerts=reason)
        if previous:
            for label, series in values.items():
                old = median(r["metrics"][key] for r in previous
                             if r["label"] == label and (clean or r["round"]))
                delta = median(series) - old
                if abs(delta) > floor and abs(delta) * 100 > limit * old:
                    report[f"{key}/{label}-repeat"] = dict(delta=delta, alerts=["unstable repeat"])
    return report


def valid_metrics(metrics, expected):
    return metrics.keys() == expected and all(type(x) in (float, int) and 0 < x < math.inf
                                              for x in metrics.values())
