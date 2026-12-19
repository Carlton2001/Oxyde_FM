#!/usr/bin/env python3
"""Capture per-harness native evidence and compare two migration checkpoints."""
from __future__ import annotations

import argparse
import json
import platform
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
POLICY = Path(__file__).with_name("test-inventory.toml")
DIALOG = "shell/oxyde-file-dialog/Cargo.toml"
CARGO = ["--offline", "--locked"]
PREVIEW = "preview_jobs"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def write_json(path, obj):
    path.write_text(json.dumps(obj, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


class Recorder:
    """One new directory per attempt. Keep the raw streams even on failure."""

    def __init__(self, path):
        path.mkdir(parents=True, exist_ok=False)
        self.path = path
        self.index = 0

    def run(self, *args):
        self.index += 1
        stem = self.path / f"{self.index:03}"
        result = subprocess.run(args, cwd=ROOT, capture_output=True)
        stem.with_suffix(".stdout").write_bytes(result.stdout)
        stem.with_suffix(".stderr").write_bytes(result.stderr)
        write_json(stem.with_suffix(".json"), {"argv": args, "exit": result.returncode})
        require(result.returncode == 0, f"{args} failed ({result.returncode}), see {stem}.stderr and .stdout")
        return result.stdout.decode("utf-8")


def targets(metadata):
    members = set(metadata["workspace_members"])
    for package in metadata["packages"]:
        if package["id"] not in members:
            continue
        members.remove(package["id"])
        for target in package["targets"]:
            kind = target["kind"][0]
            if kind == "custom-build":
                continue
            if kind in ("lib", "cdylib", "rlib", "staticlib", "dylib", "proc-macro"):
                kind = "lib"
            require(kind in ("lib", "bin", "test", "example"), f"unsupported target: {target}")
            name = target["name"]
            prefix = ["-p", package["name"]]
            selector = ["--lib"] if kind == "lib" else ["--" + kind, name]
            key = f"{package['name']}/{kind}/{name}"
            if target["test"]:
                yield key, prefix + selector
            else:
                require(kind == "example", f"unhandled non-test target: {key}")
                yield key, None
            if target["doctest"]:
                yield f"{package['name']}/doc/{name}", prefix + ["--doc"]
    require(not members, f"missing metadata: {members}")


def listing(output):
    names = set()
    for line in output.splitlines():
        if not line:
            continue
        name, sep, kind = line.rpartition(": ")
        require(name and sep and kind == "test", f"invalid listing: {line!r}")
        require(name not in names, f"duplicate test: {name}")
        names.add(name)
    return names


SUMMARY = re.compile(
    r"test result: ok\. (\d+) passed; 0 failed; (\d+) ignored; 0 measured; "
    r"(\d+) filtered out; finished in .+"
)


def results(output, expected, filtered):
    found = {}
    totals = [0, 0, 0]
    runs = []
    summaries = 0
    lines = filter(None, output.splitlines())
    for line in lines:
        # windows_executables re-runs itself with --exact in a child process.
        # Only fold a complete, successful nested run of the very same test.
        if line.startswith("test ") and line.endswith(" ... "):
            require(next(lines, None) == "running 1 test" and next(lines, None) == line + "ok",
                    f"invalid child test: {line!r}")
            child = SUMMARY.fullmatch(next(lines, ""))
            require(child and tuple(map(int, child.groups())) == (1, 0, len(expected) + filtered - 1)
                    and next(lines, None) == "ok", f"incomplete child result: {line!r}")
            line += "ok"
        if match := re.fullmatch(r"running (\d+) tests?", line):
            runs.append(int(match[1]))
        elif match := SUMMARY.fullmatch(line):
            totals = [a + int(b) for a, b in zip(totals, match.groups())]
            summaries += 1
        elif match := re.fullmatch(r"test (.+?) \.\.\. (ok|ignored)(?:, .*)?", line):
            name, status = match.groups()
            name = name.removesuffix(" - should panic")
            require(name not in found, f"duplicate result: {name}")
            found[name] = status
        else:
            raise ValueError(f"unreadable result: {line!r}")
    require(found.keys() == expected, f"execution mismatch: {sorted(found.keys() ^ expected)}")
    ignored = list(found.values()).count("ignored")
    require(runs and len(runs) == summaries and sum(runs) == len(found)
            and totals == [len(found) - ignored, ignored, filtered], "inconsistent test summary")
    return found


def run_harness(run, args, linux):
    def invoke(*options):
        return run(*args, "--", *options)

    names = listing(invoke("--list", "--format", "terse"))
    ignored = listing(invoke("--list", "--format", "terse", "--ignored"))
    require(ignored <= names, f"unknown ignored tests: {ignored - names}")
    isolated = {name for name in names if linux and PREVIEW in name}
    options = ["--skip", PREVIEW] if linux else ["--test-threads=1"]
    executed = results(invoke(*options), names - isolated, len(isolated))
    if isolated:
        executed.update(results(invoke(PREVIEW), isolated, len(names - isolated)))
    return [
        {"name": name, "ignored": name in ignored, "result": executed[name],
         "isolated": name in isolated}
        for name in sorted(names)
    ]


def capture(path, policy):
    system = platform.system().lower()
    require(system in policy["empty"], f"unsupported OS: {system}")
    run = Recorder(path).run
    sha = run("git", "rev-parse", "HEAD").strip()
    rustc = run("rustc", "-vV")
    host = re.search(r"^host: (\S+)\r?$", rustc, re.M)[1]
    require(system in host, f"non-native toolchain: {host}")
    data = {"schema": 1, "sha": sha, "os": system, "host": host,
            "toolchain": rustc, "profile": "test", "features": "default",
            "targets": [], "compiled_examples": []}
    manifests = [None, DIALOG] if system == "windows" else [None]
    for manifest in manifests:
        flags = ["--manifest-path", manifest] if manifest else []
        metadata = json.loads(run("cargo", "metadata", *CARGO, "--no-deps", "--format-version", "1", *flags))
        if manifest:
            flags += ["--target-dir", "target"]
        for key, selector in targets(metadata):
            if selector is None:
                # The native scripts check all targets before capture.
                data["compiled_examples"].append(key)
                continue
            print(key, flush=True)
            rows = run_harness(run, ["cargo", "test", *CARGO, *flags, *selector], system == "linux")
            data["targets"].append({"target": key, "tests": rows})
            print(f"  {len(rows)} tests, {sum(row['ignored'] for row in rows)} ignored", flush=True)
    require(run("git", "rev-parse", "HEAD").strip() == sha, "HEAD changed during capture")
    validate(data, policy)
    write_json(path / "tests.json", data)


def validate(data, policy):
    require(data["schema"] == 1 and re.fullmatch("[0-9a-f]{40}", data["sha"]), "invalid schema or SHA")
    for field in ("os", "host", "toolchain", "profile", "features"):
        require(isinstance(data[field], str) and data[field], f"missing {field}")
    system = data["os"]
    seen = set()
    tests = {}
    isolated = 0
    for target in data["targets"]:
        key = target["target"]
        require(re.fullmatch(r"[^/]+/(lib|bin|example|test|doc)/[^/]+", key), f"invalid target: {key}")
        require(key not in seen, f"duplicate target: {key}")
        seen.add(key)
        rows = target["tests"]
        require(isinstance(rows, list), f"invalid tests: {key}")
        require(rows or policy["empty"][system].get(key), f"unexpected empty target: {key}")
        for row in rows:
            name = row["name"]
            full = key + "/" + name
            require(name and full not in tests, f"empty or duplicate test: {full}")
            ignored = row["ignored"]
            require(type(ignored) is bool and row["result"] == ("ignored" if ignored else "ok"),
                    f"missing or incorrect execution: {full}")
            separate = system == "linux" and PREVIEW in name
            require(row["isolated"] is separate, f"incorrect preview pass: {full}")
            isolated += separate and not ignored
            tests[full] = ignored
    require(tests, "empty inventory")
    require(system != "linux" or isolated, "preview_jobs selected zero active tests")
    examples = data["compiled_examples"]
    require(isinstance(examples, list) and all(re.fullmatch(r"[^/]+/example/[^/]+", e) for e in examples)
            and len(set(examples)) == len(examples) and seen.isdisjoint(examples), "invalid examples")
    return tests


def compare(reference, candidate, policy):
    old = validate(reference, policy)
    new = validate(candidate, policy)
    for field in ("os", "host", "toolchain", "profile", "features"):
        require(reference[field] == candidate[field], f"incompatible {field}")
    moves = policy["moves"].get(reference["sha"], {}).get(reference["os"], {})
    require(moves.keys() <= old.keys(), f"unknown move sources: {moves.keys() - old.keys()}")
    mapped = {moves.get(name, name): value for name, value in old.items()}
    require(len(mapped) == len(old), "rename collision")
    errors = []
    for name in sorted(mapped.keys() | new.keys()):
        if name not in new:
            errors.append(f"removed: {name}")
        elif name not in mapped:
            errors.append(f"added: {name}")
        elif new[name] != mapped[name]:
            errors.append(f"newly {'ignored' if new[name] else 'enabled'}: {name}")
    # Even a target with no tests must not silently disappear.
    def empty_targets(data):
        return {t["target"] for t in data["targets"] if not t["tests"]}

    changed = empty_targets(reference) ^ empty_targets(candidate)
    if changed:
        errors.append(f"changed empty targets: {sorted(changed)}")
    examples = set(reference["compiled_examples"]) ^ set(candidate["compiled_examples"])
    if examples:
        errors.append(f"changed compiled examples: {sorted(examples)}")
    require(not errors, "\n".join(errors))
    print(f"{reference['sha'][:8]} -> {candidate['sha'][:8]}: {len(new)} tests, {sum(new.values())} ignored")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--policy", type=Path, default=POLICY)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("capture").add_argument("directory", type=Path)
    diff = commands.add_parser("compare")
    for arg in ("baseline", "previous", "candidate"):
        diff.add_argument(arg, type=Path)
    args = parser.parse_args()
    policy = tomllib.loads(args.policy.read_text(encoding="utf-8"))
    if args.command == "capture":
        capture(args.directory, policy)
    else:
        candidate = json.loads(args.candidate.read_text(encoding="utf-8"))
        for path in (args.baseline, args.previous):
            compare(json.loads(path.read_text(encoding="utf-8")), candidate, policy)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError, AttributeError) as error:
        sys.exit(f"inventory: {error}")
