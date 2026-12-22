"""Build the runtime client and record native release imports, outside the workspace."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from perf_protocol import LAYOUT, ROOT, WINDOWS, bins, context, digest, export, git_digest, output, version_info

TRIPLE = "x86_64-pc-windows-msvc"
TARGET = ["--target", TRIPLE] if WINDOWS else []
BINS = bins(WINDOWS)
PROBE = "runtime_probe.exe" if WINDOWS else "runtime_probe"


def dumpbin():
    if tool := shutil.which("dumpbin"):
        return tool
    vswhere = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer/vswhere.exe"
    return output(vswhere, "-products", "*", "-latest", "-find",
                  r"VC\Tools\MSVC\*\bin\Hostx64\x64\dumpbin.exe").splitlines()[0]


def executables(root):
    """Package that owns each shipped executable. Each worker leaves oxyde for its own at lot 10."""
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--offline", "--locked", "--no-deps", "--format-version", "1"], cwd=root))
    owners = {target["name"]: package["name"] for package in metadata["packages"]
              for target in package["targets"] if target["kind"] == ["bin"] and target["name"] in BINS}
    if owners.keys() != set(BINS):
        raise ValueError(f"incomplete binary set: {owners}")
    return owners


def selection(owners):
    """One command for all packages, as the distribution scripts do: Cargo unifies their features."""
    return [arg for name in sorted({"oxyde", *owners.values()}) for arg in ("-p", name)]


def build(directory, root):
    # Ask Cargo for the exact artifacts. A glob may pick an earlier build or
    # a library compiled with another feature set. Keep this probe out of tests.json.
    args = ["cargo", "build", "--release", "--locked", "--offline", *TARGET]
    for name in BINS:
        args += ["--bin", name]
    packages = executables(root)
    # The probe links the owners of the code. The reference (88d9c79f) only has the library
    # of the application, with its own signatures: the exports between the two do not build.
    facade = not (root / "crates/oxyde-search").is_dir()
    log = directory / "cargo.jsonl"
    with log.open("wb") as stream:
        subprocess.run([*args, *(["--lib"] if facade else []), *selection(packages), "--message-format=json-render-diagnostics"],
                       cwd=root, stdout=stream, check=True)
    # The probe links system crates that belong to the native package since the
    # interface left the application. Older exports declare them in oxyde.
    owners = ["-p", "oxyde"]
    native_owner = "oxyde-platform-" + ("windows" if WINDOWS else "linux")
    if (root / "crates" / native_owner).is_dir():
        owners += ["-p", native_owner]
    direct = subprocess.check_output(
        ["cargo", "tree", "--offline", "--locked", *TARGET, *owners, "-e", "normal", "--depth", "1",
         "--no-dedupe", "--prefix", "none"], cwd=root, encoding="utf-8").splitlines()
    versions = {line.split()[0]: line.split()[1].removeprefix("v") for line in direct if line}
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
                if not name.startswith("oxyde_") and not event["package_id"].endswith(f"#{name}@{versions.get(name)}"):
                    continue
                libs.setdefault(name, set()).add(path)
    if binaries.keys() != set(BINS):
        raise ValueError(f"incomplete binary set: {binaries}")
    release = binaries["oxyde"].parent
    files = list(binaries.values())
    if WINDOWS:
        subprocess.run(["cargo", "build", "--offline", "--release", "--locked", *TARGET,
                        "--manifest-path", "shell/oxyde-file-dialog/Cargo.toml",
                        "--target-dir", release.parent.parent], cwd=root, check=True)
        files.extend([release / "oxyde_file_dialog.dll", release / "pdfium.dll"])
    return files, args, packages, compile_probe(directory, libs, libdirs, native, root, facade)


def compile_probe(directory, libs, libdirs, native, root, facade):
    system = "windows" if WINDOWS else "linux"
    required = ["oxyde_lib"] if facade else [
        "oxyde_archive", "oxyde_fs", "oxyde_platform_api", f"oxyde_platform_{system}", "oxyde_search"]
    flags = ["--edition=2021", "-O", "--check-cfg=cfg(facade,test)", *(["--cfg=facade"] if facade else []), *TARGET]
    with tempfile.TemporaryDirectory() as tmp:
        scratch = Path(tmp)
        shutil.copyfile(Path(__file__).with_name("runtime_probe.rs"), scratch / "main.rs")
        flags.append(f"--remap-path-prefix={scratch}=migration-probe")
        probe_source = digest(scratch / "main.rs")
        if WINDOWS:
            flags += ["-C", "target-feature=+crt-static"]
            required.append("windows")
        else:
            required += ["dirs", "libc", "libloading", "rustix", "log"]
            # The copied Linux launcher uses the shared flag since lot 5a.
            # Older reference exports have neither the import nor the member.
            if "oxyde_preview_protocol" in libs:
                required.append("oxyde_preview_protocol")
            source = root / LAYOUT["platform"]
            if not (source / "linux_worker.rs").is_file():
                source = root / LAYOUT["legacy_platform"]
            for name in LAYOUT["linux_modules"]:
                copy = shutil.copytree if (source / name).is_dir() else shutil.copyfile
                copy(source / name, scratch / name)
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
                       cwd=root, check=True)
        return probe_source


def source_revision():
    changed = output("git", "status", "--porcelain", "--", "Cargo.toml", "Cargo.lock",
                     ".cargo", "crates", "vendor", "shell", "assets", "assets_linux", "locales")
    if changed:
        raise ValueError(f"uncommitted build inputs:\n{changed}")
    return output("git", "rev-parse", "HEAD")


def prepare(directory, ref=None, scratch=None):
    if sys.platform not in ("win32", "linux"):
        raise ValueError("native Windows or Linux required")
    version = version_info(ref or source_revision())
    sha = version["sha"]
    directory.mkdir(parents=True, exist_ok=False)
    if ref:
        # Cargo refuses an export without its own workspace table below this one.
        with tempfile.TemporaryDirectory(dir=scratch or ROOT / "target") as tmp:
            root = Path(tmp) / "src"
            export(sha, root)
            record(directory, root, version)
    else:
        record(directory, ROOT, version)


def record(directory, root, version):
    sha = version["sha"]
    files, command, packages, probe_source = build(directory, root)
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
    if root == ROOT and source_revision() != sha:
        raise ValueError("HEAD changed while building")
    info = {**version, "rustc": output("rustc", "-vV"), "build": command,
            "packages": packages, **context(), "probe_source": probe_source, "driver": digest(Path(__file__)),
            "artifacts": artifacts,
            "probe_sha256": digest(directory / PROBE)}
    if WINDOWS:
        info["dialog_lock"] = git_digest(sha, "shell/oxyde-file-dialog/Cargo.lock")
    (directory / "release.json").write_text(json.dumps(info, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--sha")
    parser.add_argument("--scratch", type=Path, help="existing folder for the export, outside the repository for 88d9c79f")
    args = parser.parse_args()
    prepare(args.directory.resolve(), args.sha, args.scratch and args.scratch.resolve(strict=True))
