#!/usr/bin/env python3
"""Verify vendor/mden-syntax against MDen on GitHub, as Cargo does for a pinned crate: the copy
must be the commit named by its README.oxyde.md. A newer crate there is only announced. Without
GitHub, says so and succeeds: both full test suites start with it, offline ones included."""
import hashlib
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

REPOSITORY = "https://github.com/Carlton2001/MDen.git"
CRATE = "crates/mden-syntax"
COPY = Path(__file__).resolve().parent.parent / "vendor/mden-syntax"
# Written by sync-mden-syntax.ps1 beside the copied files.
PROVENANCE = "README.oxyde.md"


def git(folder: str, *arguments: str) -> str:
    # The repository is public: never ask for an account.
    return subprocess.run(["git", "-c", "credential.helper=", "-C", folder, *arguments],
                          check=True, capture_output=True, encoding="utf-8", timeout=30,
                          env={**os.environ, "GIT_TERMINAL_PROMPT": "0"}).stdout


def fetch(folder: str, repository: str, revision: str) -> dict[str, str] | None:
    """The crate's files at `revision` with their Git identities, without their contents."""
    try:
        git(folder, "fetch", "--quiet", "--depth=1", "--filter=blob:none", repository, revision)
    except (subprocess.CalledProcessError, subprocess.TimeoutExpired):
        return None
    listing = git(folder, "ls-tree", "-r", "-z", f"FETCH_HEAD:{CRATE}")
    entries = (entry.split("\t", 1) for entry in listing.split("\0") if entry)
    return {name: details.split()[2] for details, name in entries}


def identities(path: Path) -> set[str]:
    """Git's identity of a file, also with the line endings of a Windows checkout undone."""
    data = path.read_bytes()
    return {hashlib.sha1(b"blob %d\0" % len(content) + content).hexdigest()
            for content in (data, data.replace(b"\r\n", b"\n"))}


def main(repository: str = REPOSITORY, copy: Path = COPY) -> None:
    named = re.search(r"commit `([0-9a-f]{40})`", (copy / PROVENANCE).read_text("utf-8"))
    if not named:
        sys.exit(f"{copy / PROVENANCE} names no commit")
    commit = named[1]
    with tempfile.TemporaryDirectory() as folder:
        git(folder, "init", "--quiet")
        latest = fetch(folder, repository, "HEAD")
        if latest is None:
            print("MDen unreachable on GitHub: vendor/mden-syntax not compared.")
            return
        pinned = fetch(folder, repository, commit)
    if pinned is None:
        print(f"MDen commit {commit[:8]} is not on GitHub: vendor/mden-syntax not compared.")
        return
    copied = {path.relative_to(copy).as_posix() for path in copy.rglob("*") if path.is_file()}
    copied.discard(PROVENANCE)
    differences = [f"missing {name}" for name in pinned.keys() - copied]
    differences += [f"extra {name}" for name in copied - pinned.keys()]
    differences += [f"differs {name}" for name in pinned.keys() & copied
                    if pinned[name] not in identities(copy / name)]
    if differences:
        print("\n".join(sorted(differences)))
        sys.exit(f"vendor/mden-syntax is not MDen's commit {commit}: change the crate in MDen, "
                 "then run scripts/sync-mden-syntax.ps1")
    print(f"vendor/mden-syntax matches MDen's commit {commit[:8]} on GitHub.")
    if latest != pinned:
        print("A newer mden-syntax is on GitHub: scripts/sync-mden-syntax.ps1 copies it.")


if __name__ == "__main__":
    main(*sys.argv[1:2])
