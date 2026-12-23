#!/usr/bin/env python3
"""Check the workspace members, their native production trees and their features."""
import argparse
import functools
import json
import subprocess
import sys
import tempfile
import tomllib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
IMAGE = "oxyde-image-worker"
ARCHIVE_WORKERS = {"oxyde-archive-io-worker", "oxyde-archive-list-worker"}
WORKERS = ARCHIVE_WORKERS | {IMAGE}
LAUNCHER = "oxyde-folder-launcher"
APPLICATION = "oxyde"
# What `cargo run` resolves together, and `cargo build` builds without a selection.
DEFAULTS = {APPLICATION, LAUNCHER} | WORKERS
LIBRARIES = {
    "oxyde-core", "oxyde-archive-protocol", "oxyde-preview-protocol", "oxyde-preview",
    "oxyde-archive-codec", "oxyde-platform-api", "oxyde-worker-runtime",
    "oxyde-platform-windows", "oxyde-platform-linux", "oxyde-rename",
    "oxyde-config", "oxyde-fs", "oxyde-search", "oxyde-archive",
}


def reachable(policies, roots):
    """Members a library may reach: the matrix edges of `roots`, followed transitively."""
    seen, stack = set(), list(roots)
    while stack:
        dep = stack.pop()
        if dep not in seen:
            seen.add(dep)
            stack.extend(policies.get("oxyde-" + dep, {}).get("deps", []))
    return {"oxyde-" + dep for dep in seen}


def cargo(root, command, *args):
    return subprocess.check_output(
        ["cargo", command, "--offline", "--locked", *args], cwd=root, encoding="utf-8"
    )


def check(root, triple, members_only=False):
    matrix = tomllib.loads(Path(__file__).with_name("crate-map.toml").read_text(encoding="utf-8"))
    policies = {("oxyde-" + k if k != "oxyde" else k): v for k, v in matrix["crates"].items()}
    manifest = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    if "package" in manifest:
        raise ValueError("the root manifest must stay virtual")
    metadata = json.loads(cargo(root, "metadata", "--no-deps", "--format-version", "1"))
    members = {p["name"]: p for p in metadata["packages"] if p["id"] in metadata["workspace_members"]}
    if len(members) != len(metadata["workspace_members"]) or not members.keys() <= policies.keys():
        raise ValueError(f"unmapped or duplicate workspace member: {members.keys() - policies.keys()}")
    workspace = manifest["workspace"]
    expected = {(root / path / "Cargo.toml").resolve() for path in workspace["members"]}
    actual = {Path(p["manifest_path"]).resolve() for p in members.values()}
    if APPLICATION not in members or expected != actual:
        raise ValueError(f"unexpected workspace members: {actual ^ expected}")
    defaults = {name for name, p in members.items() if p["id"] in metadata["workspace_default_members"]}
    if defaults != DEFAULTS & members.keys():
        raise ValueError(f"unexpected default members: {defaults ^ (DEFAULTS & members.keys())}")
    for name, package in members.items():
        path = Path(package["manifest_path"]).resolve()
        data = tomllib.loads(path.read_text(encoding="utf-8"))
        if (package["version"] != workspace["package"]["version"]
                or data["package"]["version"] != {"workspace": True}):
            raise ValueError(f"{name} must inherit the workspace version")
        if any(data["package"].get(key) != {"workspace": True} for key in ("edition", "license")):
            raise ValueError(f"{name} must inherit the workspace edition and licence")
        if data.get("lints") != {"workspace": True}:
            raise ValueError(f"{name} must follow the workspace lints")
        if package["publish"] != []:
            raise ValueError(f"{name} must not be publishable")
        policy = policies[name]
        allowed = set(policy["deps"])
        test_allowed = allowed.union(policy.get("dev", []))
        for dep in package["dependencies"]:
            target = dep["name"]
            if name in ("oxyde-platform-windows", "oxyde-platform-linux"):
                os = name.removeprefix("oxyde-platform-")
                if dep["target"] != f'cfg(target_os = "{os}")':
                    raise ValueError(f"{name}: ungated {dep['kind'] or 'normal'} dependency {target}")
            # The Windows worker reads an inherited handle, without the platform behind it.
            if (name == "oxyde-archive-list-worker" and target.startswith("oxyde-platform-")
                    and dep["target"] != 'cfg(target_os = "linux")'):
                raise ValueError(f"{name}: ungated {dep['kind'] or 'normal'} dependency {target}")
            if name == "oxyde-worker-runtime" and (target == "oxyde" or target.startswith("oxyde-")):
                raise ValueError(f"{name} -> {target} ({dep['kind'] or 'normal'})")
            if target not in members:
                continue
            permitted = test_allowed if dep["kind"] == "dev" else allowed
            if ((target == "oxyde-integration-tests" and dep["kind"] != "dev")
                    or target.removeprefix("oxyde-") not in permitted):
                raise ValueError(f"{name} -> {target} ({dep['kind'] or 'normal'})")
    if members_only:
        return []
    # Most trees serve several members.
    read = functools.cache(lambda *arguments: cargo(root, "tree", *arguments))
    owners = {}
    features = {}
    for name, package in members.items():
        for target in package["targets"]:
            worker = target["name"]
            if "bin" not in target["kind"] or worker not in WORKERS:
                continue
            if worker in owners or name != worker:
                raise ValueError(f"duplicate or unexpected owner: {worker} in {name}")
            owners[worker] = name
            features.setdefault(name, set()).update(target.get("required-features", []))
    if owners.keys() != WORKERS:
        raise ValueError(f"missing worker: {WORKERS - owners.keys()}")

    def tree(package=None, inverse=(), edges="normal", versioned=False, prune=()):
        selection = ["-p", package] if package else ["--workspace"]
        for name, flags in features.items():
            if not package or name == package:
                for flag in sorted(flags):
                    selection.extend(["--features", f"{name}/{flag}"])
        for dependency in sorted(prune):
            selection.extend(["--prune", dependency])
        for dependency in sorted(inverse):
            selection.extend(["-i", dependency])
        text = read(*selection, "--target", triple, "-e", edges,
                     "--prefix", "none", "--format", "{p}")
        packages = {tuple(line.split()[:2]) for line in text.splitlines() if line.strip()}
        result = {name for name, _ in packages}
        expected = ({dep.partition("@")[0] for dep in inverse} if inverse
                    else {package} if package else members.keys())
        if not expected <= result:
            raise ValueError(f"incomplete Cargo tree: {expected - result}")
        if versioned:
            # Cargo requires explicit versions for ambiguous inverse roots.
            return {(name, f"{name}@{version.removeprefix('v')}") for name, version in packages}
        return result

    def resolved_features(*selection):
        """Features of each package, build scripts included, tests excluded."""
        found = {}
        for line in read(*selection, "--target", triple, "-e", "normal,build",
                          "--prefix", "none", "--format", "{p}|{f}").splitlines():
            package, _, enabled = line.removesuffix(" (*)").partition("|")
            if package:
                found.setdefault(tuple(package.split()[:2]), set()).add(enabled)
        return found

    # `cargo run` and `cargo build --workspace --bins` share their target folder: a package
    # resolved with other features would be compiled again by each of them. Without a
    # selection, Cargo resolves the default members, as `cargo run` does.
    violations = []
    everything = resolved_features("--workspace")
    for package, enabled in sorted(resolved_features().items()):
        if enabled != everything[package]:
            violations.append(f"{package[0]}: features differ between the default members and the workspace")
        # The default members cover the published selection: test code must stay out of it.
        if any("test-support" in line.split(",") for line in enabled):
            violations.append(f"{package[0]}: test-support enabled outside tests")

    # Invert the unified graph, including feature activations by other members.
    unified = tree(inverse={"gpui"}) if "gpui" in tree() else set()
    for name in sorted(members):
        image = name == owners[IMAGE]
        forbidden = "gpui" in policies[name].get("forbid", [])
        if not image and not forbidden:
            continue
        dependencies = tree(name)
        if name in LIBRARIES | ARCHIVE_WORKERS | {LAUNCHER}:
            # Check build edges too. Only test builds may reach the extra dev members.
            banned = {dep.replace("-", "_") for dep in policies[name]["forbid"]}
            banned.update(policies[name].get("forbid_resolved", []))
            # A matrix edge brings the members its target may reach, never more.
            allowed = {name} | reachable(policies, policies[name]["deps"])
            test_allowed = allowed | reachable(policies, policies[name].get("dev", []))
            def unexpected_dependency(dep, permitted):
                internal = dep in members or (name == "oxyde-worker-runtime" and dep.startswith("oxyde-"))
                return dep.replace("-", "_") in banned or (internal and dep not in permitted)

            for edges, permitted in (("normal,build", allowed), ("normal,build,dev", test_allowed)):
                resolved = tree(name, edges=edges)
                unexpected = {dep for dep in resolved
                              if unexpected_dependency(dep, permitted)}
                if edges == "normal,build":
                    unexpected.update(resolved.intersection(policies[name].get("forbid_standalone", [])))
                # Native test hosts also decode PNGs and, on Linux, handle tar files.
                # Check every other route, including direct dev-dependencies.
                native = {"oxyde-platform-windows", "oxyde-platform-linux"} & resolved
                via_host = set(policies[name].get("native_test_only", [])) if edges.endswith(",dev") else set()
                if unexpected & via_host and native:
                    other = tree(name, edges=edges, prune=native)
                    unexpected -= via_host - other
                if unexpected:
                    violations.append(f"{name} ({edges}): {sorted(unexpected)}")
                # Other members can enable codecs on an otherwise raw pixel dependency.
                workspace_deps = tree(edges=edges, versioned=True)
                blocked = {spec for dep, spec in workspace_deps
                           if unexpected_dependency(dep, permitted)}
                host_specs = {spec for spec in blocked if spec.partition("@")[0] in via_host}
                if native and host_specs and name not in tree(inverse=host_specs, edges=edges, prune=native):
                    blocked -= host_specs
                if blocked and name in tree(inverse=blocked, edges=edges):
                    violations.append(f"{name} ({edges}): forbidden unified dependency")
        isolated = "gpui" in dependencies
        shared = name in unified
        print(f"{name}: gpui isolated={isolated} workspace={shared} ({triple})")
        if forbidden and (isolated or shared):
            violations.append(name)
        if image and "windows" in triple and not (isolated and shared):
            violations.append(f"{IMAGE}: missing SVG dependency")
        if name == IMAGE and "linux" in triple and (isolated or shared):
            violations.append(f"{IMAGE}: Linux stub depends on GPUI")
    return violations


def synthetic(root, triple):
    """Workspaces of the self-test, written one after another in `root`."""
    # Local non-member dependencies avoid a synthetic workspace member named gpui.
    for folder in ("bridge", "gpui", "flate2", APPLICATION, LAUNCHER, *LIBRARIES, *WORKERS):
        (root / folder / "src").mkdir(parents=True)
        (root / folder / "src/lib.rs").touch()
        (root / folder / "src/main.rs").touch()
    (root / "gpui/Cargo.toml").write_text('[package]\nname="gpui"\nversion="1.0.0"\n')
    (root / "flate2/Cargo.toml").write_text(
        '[package]\nname="flate2"\nversion="1.0.0"\n[features]\ntest-support=[]\n')
    (root / "bridge/Cargo.toml").write_text(
        '[package]\nname="bridge"\nversion="1.0.0"\n[dependencies]\n'
        'gpui={path="../gpui",optional=true}\nflate2={path="../flate2",optional=true}\n')

    platform = '{path="../oxyde-platform-linux"}'
    # The image worker rasterizes SVG with GPUI on Windows and is empty elsewhere.
    image = "[target.'cfg(windows)'.dependencies]\ngpui={path=\"../gpui\"}\n"

    def member(name, dependencies, folder=None, version="version.workspace=true", publish="publish=false",
               lints="workspace=true"):
        (root / (folder or name) / "Cargo.toml").write_text(
            f'[package]\nname="{name}"\n{version}\n{publish}\nedition.workspace=true\nlicense.workspace=true\n'
            f'[lints]\n{lints}\n[dependencies]\n{dependencies}')

    def resolve(extracted=IMAGE, mode="clean", application="", package=""):
        members = {APPLICATION, extracted, *WORKERS}
        outside = ',"oxyde-platform-linux"' if mode.endswith("gated") else ""
        defaults = {APPLICATION} if mode == "defaults" else members & DEFAULTS
        (root / "Cargo.toml").write_text(
            f'{package}[workspace.package]\nversion="1.0.0"\nedition="2021"\nlicense="GPL-3.0-only"\n'
            f'[workspace.lints.clippy]\nall="warn"\n[workspace]\nresolver="2"\n'
            f'members={json.dumps(sorted(members))}\ndefault-members={json.dumps(sorted(defaults))}\n'
            f'exclude=["gpui","bridge","flate2"{outside}]\n')
        application += 'gpui={path="../gpui"}\n'
        if mode == "unified":
            application += 'bridge={path="../bridge",features=["gpui"]}\n'
        if mode == "unified-compression":
            application += 'bridge={path="../bridge",features=["flate2"]}\n'
        if mode == "unaligned":
            application += 'bridge={path="../bridge"}\n'
        if mode == "test-support":
            application += 'flate2={path="../flate2",features=["test-support"]}\n'
        if mode == "dev-test-support":
            application += '[dev-dependencies]\nflate2={path="../flate2",features=["test-support"]}\n'
        member(APPLICATION, application)
        for worker in WORKERS - {extracted}:
            member(worker, image if worker == IMAGE else "")
        deps = {"direct": 'gpui={path="../gpui"}', "unified": 'bridge={path="../bridge"}',
                "unified-compression": 'bridge={path="../bridge"}',
                "compression": 'bridge={path="../bridge",features=["flate2"]}',
                "unaligned": 'bridge={path="../bridge",features=["flate2"]}',
                "ungated": f'oxyde-platform-linux={platform}',
                "gated": f"[target.'cfg(target_os = \"linux\")'.dependencies]\noxyde-platform-linux={platform}",
                "indirect": 'bridge={path="../bridge",features=["gpui"]}',
                "build-gpui": '[build-dependencies]\nbridge={path="../bridge",features=["gpui"]}',
                "dev-codec": '[dev-dependencies]\nbridge={path="../bridge",features=["flate2"]}',
                "dev": '[dev-dependencies]\ngpui={path="../gpui"}',
                "clean": image if extracted == IMAGE else ""}
        member("typo" if mode == "typo" else extracted, deps.get(mode, ""), extracted,
               'version="1.0.0"' if mode == "fixed" else "version.workspace=true",
               "" if mode == "publishable" else "publish=false",
               'clippy.all="allow"' if mode == "lints" else "workspace=true")
        subprocess.run(["cargo", "generate-lockfile", "--offline", "--quiet"], cwd=root, check=True)
        return check(root, triple)

    def refused(message, *args, **kwargs):
        try:
            resolve(*args, **kwargs)
        except ValueError as error:
            if message not in str(error):
                raise
        else:
            raise ValueError(f"accepted despite: {message}")

    return resolve, refused


def self_test(triple):
    policies = {"oxyde-" + k: v for k, v in {
        "core": {"deps": []}, "protocol": {"deps": ["core"]}, "api": {"deps": ["core", "protocol"]},
        "runtime": {"deps": []}, "native": {"deps": ["api", "runtime"]},
        "config": {"deps": ["core", "api"], "dev": ["native"]}}.items()}
    if (reachable(policies, policies["oxyde-config"]["deps"]) != {"oxyde-core", "oxyde-api", "oxyde-protocol"}
            or "oxyde-runtime" not in reachable(policies, policies["oxyde-config"]["dev"])):
        raise ValueError("wrong transitive matrix edges")
    # Each decision resolves a workspace of its own; four folders run them side by side.
    decisions = [(library, mode, mode != "clean") for library in ("oxyde-fs", "oxyde-platform-api", "oxyde-preview-protocol")
                 for mode in ("clean", "compression", "dev-codec", "dev", "build-gpui", "unified", "unified-compression")]
    decisions += [("oxyde-core", mode, mode != "clean") for mode in ("clean", "compression")]
    decisions += [("oxyde-archive-protocol", mode, mode != "clean") for mode in ("clean", "compression", "dev-codec", "dev")]
    decisions += [(library, mode, mode in {"dev", "build-gpui", "indirect", "unified"})
                  for library in ("oxyde-preview", "oxyde-archive-codec")
                  for mode in ("clean", "compression", "dev-codec", "dev", "build-gpui", "indirect", "unified")]
    decisions += [("oxyde-worker-runtime", mode, mode != "clean")
                  for mode in ("clean", "dev", "build-gpui", "direct", "indirect", "unified")]
    decisions += [(worker, mode, mode not in {"clean", "compression"}) for worker in sorted(ARCHIVE_WORKERS | {LAUNCHER})
                  for mode in ("clean", "compression", "dev", "build-gpui", "direct", "indirect", "unified")]
    decisions += [(IMAGE, mode, (mode == "direct") != ("windows" in triple)) for mode in ("dev", "direct")]

    def decide(share):
        with tempfile.TemporaryDirectory() as tmp:
            resolve, _ = synthetic(Path(tmp), triple)
            for name, mode, expected in share:
                if bool(resolve(name, mode)) != expected:
                    raise ValueError(f"wrong decision for {name}: {mode}")

    with ThreadPoolExecutor(4) as pool:
        list(pool.map(decide, [decisions[i::4] for i in range(4)]))
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        resolve, refused = synthetic(root, triple)
        if resolve():
            raise ValueError("unexpected rejection of a clean workspace")
        refused("virtual", package='[package]\nname="root"\nversion="1.0.0"\n[lib]\npath="oxyde/src/lib.rs"\n')
        refused("default members", mode="defaults")
        # Every edge of the application follows the matrix.
        for library, permitted in (("oxyde-fs", True), ("oxyde-archive-codec", False), ("oxyde-rename", False)):
            edge = f'{library}={{path="../{library}"}}\n'
            if not permitted:
                refused(f"oxyde -> {library}", library, application=edge)
            elif resolve(library, application=edge):
                raise ValueError(f"unexpected rejection of {library}")
        # A helper executable shares its features with the application; another member does not.
        for name, differs in (("oxyde-archive-io-worker", False), ("oxyde-archive-codec", True)):
            if any("features differ" in line for line in resolve(name, "unaligned")) != differs:
                raise ValueError(f"wrong decision on the features of the application and {name}")
        # Only a dev-dependency may enable the test code of a package.
        for mode, shipped in (("test-support", True), ("dev-test-support", False)):
            if any("test-support" in line for line in resolve(mode=mode)) != shipped:
                raise ValueError(f"wrong decision on the features of the application: {mode}")
        (root / "oxyde-platform-linux/Cargo.toml").write_text(
            '[package]\nname="oxyde-platform-linux"\nversion="1.0.0"\n')
        if resolve("oxyde-archive-list-worker", "gated"):
            raise ValueError("unexpected rejection of the Linux list worker's platform")
        refused("ungated", "oxyde-archive-list-worker", "ungated")
        for mode, message in (("typo", "unmapped"), ("fixed", "inherit"), ("publishable", "publishable"), ("lints", "lints")):
            refused(message, IMAGE, mode)
    print("self-test: ok")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--target")
    parser.add_argument("--members-only", action="store_true")
    args = parser.parse_args()
    try:
        version = subprocess.check_output(["rustc", "-vV"], encoding="utf-8")
        triple = args.target or next(s.split()[1] for s in version.splitlines() if s.startswith("host:"))
        if args.self_test:
            self_test(triple)
        elif violations := check(ROOT, triple, args.members_only):
            sys.exit(f"unexpected production graph: {', '.join(violations)}")
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f"worker graph: {error}")
