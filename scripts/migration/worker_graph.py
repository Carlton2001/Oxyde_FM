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
WORKERS = {"oxyde-archive-io-worker", "oxyde-archive-list-worker"}


def cargo(root, command, *args):
    return subprocess.check_output(
        ["cargo", command, "--offline", "--locked", *args], cwd=root, encoding="utf-8"
    )


def check(root, triple):
    matrix = tomllib.loads(Path(__file__).with_name("crate-map.toml").read_text(encoding="utf-8"))
    forbidden = {"oxyde-" + name for name, spec in matrix["crates"].items()
                 if "gpui" in spec.get("forbid", [])}
    metadata = json.loads(cargo(root, "metadata", "--no-deps", "--format-version", "1"))
    workers = set()
    violations = []
    for package in metadata["packages"]:
        if package["id"] not in metadata["workspace_members"]:
            continue
        name = package["name"]
        bins = {t["name"] for t in package["targets"] if "bin" in t["kind"]}
        for worker in sorted(bins & WORKERS):
            if worker in workers:
                raise ValueError(f"duplicate worker: {worker}")
            workers.add(worker)
            if Path(package["manifest_path"]).resolve() == (root / "Cargo.toml").resolve():
                print(f"{worker}: shared root package, check source and native imports")
            else:
                forbidden.add(name)
        if name in forbidden:
            tree = cargo(root, "tree", "-p", name, "--target", triple, "-e", "normal",
                         "--prefix", "none", "--format", "{p}")
            packages = {line.split()[0] for line in tree.splitlines() if line.strip()}
            if name not in packages:
                raise ValueError(f"empty or unreadable tree: {name}")
            if "gpui" in packages:
                violations.append(name)
            else:
                print(f"{name}: no gpui ({triple})")
    if workers != WORKERS:
        raise ValueError(f"missing worker: {WORKERS - workers}")
    return violations


def self_test(triple):
    # Real Cargo resolution, no downloads or builds. The second worker stays at root.
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        for folder in (".", "bridge", "gpui"):
            (root / folder / "src").mkdir(parents=True)
            (root / folder / "src/lib.rs").touch()
        for worker in WORKERS:
            (root / worker).mkdir()
            (root / worker / "main.rs").touch()
        for name, deps in (("gpui", ""), ("bridge", 'gpui = { path = "../gpui" }')):
            (root / name / "Cargo.toml").write_text(
                f'[package]\nname = "{name}"\nversion = "1.0.0"\n[dependencies]\n{deps}\n',
                encoding="utf-8")
        for extracted in (None, *sorted(WORKERS)):
            manifest = ('[package]\nname = "oxyde"\nversion = "1.0.0"\n[workspace]\n'
                        'resolver = "2"\nmembers = ["bridge", "gpui"'
                        + (f', "{extracted}"' if extracted else "")
                        + ']\n[dependencies]\ngpui = { path = "gpui" }\n')
            for name in sorted(WORKERS - {extracted}):
                manifest += f'[[bin]]\nname = "{name}"\npath = "{name}/main.rs"\n'
            (root / "Cargo.toml").write_text(manifest, encoding="utf-8")
            for indirect in ([False, True] if extracted else [False]):
                if extracted:
                    (root / extracted / "Cargo.toml").write_text(
                        f'[package]\nname = "{extracted}"\nversion = "1.0.0"\n'
                        f'[[bin]]\nname = "{extracted}"\npath = "main.rs"\n'
                        + ('[dependencies]' if indirect else '[dev-dependencies]')
                        + '\nbridge = { path = "../bridge" }\n', encoding="utf-8")
                subprocess.run(["cargo", "generate-lockfile", "--offline", "--quiet"], cwd=root, check=True)
                found = check(root, triple)
                if found != ([extracted] if indirect else []):
                    raise ValueError(f"wrong decision for {extracted}, indirect={indirect}: {found}")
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
            sys.exit(f"forbidden production dependency on gpui: {', '.join(violations)}")
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f"worker graph: {error}")
