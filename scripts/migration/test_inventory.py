#!/usr/bin/env python3
"""Capture per-harness native evidence and compare two migration checkpoints."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import re
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
POLICY = Path(__file__).with_name("test-inventory.toml")
DIALOG = "shell/oxyde-file-dialog/Cargo.toml"
CARGO = ["--offline", "--locked"]
PREVIEW = "preview_jobs"
# linux.yml skips PREVIEW in the whole workspace, then runs it in this harness only.
PREVIEW_OWNER = "oxyde-ui/lib/oxyde_ui"
STRICT = ("linux_sandbox::", "linux_media::", "linux_video::")


def scripts(system, root=ROOT):
    pattern = "*.tests.ps1" if system == "windows" else "install-sim/scenarios/*.sh"
    found = {p.relative_to(root).as_posix(): hashlib.sha256(
        p.read_text(encoding="utf-8").encode()).hexdigest()
        for p in sorted((root / "scripts/tests").glob(pattern))}
    require(found, "no script scenarios discovered")
    return found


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
        if "--nocapture" in args:
            require(b"skipped:" not in result.stderr + result.stdout, f"skipped prerequisite: see {stem}")
        return result.stdout.decode("utf-8")


def targets(metadata, all_examples=False):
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
            if target["test"] or (kind == "example" and all_examples):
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
    strict = {name for name in names if linux and any(token in name for token in STRICT)}
    require(not strict & isolated, "conflicting isolated passes")
    options = ["--skip", PREVIEW] if linux else ["--test-threads=1"]
    if strict:
        for token in STRICT:
            options.extend(["--skip", token])
    executed = results(invoke(*options), names - isolated - strict, len(isolated | strict))
    if strict:
        # Keep libtest output parseable and inspect stderr for missing native prerequisites.
        executed.update(results(invoke(*STRICT, "--nocapture", "--test-threads=1"), strict,
                                len(names - strict)))
    if isolated:
        executed.update(results(invoke(PREVIEW), isolated, len(names - isolated)))
    return [
        {"name": name, "ignored": name in ignored, "result": executed[name],
         "isolated": name in isolated, "nocapture": name in strict}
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
    data = {"schema": 2, "scripts": scripts(system), "sha": sha, "os": system, "host": host,
            "toolchain": rustc, "profile": "test", "features": "default",
            "targets": [], "compiled_examples": []}
    manifests = [None, DIALOG] if system == "windows" else [None]
    for manifest in manifests:
        flags = ["--manifest-path", manifest] if manifest else []
        metadata = json.loads(run("cargo", "metadata", *CARGO, "--no-deps", "--format-version", "1", *flags))
        if manifest:
            flags += ["--target-dir", "target"]
        for key, selector in targets(metadata, system == "windows" and not manifest):
            if selector is None:
                # The native scripts check all targets before capture.
                data["compiled_examples"].append(key)
                continue
            print(key, flush=True)
            rows = run_harness(run, ["cargo", "test", *CARGO, *flags, *selector], system == "linux")
            require(key == PREVIEW_OWNER or not any(row["isolated"] for row in rows),
                    f"{PREVIEW} tests outside {PREVIEW_OWNER}: {key}")
            data["targets"].append({"target": key, "tests": rows})
            print(f"  {len(rows)} tests, {sum(row['ignored'] for row in rows)} ignored", flush=True)
    require(run("git", "rev-parse", "HEAD").strip() == sha, "HEAD changed during capture")
    validate(data, policy)
    write_json(path / "tests.json", data)


def validate(data, policy):
    require(data["schema"] in (1, 2) and re.fullmatch("[0-9a-f]{40}", data["sha"]), "invalid schema or SHA")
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
            if data["schema"] == 2:
                strict = system == "linux" and any(token in name for token in STRICT)
                require(row["nocapture"] is strict, f"incorrect prerequisite pass: {full}")
            isolated += separate and not ignored
            tests[full] = ignored
    require(tests, "empty inventory")
    require(system != "linux" or isolated, "preview_jobs selected zero active tests")
    examples = data["compiled_examples"]
    require(isinstance(examples, list) and all(re.fullmatch(r"[^/]+/example/[^/]+", e) for e in examples)
            and len(set(examples)) == len(examples) and seen.isdisjoint(examples), "invalid examples")
    if data["schema"] == 2:
        require(data["scripts"] and all(re.fullmatch(r"scripts/tests/[^.].*", k)
                and re.fullmatch("[0-9a-f]{64}", v) for k, v in data["scripts"].items()),
                "invalid script inventory")
        if system == "linux":
            for token in STRICT:
                require(any(token in key and not ignored for key, ignored in tests.items()),
                        f"missing active {token} tests")
        else:
            require(all(key.startswith("oxyde-file-dialog/") for key in examples),
                    "unexecuted Windows example")
    return tests


def compare(reference, candidate, policy):
    old = validate(reference, policy)
    new = validate(candidate, policy)
    for field in ("os", "host", "toolchain", "profile", "features"):
        require(reference[field] == candidate[field], f"incompatible {field}")
    require(reference["schema"] == candidate["schema"], "incompatible schema, recapture both inventories")
    if reference["schema"] == 2:
        require(reference["scripts"] == candidate["scripts"], "script scenarios changed, review separately")

    def rules(section):
        return policy.get(section, {}).get(reference["sha"], {}).get(reference["os"], {})

    moves = dict(rules("moves"))
    introduced = set()
    for owner, group in policy.get("native", {}).items():
        if reference["sha"] not in group[reference["os"]]:
            continue
        target = group["target"]
        introduced.add(target.replace("/lib/", "/doc/"))
        if owner != reference["os"]:
            introduced.add(target)
            continue
        for name in group["names"]:
            source = "oxyde/lib/oxyde_lib/" + name
            require(source not in moves, f"duplicate move source: {source}")
            moves[source] = target + "/" + name
    # A portable library keeps its names on both systems; `<os>_names` lists the
    # tests compiled on that system only.
    for group in policy.get("packages", {}).values():
        if reference["sha"] not in group[reference["os"]]:
            continue
        for name in group["names"] + group.get(reference["os"] + "_names", []):
            source = "oxyde/lib/oxyde_lib/" + name
            require(source not in moves, f"duplicate move source: {source}")
            moves[source] = group["target"] + "/" + name
    # Apply whole-harness moves after earlier per-test changes, whose names predate them.
    integrations = policy.get("integrations", {})
    targets = {}
    if reference["sha"] in integrations.get(reference["os"], []):
        targets = integrations["targets"]
        before_keys = {t["target"] for t in reference["targets"]}
        after_keys = {t["target"] for t in candidate["targets"]}
        require(targets.keys() <= before_keys - after_keys
                and set(targets.values()) <= after_keys - before_keys
                and len(set(targets.values())) == len(targets), "invalid integration target move")

    # Then whole namespaces and examples. The comparison stays exact: every test keeps the
    # rest of its name, and none may remain under the former prefix.
    interface = policy.get("interface", {})
    prefixes, example_moves, shared = {}, {}, {}
    if reference["sha"] in interface.get(reference["os"], []):
        prefixes, example_moves, shared = (interface[key] for key in ("prefixes", "examples", "added"))
        introduced.update(interface["empty"])

        def examples_of(data):
            return {t["target"] for t in data["targets"]} | set(data["compiled_examples"])

        require(example_moves.keys() <= examples_of(reference) - examples_of(candidate)
                and set(example_moves.values()) <= examples_of(candidate) - examples_of(reference)
                and len(set(example_moves.values())) == len(example_moves), "invalid example move")
        targets = targets | example_moves
        require(not any(name.startswith(tuple(prefixes)) for name in new), "test left under a moved prefix")

    # Then the helper executables, each with the tests of its entry. The harness of an
    # entry point was empty before it received them.
    executables, filled = policy.get("executables", {}), set()
    if reference["sha"] in executables.get(reference["os"], []):
        programs, entries = executables["targets"], executables["prefixes"]
        before_keys = {t["target"] for t in reference["targets"]}
        after_keys = {t["target"] for t in candidate["targets"]}
        require(programs.keys() <= before_keys - after_keys
                and set(programs.values()) <= after_keys - before_keys
                and len(set(programs.values())) == len(programs), "invalid executable move")
        require(not any(name.startswith(tuple(entries)) for name in new), "test left under a moved prefix")
        targets, prefixes = targets | programs, prefixes | entries
        filled = {"/".join(name.split("/", 3)[:3]) for name in entries.values()}

    # Last, the facade: its remaining tests join the owners of the code, the native package
    # of each system for those that need a service.
    facade, gone = policy.get("facade", {}), set()
    if reference["sha"] in facade.get(reference["os"], []):
        homes = facade["prefixes"] | facade[reference["os"] + "_prefixes"]
        gone = set(facade["gone"])
        require(gone <= {t["target"] for t in reference["targets"]}
                and gone.isdisjoint(t["target"] for t in candidate["targets"]), "invalid facade removal")
        require(not any(name.startswith(tuple(homes)) for name in new), "test left under a moved prefix")
        prefixes = prefixes | homes

    def retarget(key):
        package, kind, binary, test = key.split("/", 3)
        target = f"{package}/{kind}/{binary}"
        key = targets.get(target, target) + "/" + test
        for before, after in prefixes.items():
            if key.startswith(before):
                return after + key.removeprefix(before)
        return key

    added, removed = {**rules("added"), **shared}, rules("removed")
    for section in (added, removed):
        require(all(isinstance(reason, str) and reason.strip() for reason in section.values()),
                "missing justification")
    require(moves.keys() <= old.keys(), f"unknown move sources: {moves.keys() - old.keys()}")
    current = {retarget(name) for name in old}
    require({retarget(name) for name in added} <= new.keys() - current and removed.keys() <= old.keys()
            and not ({retarget(name) for name in removed} & new.keys()), "stale test exception")
    require(not (removed.keys() & moves.keys() or added.keys() & set(moves.values())),
            "move overlaps test exception")
    require(not any(new[retarget(name)] for name in added), "new ignored test")
    for name in removed:
        del old[name]
    for name in added:
        old[name] = False
    renamed = {moves.get(name, name): value for name, value in old.items()}
    require(all(any(name.startswith(prefix) for name in renamed) for prefix in prefixes), "unused prefix")
    mapped = {retarget(name): value for name, value in renamed.items()}
    require(len(mapped) == len(renamed) == len(old), "rename collision")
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

    before, after = empty_targets(reference), empty_targets(candidate)
    before = {targets.get(key, key) for key in before}
    require(introduced <= after - before, f"missing new empty targets: {sorted(introduced - (after - before))}")
    changed = (before ^ after) - introduced
    changed -= (filled & before) - after
    changed -= gone
    # A justified first/last test may change an existing empty harness.
    common = {t["target"] for t in reference["targets"]} & {t["target"] for t in candidate["targets"]}
    declared = {"/".join(key.split("/", 3)[:3]) for key in (*added, *removed, *moves, *moves.values())}
    changed -= common & declared
    if changed:
        errors.append(f"changed empty targets: {sorted(changed)}")
    examples = {example_moves.get(e, e) for e in reference["compiled_examples"]} ^ set(candidate["compiled_examples"])
    if examples:
        errors.append(f"changed compiled examples: {sorted(examples)}")
    require(not errors, "\n".join(errors))
    print(f"{reference['sha'][:8]} -> {candidate['sha'][:8]}: {len(new)} tests, {sum(new.values())} ignored")


def check_volumes():
    second = Path(os.environ["OXYDE_TEST_SECOND_VOLUME"])
    require(second.is_absolute() and second.is_dir()
            and second.stat().st_dev != Path(tempfile.gettempdir()).stat().st_dev,
            "fixtures require a second volume distinct from TEMP")


def fixtures(path, policy):
    system = platform.system().lower()
    check_volumes()
    if system == "windows":
        worker = Path(os.environ["OXYDE_TEST_PDF_WORKER"])
        require(worker.is_absolute() and worker.is_file(), "missing PDF worker")
    run = Recorder(path).run
    sha = run("git", "rev-parse", "HEAD").strip()
    passed = []
    for key in policy["fixtures"][system]:
        package, kind, target, name = key.split("/", 3)
        selector = ["--lib"] if kind == "lib" else ["--" + kind, target]
        args = ["cargo", "test", *CARGO, "-p", package, *selector, "--"]
        names = listing(run(*args, "--list", "--format", "terse"))
        ignored = listing(run(*args, "--list", "--format", "terse", "--ignored"))
        require(name in ignored <= names, f"missing ignored fixture: {key}")
        output = run(*args, "--ignored", "--exact", name, "--test-threads=1", "--nocapture")
        require(results(output, {name}, len(names) - 1) == {name: "ok"}, f"fixture failed: {key}")
        passed.append(key)
    require(passed and len(passed) == len(set(passed)), "empty or duplicate fixture selection")
    require(run("git", "rev-parse", "HEAD").strip() == sha, "HEAD changed during fixtures")
    write_json(path / "fixtures.json", dict(sha=sha, os=system, passed=passed))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--policy", type=Path, default=POLICY)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("capture").add_argument("directory", type=Path)
    commands.add_parser("fixtures").add_argument("directory", type=Path)
    diff = commands.add_parser("compare")
    for arg in ("baseline", "previous", "candidate"):
        diff.add_argument(arg, type=Path)
    args = parser.parse_args()
    policy = tomllib.loads(args.policy.read_text(encoding="utf-8"))
    if args.command == "capture":
        capture(args.directory, policy)
    elif args.command == "fixtures":
        fixtures(args.directory, policy)
    else:
        candidate = json.loads(args.candidate.read_text(encoding="utf-8"))
        for path in (args.baseline, args.previous):
            compare(json.loads(path.read_text(encoding="utf-8")), candidate, policy)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError, AttributeError) as error:
        sys.exit(f"inventory: {error}")
