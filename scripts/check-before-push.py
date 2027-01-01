#!/usr/bin/env python3
"""The quick checks of CI, to run before every push: format, Clippy, security audit, license
notices, crate boundaries, mden-syntax and documentation. It runs no test and changes no file of
the repository. Clippy only reads the code of the current system."""
import hashlib
import json
import os
import shutil
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DIALOG = ["--manifest-path", "shell/oxyde-file-dialog/Cargo.toml"]
WINDOWS = sys.platform == "win32"


def run(*command: str) -> tuple[bool, str]:
    done = subprocess.run(command, cwd=ROOT, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT, encoding="utf-8", errors="replace",
                          env={**os.environ, "PYTHONIOENCODING": "utf-8"})
    return done.returncode == 0, done.stdout


def each(*commands: list[str]) -> tuple[bool, str]:
    """One after the other, up to the first that fails."""
    output = ""
    for command in commands:
        passed, output = run(*command)
        if not passed:
            return False, output
    return True, output


def python(script: str, *arguments: str) -> list[str]:
    return [sys.executable, f"scripts/{script}", *arguments]


def formatting() -> tuple[bool, str]:
    return each(["cargo", "fmt", "--check"], ["cargo", "fmt", *DIALOG, "--check"])


def clippy() -> tuple[bool, str]:
    lint = ["cargo", "clippy", "--locked"]
    strict = ["--all-targets", "--", "-D", "warnings"]
    commands = [[*lint, "--workspace", *strict]]
    if WINDOWS:
        commands.append([*lint, *DIALOG, "--target-dir", "target", *strict])
    return each(*commands)


def audit() -> tuple[bool, str]:
    """As the audit workflow: published vulnerabilities and yanked versions fail."""
    if shutil.which("pwsh"):
        return run("pwsh", "-NoProfile", "-File", "scripts/audit-security.ps1")
    if not shutil.which("cargo-audit"):
        return False, "cargo-audit is missing: cargo install cargo-audit --version 0.22.2 --locked"
    return run("cargo", "audit", "--db", "target/security-advisory-db", "--target-os", "windows",
               "--target-arch", "x86_64", "--deny", "yanked")


def licenses() -> tuple[bool, str]:
    """As the distribution build: the notices were generated from the present dependencies."""
    known = json.loads((ROOT / "licenses/dependencies/inputs.json").read_text(encoding="utf-8"))
    stale = [manifest for path in sorted(ROOT.glob("crates/*/Cargo.toml"))
             if (manifest := path.relative_to(ROOT).as_posix()) not in known]
    for name, expected in known.items():
        path = ROOT / name
        # As Git keeps them, whatever the line endings of the checkout.
        data = path.read_bytes().replace(b"\r\n", b"\n") if path.is_file() else b""
        if hashlib.sha256(data).hexdigest().upper() != expected:
            stale.append(name)
    return not stale, "".join(f"Changed since the notices were generated: {name}\n"
                              for name in stale) + "Run scripts/update-third-party-licenses.ps1."


def boundaries() -> tuple[bool, str]:
    """CI also tests these two scripts themselves, for more than a minute."""
    return each(*(python(f"workspace/{script}", option) for script, option in (
        ("crate_graph.py", "--check"), ("worker_graph.py", "--members-only"))))


CHECKS = {
    "format": formatting,
    "clippy": clippy,
    "security audit": audit,
    "licenses": licenses,
    "crate boundaries": boundaries,
    "mden-syntax": lambda: run(*python("check-mden-syntax.py")),
    "documentation": lambda: run(*python("check-docs.py")),
}


def timed(check) -> tuple[bool, str, float]:
    begun = time.monotonic()
    passed, output = check()
    return passed, output, time.monotonic() - begun


def main() -> int:
    begun = time.monotonic()
    with ThreadPoolExecutor() as pool:
        running = {name: pool.submit(timed, check) for name, check in CHECKS.items()}
        failures = []
        for name, check in running.items():
            passed, output, seconds = check.result()
            print(f"{'ok    ' if passed else 'FAILED'} {name} ({seconds:.0f} s)", flush=True)
            if not passed:
                failures.append((name, output))
    for name, output in failures:
        print(f"\n--- {name}\n{output.strip()[-4000:]}")
    _, changes = run("git", "status", "--porcelain")
    if changes.strip():
        count = len(changes.splitlines())
        print(f"\nWARNING: {count} files are not committed. They were checked, but a push leaves "
              "them out: what it sends may fail where this passes.")
    print(f"\n{len(failures)} of {len(CHECKS)} checks failed, {time.monotonic() - begun:.0f} s. "
          "Not run here: the tests, and Clippy for the other system.")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
