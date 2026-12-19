"""Build the runtime client and record native release imports, outside the workspace."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
WINDOWS = sys.platform == "win32"
TRIPLE = "x86_64-pc-windows-msvc"
TARGET = ["--target", TRIPLE] if WINDOWS else []
BINS = ["oxyde", "oxyde-archive-io-worker", "oxyde-archive-list-worker"]
if WINDOWS:
    BINS += ["oxyde-image-worker", "oxyde-folder-launcher"]
PROBE = "runtime_probe.exe" if WINDOWS else "runtime_probe"


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def output(*args):
    return subprocess.check_output(args, cwd=ROOT, encoding="utf-8").strip()


def dumpbin():
    if tool := shutil.which("dumpbin"):
        return tool
    vswhere = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer/vswhere.exe"
    return output(vswhere, "-products", "*", "-latest", "-find",
                  r"VC\Tools\MSVC\*\bin\Hostx64\x64\dumpbin.exe").splitlines()[0]


def build(directory):
    # Ask Cargo for the exact artifacts. A glob may pick an earlier build or
    # a library compiled with another feature set. Keep this probe out of tests.json.
    args = ["cargo", "build", "--release", "--locked", "--offline", *TARGET, "--lib"]
    for name in BINS:
        args += ["--bin", name]
    log = directory / "cargo.jsonl"
    with log.open("wb") as stream:
        subprocess.run([*args, "--message-format=json-render-diagnostics"], cwd=ROOT,
                       stdout=stream, check=True)
    direct = output("cargo", "tree", "--offline", "--locked", *TARGET, "-p", "oxyde",
                    "-e", "normal", "--depth", "1", "--prefix", "none").splitlines()
    versions = {line.split()[0]: line.split()[1].removeprefix("v") for line in direct}
    libdirs, native, libs, binaries = set(), set(), {}, {}
    for line in log.read_text(encoding="utf-8").splitlines():
        event = json.loads(line)
        if event["reason"] == "build-script-executed":
            native.update(event["linked_paths"])
        if event["reason"] != "compiler-artifact":
            continue
        name = event["target"]["name"]
        if event["executable"] and name in BINS:
            binaries[name] = Path(event["executable"])
        for path in map(Path, event["filenames"]):
            if "proc-macro" in event["target"]["kind"]:
                libdirs.add(path.parent)
            if path.suffix == ".rlib" and (not WINDOWS or TRIPLE in path.parts):
                libdirs.add(path.parent)
                if event["profile"]["opt_level"] == "0":
                    continue
                if name != "oxyde_lib" and not event["package_id"].endswith(f"#{name}@{versions.get(name)}"):
                    continue
                libs.setdefault(name, set()).add(path)
    if binaries.keys() != set(BINS):
        raise ValueError(f"incomplete binary set: {binaries}")
    release = binaries["oxyde"].parent
    files = list(binaries.values())
    if WINDOWS:
        subprocess.run(["cargo", "build", "--offline", "--release", "--locked", *TARGET,
                        "--manifest-path", "shell/oxyde-file-dialog/Cargo.toml",
                        "--target-dir", release.parent.parent], cwd=ROOT, check=True)
        files.extend([release / "oxyde_file_dialog.dll", release / "pdfium.dll"])
    compile_probe(directory, libs, libdirs, native)
    return files, args


def compile_probe(directory, libs, libdirs, native):
    required = ["oxyde_lib"]
    flags = ["--edition=2021", "-O", *TARGET]
    with tempfile.TemporaryDirectory() as tmp:
        scratch = Path(tmp)
        shutil.copyfile(Path(__file__).with_name("runtime_probe.rs"), scratch / "main.rs")
        if WINDOWS:
            flags += ["-C", "target-feature=+crt-static"]
            required.append("windows")
        else:
            required += ["dirs", "libc", "libloading", "rustix", "log"]
            source = ROOT / "src/platform"
            for name in ("linux_worker.rs", "linux_sandbox.rs", "linux_library.rs"):
                shutil.copyfile(source / name, scratch / name)
            shutil.copytree(source / "linux_sandbox", scratch / "linux_sandbox")
        for name in required:
            paths = libs.get(name, set())
            if len(paths) != 1:
                raise ValueError(f"expected one {name} artifact: {paths}")
            flags += ["--extern", f"{name}={next(iter(paths))}"]
        for path in sorted(libdirs):
            flags += ["-L", f"dependency={path}"]
        for path in sorted(native):
            flags += ["-L", path]
        # Response files also work above the Windows command line length limit.
        response = scratch / "rustc.args"
        response.write_text("\n".join(flags) + "\n", encoding="utf-8")
        subprocess.run(["rustc", f"@{response}", scratch / "main.rs", "-o", directory / PROBE],
                       cwd=ROOT, check=True)


def source_revision():
    changed = output("git", "status", "--porcelain", "--", "Cargo.toml", "Cargo.lock", "build.rs",
                     ".cargo", "src", "crates", "vendor", "shell", "assets", "assets_linux", "locales")
    if changed:
        raise ValueError(f"uncommitted build inputs:\n{changed}")
    return output("git", "rev-parse", "HEAD")


def prepare(directory):
    if sys.platform not in ("win32", "linux"):
        raise ValueError("native Windows or Linux required")
    sha = source_revision()
    directory.mkdir(parents=True, exist_ok=False)
    files, command = build(directory)
    tool = [dumpbin(), "/nologo", "/imports"] if WINDOWS else ["readelf", "-d"]
    artifacts = {}
    for source in files:
        dest = directory / source.name
        shutil.copy2(source, dest)
        if not WINDOWS:
            # build-linux-packages.sh installs with -s.
            subprocess.run(["strip", dest], check=True)
        raw = subprocess.check_output([*tool, dest])
        (directory / (source.name + ".imports")).write_bytes(raw)
        imports = []
        for line in raw.decode("utf-8", errors="replace").splitlines():
            if WINDOWS and line.startswith("    ") and line.strip().lower().endswith(".dll"):
                imports.append(line.strip().lower())
            elif not WINDOWS and "(NEEDED)" in line:
                imports.append(line.split("[", 1)[1].split("]", 1)[0])
        if not imports:
            raise ValueError(f"no imports found for {source}")
        artifacts[source.name] = {"size": dest.stat().st_size, "sha256": digest(dest),
                                  "imports": sorted(set(imports))}
    if source_revision() != sha:
        raise ValueError("HEAD changed while building")
    info = {"sha": sha, "rustc": output("rustc", "-vV"), "build": command,
            "lock": digest(ROOT / "Cargo.lock"), "artifacts": artifacts,
            "probe_sha256": digest(directory / PROBE)}
    if WINDOWS:
        info["dialog_lock"] = digest(ROOT / "shell/oxyde-file-dialog/Cargo.lock")
    (directory / "release.json").write_text(json.dumps(info, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    prepare(parser.parse_args().directory.resolve())
