"""Time a real GPUI window in a private, instrumented export of a chosen commit."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import statistics
import subprocess
import tempfile

from build_perf import SUFFIX, revisions
from perf_protocol import (LAYOUT, WINDOWS, context, digest, environment, export, order, output,
                           require, validate_versions, version_info)
from release_probe import BINS, TARGET, TRIPLE, executables, selection
from runtime_perf import corpus, manifest, summarize

PROBE = Path(__file__).with_name("ui_probe.rs")


def patch(path, before, after):
    source = path.read_text(encoding="utf-8")
    require(source.count(before) == 1, f"ambiguous probe location: {path} {before}")
    path.write_text(source.replace(before, after), encoding="utf-8")


def instrument(root):
    main = root / LAYOUT["main"]
    if not main.is_file():
        main = root / LAYOUT["legacy_main"]
    # The interface left the binary at lot 9; the reference keeps it as a module.
    package = root / LAYOUT["ui"]
    ui, prefix, paths = ((package / "src", "oxyde_ui", "oxyde_platform_api") if package.is_dir()
                         else (root / LAYOUT["legacy_ui"], "ui", "oxyde_lib"))
    if package.is_dir():
        # The probe reads the peak memory. The lock already lists windows for the tests.
        with (package / "Cargo.toml").open("a", encoding="utf-8") as stream:
            stream.write("""
[target.'cfg(windows)'.dependencies]
windows = { version = "0.62.2", features = ["Win32_System_ProcessStatus", "Win32_System_Threading"] }
""")
    app = ui / "app"
    # Paths of the services in the entry point, before and after the facade.
    native, contract, storage = (("oxyde_lib::platform::", "oxyde_lib::platform::", "oxyde_lib")
                                 if "oxyde_lib::" in main.read_text(encoding="utf-8")
                                 else ("native::", "", "oxyde_platform_api"))
    window = root / LAYOUT["window"]
    # One timestamp pair around layout and paint, outside presentation and vsync.
    patch(window, "pub struct Window {", """pub struct Window {
    #[doc(hidden)]
    pub migration_row: Option<usize>,
    #[doc(hidden)]
    pub migration_draw: Option<(usize, f64)>,""")
    patch(window, "requested_autoscroll: None,", """requested_autoscroll: None,
            migration_row: None,
            migration_draw: None,""")
    patch(window, "self.draw_roots(cx);", """self.migration_row = None;
            let started = std::time::Instant::now();
            self.draw_roots(cx);
            if let Some(row) = self.migration_row {
                self.migration_draw = Some((row, started.elapsed().as_secs_f64() * 1000.));
            }""")
    # A fresh portable profile starts in Grid. Carry the visible row through
    # the existing bounds canvas so only a painted grid can advance the probe.
    grid = ui / LAYOUT["grid"]
    patch(grid, "let list = {", "let migration_row;\n        let list = {")
    patch(grid, "let scroll_handle = handle.clone();", """migration_row = visible.range.start;
            let scroll_handle = handle.clone();""")
    patch(grid, "move |_, bounds: Bounds<Pixels>, _, cx| {", """move |_, bounds: Bounds<Pixels>, window, cx| {
                        window.migration_row = Some(migration_row);""")
    life = app / "main_windows/lifecycle.rs"
    shutil.copyfile(PROBE, app / "probe.rs")
    patch(app / "mod.rs", "pub(crate) mod viewer;", "pub mod probe;\npub(crate) mod viewer;")
    patch(main, "fn main() {", f"fn main() {{\n    {prefix}::app::probe::START.set(std::time::Instant::now()).unwrap();")
    patch(main, "    initialize_logging();", f"    assert!({storage}::app_paths::is_portable());\n    initialize_logging();")
    patch(main, native + "platform().startup_locations();",
          'vec![std::env::var("OXYDE_PROBE_FOLDER").unwrap()];')
    patch(main, native + "platform().claim_instance(&startup_locations)", contract + "InstanceClaim::Alone")
    for action in ("refresh_system_menus", "refresh_file_chooser_setting", "refresh_folder_handler"):
        patch(main, f"this.{action}(cx);", "")
    patch(main, 'trace_shutdown_stage("GPUI event loop returned");', f"{prefix}::app::probe::finish();")
    patch(app / "updates.rs", "if !receives_updates() {",
          f"if {paths}::app_paths::is_portable() || !receives_updates() {{")
    patch(life, "        WindowOptions {", "        WindowOptions {\n            focus: false,")
    patch(life, "let closing = app.clone();", """super::super::probe::Run::default().schedule(app.clone(), window);
            let closing = app.clone();""")
    patch(app / "viewer/text.rs", "impl TextFile {", """impl TextFile {
    pub(super) fn probe_matches(&self) -> bool {
        self.text.as_str() == format!("{:<128}", "00000 oxyde-needle\\n")
    }""")
    patch(app / "viewer/content_render.rs", "Content::Text(text) => {", """Content::Text(text) => {
                assert!(self.file.as_ref().is_some_and(|file| file.name == "00000.txt"));
                assert!(text.probe_matches());
                let _ = super::super::probe::PREVIEW.set(());""")


def build(scratch, out, ref):
    version = version_info(ref)
    out.mkdir(parents=True)
    with tempfile.TemporaryDirectory(dir=scratch) as tmp:
        root = Path(tmp) / "src"
        export(version["sha"], root)
        instrument(root)
        target = scratch / "ui-target" / version["sha"]
        cmd = ["cargo", "build", "--release", "--offline", "--locked", *TARGET]
        for name in BINS:
            cmd.extend(["--bin", name])
        subprocess.run([*cmd, *selection(executables(root)), "--target-dir", str(target)], check=True, cwd=root)
        release = (target / TRIPLE if WINDOWS else target) / "release"
        names = [name + SUFFIX for name in BINS] + (["pdfium.dll"] if WINDOWS else [])
        for name in names:
            shutil.copy2(release / name, out / name)
        info = dict(**context(), **version, command=cmd, target=str(target), rustc=output("rustc", "-vV"),
                    probe=digest(PROBE), driver=digest(Path(__file__)),
                    artifacts={name: digest(out / name) for name in names})
        (out / "ui.json").write_text(json.dumps(info, indent=2), encoding="utf-8")


def errors(path):
    known = unexpected = sessions = 0
    closing = False
    for line in path.read_text(encoding="utf-8").splitlines():
        if " INFO oxyde: session start;" in line:
            sessions += 1
            closing = False
        if " INFO oxyde: shutdown requested: migration probe" in line:
            closing = True
        if " ERROR " in line:
            if closing and re.search(r"gpui_windows/src/(platform.rs:(480|494)|dispatcher.rs:129): .*0x80070578",
                                     line.replace(chr(92), "/")):
                known += 1
            else:
                unexpected += 1
    require(sessions == 2, f"expected both launches in {path}")
    return dict(known_handles=known, unexpected=unexpected)


def frame_metrics(data, hz):
    frames = data.pop("scroll_ms")
    draw = data.pop("draw_ms")
    require(len(frames) == len(draw) == 24 and min(frames + draw) > 0 and min(data.values()) > 0,
            "invalid UI sample")

    def periods(ms):
        return max(1, round(ms * hz / 1000))

    return dict(**data, frame_ms=statistics.median(frames), slowest_ms=max(frames),
                draw_ms=statistics.median(draw), scroll_frames=periods(statistics.median(frames)),
                slowest_frames=periods(max(frames)), preview_frames=periods(data["preview_ms"]))


def run(folder, source, logs, tag, hz):
    result = folder / "result.json"
    require(not result.exists(), "stale output")
    with (logs / f"{tag}.log").open("wb") as stream:
        subprocess.run([folder / ("oxyde" + SUFFIX)], cwd=folder, stdout=stream, stderr=stream,
                       env=dict(os.environ, OXYDE_PROBE_FOLDER=str(source)), timeout=45, check=True)
    data = json.loads(result.read_text(encoding="utf-8"))
    shutil.move(result, logs / f"{tag}.json")
    return frame_metrics(data, hz)


def capture(directories, scratch, out, machine, hz, *, direct=False):
    require(1 <= hz <= 1000, "invalid refresh rate")
    require(len(directories) in (2, 3), "supply two or three instrumented releases")
    require(not direct or len(directories) == 2, "--direct expects baseline and candidate")
    labels = "AC" if direct else "ABC"[:len(directories)]
    out.mkdir(parents=True)
    logs = out / "logs"
    logs.mkdir()
    report = dict(**context(), refresh_hz=hz, errors={}, machine=environment(machine),
                  os=platform.platform(), driver=digest(Path(__file__)),
                  versions={}, scratch=str(scratch), cache="new data, then reuse; OS cache not flushed")
    if direct:
        report["direct"] = True
    rows = {"first": [], "relaunch": []}
    with tempfile.TemporaryDirectory(dir=scratch) as tmp:
        base = Path(tmp)
        for label, directory in zip(labels, directories):
            info = json.loads((directory / "ui.json").read_text(encoding="utf-8"))
            require(info["probe"] == digest(PROBE) and info["driver"] == report["driver"], "different probe")
            report["versions"][label] = info
            (base / label).mkdir()
            for name, checksum in info["artifacts"].items():
                require(name == Path(name).name, "invalid artifact")
                copied = shutil.copy2(directory / name, base / label / name)
                require(digest(Path(copied)) == checksum, "changed artifact")
        validate_versions(report, "rustc", "probe", "driver", "command")
        source = corpus(base, ["copy-small"])["copy-small"]
        expected = manifest(source)
        report["manifest_sha256"] = hashlib.sha256(json.dumps(expected, sort_keys=True).encode()).hexdigest()
        for index in range(8):
            for label in order(labels, index):
                folder = base / label
                data = folder / "data"
                data.mkdir()
                try:
                    for scenario in rows:
                        tag = f"{index}-{label}-{scenario}"
                        metrics = run(folder, source, logs, tag, hz)
                        require((data / "config.json").is_file(), "portable profile missing")
                        rows[scenario].append(dict(round=index, label=label, metrics=metrics))
                        print(tag, metrics, flush=True)
                finally:
                    if (data / "oxyde.log").is_file():
                        shutil.copyfile(data / "oxyde.log", logs / f"{index}-{label}-application.log")
                report["errors"][f"{index}-{label}"] = errors(logs / f"{index}-{label}-application.log")
                data.rename(base / f"profile-{index}-{label}")
        require(manifest(source) == expected, "source changed")
    report["scenarios"] = {name: dict(samples=samples, summary=summarize(samples, labels))
                           for name, samples in rows.items()}
    (out / "perf.json").write_text(json.dumps(report, indent=2), encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--direct", action="store_true", help="compare baseline and candidate only")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--environment", type=Path)
    parser.add_argument("release", type=Path, nargs="*")
    parser.add_argument("--sha", action="append")
    parser.add_argument("--refresh-hz", type=float)
    args = parser.parse_args()
    scratch = args.scratch.resolve(strict=True)
    if args.direct and not args.release:
        parser.error("--direct requires two instrumented releases")
    if args.release:
        if not args.environment or not args.refresh_hz or args.sha:
            parser.error("captures require --environment and --refresh-hz, without --sha")
        capture(args.release, scratch, args.out.resolve(), args.environment.read_text(encoding="utf-8-sig"),
                args.refresh_hz, direct=args.direct)
    elif args.sha and len(args.sha) == 3:
        args.out.mkdir(parents=True)
        for label, version in revisions(args.sha).items():
            build(scratch, args.out.resolve() / label, version["sha"])
    elif not args.sha or len(args.sha) == 1:
        build(scratch, args.out.resolve(), args.sha[0] if args.sha else "HEAD")
    else:
        parser.error("use one or three --sha arguments")
