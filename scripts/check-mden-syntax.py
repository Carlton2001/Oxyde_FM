#!/usr/bin/env python3
"""Verify that vendor/mden-syntax matches the crate of the MDen checkout next to Oxyde, where
there is one: CI has none while MDen is private. Compares the contents, line endings aside,
and changes nothing. Both full test suites start with it."""
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
COPY = ROOT / "vendor/mden-syntax"
# Written by sync-mden-syntax.ps1 beside the copied files.
PROVENANCE = "README.oxyde.md"


def git(source: Path, *arguments: str) -> str:
    return subprocess.run(["git", "-C", str(source), *arguments], check=True,
                          stdout=subprocess.PIPE, encoding="utf-8").stdout


def contents(path: Path) -> bytes:
    return path.read_bytes().replace(b"\r\n", b"\n")


def main(source: Path, copy: Path = COPY) -> None:
    if not source.is_dir():
        print("No MDen checkout next to Oxyde: vendor/mden-syntax not compared.")
        return
    try:
        tracked = {name for name in git(source, "ls-files", "-z", "--", ".").split("\0") if name}
        commit = git(source, "rev-parse", "HEAD").strip()
    except subprocess.CalledProcessError as error:
        sys.exit(f"git failed in {source}: {error}")
    if not tracked:
        sys.exit(f"No tracked file in {source}")
    copied = {path.relative_to(copy).as_posix() for path in copy.rglob("*") if path.is_file()}
    copied.discard(PROVENANCE)
    differences = [f"missing {name}" for name in tracked - copied]
    differences += [f"extra {name}" for name in copied - tracked]
    for name in tracked & copied:
        original = source / name
        if not original.is_file() or contents(original) != contents(copy / name):
            differences.append(f"differs {name}")
    if differences:
        print("\n".join(sorted(differences)))
        sys.exit(f"vendor/mden-syntax differs from {source}: run scripts/sync-mden-syntax.ps1")
    print(f"vendor/mden-syntax matches {source} ({commit})")


if __name__ == "__main__":
    main(Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT.parent / "MDen/crates/mden-syntax")
