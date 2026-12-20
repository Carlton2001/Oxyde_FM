#!/usr/bin/env python3
"""Check native production trees as each package leaves Oxyde's root manifest."""
import argparse
import json
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
IMAGE = "oxyde-image-worker"
WORKERS = {"oxyde-archive-io-worker", "oxyde-archive-list-worker", IMAGE}


def cargo(root, command, *args):
    return subprocess.check_output(
        ["cargo", command, "--offline", "--locked", *args], cwd=root, encoding="utf-8"
    )


def check(root, triple):
    matrix = tomllib.loads(Path(__file__).with_name("crate-map.toml").read_text(encoding="utf-8"))
    policies = {("oxyde-" + k if k != "oxyde" else k): v for k, v in matrix["crates"].items()}
    metadata = json.loads(cargo(root, "metadata", "--no-deps", "--format-version", "1"))
    members = {p["name"]: p for p in metadata["packages"] if p["id"] in metadata["workspace_members"]}
    if len(members) != len(metadata["workspace_members"]) or not members.keys() <= policies.keys():
        raise ValueError(f"unmapped or duplicate workspace member: {members.keys() - policies.keys()}")
    owners = {}
    features = {}
    for name, package in members.items():
        for target in package["targets"]:
            worker = target["name"]
            if "bin" not in target["kind"] or worker not in WORKERS:
                continue
            at_root = Path(package["manifest_path"]).resolve() == (root / "Cargo.toml").resolve()
            if worker in owners or name != ("oxyde" if at_root else worker):
                raise ValueError(f"duplicate or unexpected owner: {worker} in {name}")
            owners[worker] = name
            features.setdefault(name, set()).update(target.get("required-features", []))
    if owners.keys() != WORKERS:
        raise ValueError(f"missing worker: {WORKERS - owners.keys()}")

    def tree(package=None, inverse=False):
        selection = ["-p", package] if package else ["--workspace"]
        for name, flags in features.items():
            if not package or name == package:
                for flag in sorted(flags):
                    selection.extend(["--features", f"{name}/{flag}"])
        if inverse:
            selection.extend(["-i", "gpui"])
        text = cargo(root, "tree", *selection, "--target", triple, "-e", "normal",
                     "--prefix", "none", "--format", "{p}")
        result = {line.split()[0] for line in text.splitlines() if line.strip()}
        expected = {"gpui"} if inverse else ({package} if package else members.keys())
        if not expected <= result:
            raise ValueError(f"incomplete Cargo tree: {expected - result}")
        return result

    # Invert the unified graph, including feature activations by other members.
    unified = tree(inverse=True) if "gpui" in tree() else set()
    violations = []
    for name in sorted(members):
        image = name == owners[IMAGE]
        forbidden = "gpui" in policies[name].get("forbid", [])
        if not image and not forbidden:
            continue
        isolated = "gpui" in tree(name)
        shared = name in unified
        print(f"{name}: gpui isolated={isolated} workspace={shared} ({triple})")
        if forbidden and (isolated or shared):
            violations.append(name)
        if image and "windows" in triple and not (isolated and shared):
            violations.append(f"{IMAGE}: missing SVG dependency")
        if name == IMAGE and "linux" in triple and (isolated or shared):
            violations.append(f"{IMAGE}: Linux stub depends on GPUI")
    for worker, owner in sorted(owners.items()):
        if owner == "oxyde":
            print(f"{worker}: shared package, verify source and native imports separately")
    return violations


def self_test(triple):
    # Local non-member dependencies avoid a synthetic workspace member named gpui.
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        for folder in (".", "bridge", "gpui", *WORKERS):
            (root / folder / "src").mkdir(parents=True)
            (root / folder / "src/lib.rs").touch()
            (root / folder / "src/main.rs").touch()
        (root / "gpui/Cargo.toml").write_text('[package]\nname="gpui"\nversion="1.0.0"\n')
        (root / "bridge/Cargo.toml").write_text(
            '[package]\nname="bridge"\nversion="1.0.0"\n[dependencies]\n'
            'gpui={path="../gpui",optional=true}\n')

        def resolve(extracted=None, mode="dev"):
            member = f'"{extracted}"' if extracted else ""
            manifest = ('[package]\nname="oxyde"\nversion="1.0.0"\n[workspace]\nresolver="2"\n'
                        f'members=[{member}]\nexclude=["gpui","bridge"]\n'
                        '[dependencies]\ngpui={path="gpui"}\n')
            if mode == "unified":
                manifest += 'bridge={path="bridge",features=["gpui"]}\n'
            for worker in sorted(WORKERS - {extracted}):
                manifest += f'[[bin]]\nname="{worker}"\npath="{worker}/src/main.rs"\n'
            (root / "Cargo.toml").write_text(manifest)
            if extracted:
                name = "typo" if mode == "typo" else extracted
                deps = {"direct": 'gpui={path="../gpui"}', "unified": 'bridge={path="../bridge"}',
                        "indirect": 'bridge={path="../bridge",features=["gpui"]}',
                        "dev": '[dev-dependencies]\ngpui={path="../gpui"}'}
                (root / extracted / "Cargo.toml").write_text(
                    f'[package]\nname="{name}"\nversion="1.0.0"\n[dependencies]\n' + deps.get(mode, ""))
            subprocess.run(["cargo", "generate-lockfile", "--offline", "--quiet"], cwd=root, check=True)
            return check(root, triple)

        if resolve():
            raise ValueError("unexpected rejection of shared root")
        for worker in sorted(WORKERS - {IMAGE}):
            for mode in ("dev", "direct", "indirect", "unified"):
                found = resolve(worker, mode)
                if found != ([] if mode == "dev" else [worker]):
                    raise ValueError(f"wrong decision for {worker}, {mode}: {found}")
        for mode in ("dev", "direct"):
            expected = (mode == "direct") != ("windows" in triple)
            if bool(resolve(IMAGE, mode)) != expected:
                raise ValueError(f"wrong image decision: {mode}")
        try:
            resolve(IMAGE, "typo")
        except ValueError as error:
            if "unmapped" not in str(error):
                raise
        else:
            raise ValueError("unmapped member escaped detection")
    print("self-test: ok")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--target")
    args = parser.parse_args()
    try:
        version = subprocess.check_output(["rustc", "-vV"], encoding="utf-8")
        triple = args.target or next(s.split()[1] for s in version.splitlines() if s.startswith("host:"))
        if args.self_test:
            self_test(triple)
        elif violations := check(ROOT, triple):
            sys.exit(f"unexpected production graph: {', '.join(violations)}")
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f"worker graph: {error}")
