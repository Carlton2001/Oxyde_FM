"""Build native test binaries and pass Cargo's executables to the harness."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

WORKERS = {
    "oxyde": "OXYDE_TEST_OXYDE",
    "oxyde-image-worker": "OXYDE_TEST_IMAGE_WORKER",
    "oxyde-archive-list-worker": "OXYDE_TEST_ARCHIVE_LIST_WORKER",
    "oxyde-archive-io-worker": "OXYDE_TEST_ARCHIVE_IO_WORKER",
}


def collect(lines, profile, target, target_dir):
    paths = {}
    folder = {"dev": "debug", "test": "debug", "bench": "release"}.get(profile, profile)
    for line in lines:
        msg = json.loads(line)
        if msg["reason"] != "compiler-artifact" or msg["target"]["kind"] != ["bin"]:
            continue
        name = msg["target"]["name"]
        if name not in WORKERS or msg["profile"]["test"] or not msg["executable"]:
            continue
        path = Path(msg["executable"])
        expected = name + (".exe" if os.name == "nt" else "")
        if (not path.is_absolute() or path.name != expected or not path.is_file()
                or path.parent.name != folder or not os.access(path, os.X_OK)
                or (target and path.parents[1].name != target)):
            raise ValueError(f"invalid {name} artifact: {path}")
        if target_dir:
            base = path.parents[2 if target else 1]
            if base.resolve() != Path(target_dir).resolve():
                raise ValueError(f"unexpected target directory: {path}")
        key = WORKERS[name]
        if key in paths:
            raise ValueError(f"ambiguous {name} artifact")
        paths[key] = str(path)
    missing = set(WORKERS.values()) - paths.keys()
    if missing:
        raise ValueError(f"missing Cargo artifacts: {sorted(missing)}")
    return paths


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--profile", default="dev")
    parser.add_argument("--target", default=os.environ.get("CARGO_BUILD_TARGET"))
    parser.add_argument("--target-dir", default=os.environ.get("CARGO_TARGET_DIR"))
    parser.add_argument("--github-env", action="store_true")
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    if not args.target_dir:
        metadata = subprocess.check_output([
            "cargo", "metadata", "--locked", "--offline", "--no-deps", "--format-version=1"
        ])
        args.target_dir = json.loads(metadata)["target_directory"]
    build = ["cargo", "build", "--locked", "--workspace", "--bins",
             "--message-format=json-render-diagnostics", "--profile", args.profile]
    if args.offline:
        build.append("--offline")
    if args.target:
        build.extend(["--target", args.target])
    if args.target_dir:
        build.extend(["--target-dir", args.target_dir])
    result = subprocess.run(build, stdout=subprocess.PIPE, check=True)
    paths = collect(result.stdout.splitlines(), args.profile, args.target, args.target_dir)
    if args.github_env:
        with open(os.environ["GITHUB_ENV"], "a", encoding="utf-8") as output:
            for key, path in paths.items():
                if "\n" in path or "\r" in path:
                    raise ValueError("invalid worker path")
                print(f"{key}={path}", file=output)
    elif args.command:
        if args.command[0] != "--" or len(args.command) < 2:
            parser.error("expected -- COMMAND")
        command = args.command[1:]
        env = {**os.environ, **paths}
        if args.target:
            env["CARGO_BUILD_TARGET"] = args.target
        if args.target_dir:
            env["CARGO_TARGET_DIR"] = args.target_dir
        if command[:2] in (["cargo", "test"], ["cargo", "run"]):
            # The default test profile inherits dev. Do not mix a second
            # target/profile selection into this Cargo invocation.
            flags = command[2:]
            if "--" in flags:
                flags = flags[:flags.index("--")]
            if any(arg.split("=")[0] in {"--target", "--target-dir", "--profile", "--release", "-r"}
                   for arg in flags):
                parser.error("select the target, target-dir and profile before --")
            if args.profile != "dev":
                command[2:2] = ["--profile", args.profile]
        return subprocess.call(command, env=env)
    else:
        print(json.dumps(paths))


if __name__ == "__main__":
    sys.exit(main())
