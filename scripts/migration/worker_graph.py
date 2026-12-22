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
ARCHIVE_WORKERS = {"oxyde-archive-io-worker", "oxyde-archive-list-worker"}
WORKERS = ARCHIVE_WORKERS | {IMAGE}
LAUNCHER = "oxyde-folder-launcher"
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
    metadata = json.loads(cargo(root, "metadata", "--no-deps", "--format-version", "1"))
    members = {p["name"]: p for p in metadata["packages"] if p["id"] in metadata["workspace_members"]}
    if len(members) != len(metadata["workspace_members"]) or not members.keys() <= policies.keys():
        raise ValueError(f"unmapped or duplicate workspace member: {members.keys() - policies.keys()}")
    manifest = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    workspace = manifest["workspace"]
    expected = {(root / path / "Cargo.toml").resolve() for path in workspace["members"]}
    if "package" in manifest:
        expected.add((root / "Cargo.toml").resolve())
    actual = {Path(p["manifest_path"]).resolve() for p in members.values()}
    if ("oxyde" not in members or expected != actual
            or metadata["workspace_default_members"] != [members["oxyde"]["id"]]):
        raise ValueError(f"unexpected workspace members or defaults: {actual ^ expected}")
    for name, package in members.items():
        path = Path(package["manifest_path"]).resolve()
        data = tomllib.loads(path.read_text(encoding="utf-8"))
        if (package["version"] != workspace["package"]["version"]
                or data["package"]["version"] != {"workspace": True}):
            raise ValueError(f"{name} must inherit the workspace version")
        facade = path == (root / "Cargo.toml").resolve()
        if facade and name != "oxyde":
            raise ValueError("unexpected transition package")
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
                    or (not facade and target.removeprefix("oxyde-") not in permitted)):
                raise ValueError(f"{name} -> {target} ({dep['kind'] or 'normal'})")
    if members_only:
        return []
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
        text = cargo(root, "tree", *selection, "--target", triple, "-e", edges,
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

    # Invert the unified graph, including feature activations by other members.
    unified = tree(inverse={"gpui"}) if "gpui" in tree() else set()
    violations = []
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
    for worker, owner in sorted(owners.items()):
        if owner == "oxyde":
            print(f"{worker}: shared package, verify source and native imports separately")
    return violations


def self_test(triple):
    policies = {"oxyde-" + k: v for k, v in {
        "core": {"deps": []}, "protocol": {"deps": ["core"]}, "api": {"deps": ["core", "protocol"]},
        "runtime": {"deps": []}, "native": {"deps": ["api", "runtime"]},
        "config": {"deps": ["core", "api"], "dev": ["native"]}}.items()}
    if (reachable(policies, policies["oxyde-config"]["deps"]) != {"oxyde-core", "oxyde-api", "oxyde-protocol"}
            or "oxyde-runtime" not in reachable(policies, policies["oxyde-config"]["dev"])):
        raise ValueError("wrong transitive matrix edges")
    # Local non-member dependencies avoid a synthetic workspace member named gpui.
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        for folder in (".", "bridge", "gpui", "flate2", LAUNCHER, *LIBRARIES, *WORKERS):
            (root / folder / "src").mkdir(parents=True)
            (root / folder / "src/lib.rs").touch()
            (root / folder / "src/main.rs").touch()
        (root / "gpui/Cargo.toml").write_text('[package]\nname="gpui"\nversion="1.0.0"\n')
        (root / "flate2/Cargo.toml").write_text('[package]\nname="flate2"\nversion="1.0.0"\n')
        (root / "bridge/Cargo.toml").write_text(
            '[package]\nname="bridge"\nversion="1.0.0"\n[dependencies]\n'
            'gpui={path="../gpui",optional=true}\nflate2={path="../flate2",optional=true}\n')

        platform = '{path="../oxyde-platform-linux"}'

        def resolve(extracted=None, mode="dev"):
            member = f'"{extracted}"' if extracted else ""
            outside = ',"oxyde-platform-linux"' if mode.endswith("gated") else ""
            manifest = ('[package]\nname="oxyde"\nversion.workspace=true\n[workspace.package]\nversion="1.0.0"\n[workspace]\nresolver="2"\n'
                        f'members=[{member}]\nexclude=["gpui","bridge","flate2"{outside}]\n'
                        '[dependencies]\ngpui={path="gpui"}\n')
            if mode == "unified":
                manifest += 'bridge={path="bridge",features=["gpui"]}\n'
            if mode == "unified-compression":
                manifest += 'bridge={path="bridge",features=["flate2"]}\n'
            for worker in sorted(WORKERS - {extracted}):
                manifest += f'[[bin]]\nname="{worker}"\npath="{worker}/src/main.rs"\n'
            (root / "Cargo.toml").write_text(manifest)
            if extracted:
                name = "typo" if mode == "typo" else extracted
                deps = {"direct": 'gpui={path="../gpui"}', "unified": 'bridge={path="../bridge"}',
                        "unified-compression": 'bridge={path="../bridge"}',
                        "compression": 'bridge={path="../bridge",features=["flate2"]}',
                        "ungated": f'oxyde-platform-linux={platform}',
                        "gated": f"[target.'cfg(target_os = \"linux\")'.dependencies]\noxyde-platform-linux={platform}",
                        "indirect": 'bridge={path="../bridge",features=["gpui"]}',
                        "build-gpui": '[build-dependencies]\nbridge={path="../bridge",features=["gpui"]}',
                        "dev-codec": '[dev-dependencies]\nbridge={path="../bridge",features=["flate2"]}',
                        "dev": '[dev-dependencies]\ngpui={path="../gpui"}'}
                version = 'version="1.0.0"' if mode == "fixed" else "version.workspace=true"
                (root / extracted / "Cargo.toml").write_text(
                    f'[package]\nname="{name}"\n{version}\n[dependencies]\n' + deps.get(mode, ""))
            subprocess.run(["cargo", "generate-lockfile", "--offline", "--quiet"], cwd=root, check=True)
            return check(root, triple)

        if resolve():
            raise ValueError("unexpected rejection of shared root")
        if resolve("oxyde-core", "clean") or not resolve("oxyde-core", "compression"):
            raise ValueError("wrong decision for indirect compression in oxyde-core")
        for mode in ("clean", "compression", "dev-codec", "dev", "build-gpui", "unified", "unified-compression"):
            if bool(resolve("oxyde-fs", mode)) != (mode != "clean"):
                raise ValueError(f"wrong decision for file engine: {mode}")
            if bool(resolve("oxyde-platform-api", mode)) != (mode != "clean"):
                raise ValueError(f"wrong decision for platform API: {mode}")
            if bool(resolve("oxyde-preview-protocol", mode)) != (mode != "clean"):
                raise ValueError(f"wrong decision for preview protocol: {mode}")
        for mode in ("clean", "compression", "dev-codec", "dev"):
            if bool(resolve("oxyde-archive-protocol", mode)) != (mode != "clean"):
                raise ValueError(f"wrong decision for archive protocol: {mode}")
        for mode in ("clean", "compression", "dev-codec", "dev", "build-gpui", "indirect", "unified"):
            expected = mode in {"dev", "build-gpui", "indirect", "unified"}
            if bool(resolve("oxyde-preview", mode)) != expected:
                raise ValueError(f"wrong decision for preview: {mode}")
            if bool(resolve("oxyde-archive-codec", mode)) != expected:
                raise ValueError(f"wrong decision for archive codec: {mode}")
        for mode in ("clean", "dev", "build-gpui", "direct", "indirect", "unified"):
            if bool(resolve("oxyde-worker-runtime", mode)) != (mode != "clean"):
                raise ValueError(f"wrong decision for worker runtime: {mode}")
        for worker in sorted(ARCHIVE_WORKERS | {LAUNCHER}):
            for mode in ("clean", "compression", "dev", "build-gpui", "direct", "indirect", "unified"):
                expected = mode not in {"clean", "compression"}
                if bool(resolve(worker, mode)) != expected:
                    raise ValueError(f"wrong decision for {worker}: {mode}")
        for mode in ("dev", "direct"):
            expected = (mode == "direct") != ("windows" in triple)
            if bool(resolve(IMAGE, mode)) != expected:
                raise ValueError(f"wrong image decision: {mode}")
        (root / "oxyde-platform-linux/Cargo.toml").write_text(
            '[package]\nname="oxyde-platform-linux"\nversion="1.0.0"\n')
        if resolve("oxyde-archive-list-worker", "gated"):
            raise ValueError("unexpected rejection of the Linux list worker's platform")
        try:
            resolve("oxyde-archive-list-worker", "ungated")
        except ValueError as error:
            if "ungated" not in str(error):
                raise
        else:
            raise ValueError("ungated platform escaped detection")
        for mode, message in (("typo", "unmapped"), ("fixed", "inherit")):
            try:
                resolve(IMAGE, mode)
            except ValueError as error:
                if message not in str(error):
                    raise
            else:
                raise ValueError(f"{mode} member escaped detection")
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
