"""Time a real GPUI window in a private, instrumented export of HEAD."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import tempfile

from build_perf import SUFFIX, export
from release_probe import BINS, TARGET, TRIPLE, WINDOWS, digest, output
from runtime_perf import corpus, manifest, require, summarize

PROBE = Path(__file__).with_name("ui_probe.rs")


def patch(path, before, after):
    source = path.read_text(encoding="utf-8")
    require(source.count(before) == 1, f"ambiguous probe location: {path} {before}")
    path.write_text(source.replace(before, after), encoding="utf-8")


def instrument(root):
    main = root / "src/main.rs"
    app = root / "src/ui/app"
    life = app / "main_windows/lifecycle.rs"
    shutil.copyfile(PROBE, app / "probe.rs")
    patch(app / "mod.rs", "pub(crate) mod viewer;", "pub(crate) mod probe;\npub(crate) mod viewer;")
    patch(main, "fn main() {", "fn main() {\n    ui::app::probe::START.set(std::time::Instant::now()).unwrap();")
    patch(main, "    initialize_logging();", """    assert!(oxyde_lib::app_paths::is_portable());
    initialize_logging();""")
    patch(main, "oxyde_lib::platform::platform().startup_locations();",
          'vec![std::env::var("OXYDE_PROBE_FOLDER").unwrap()];')
    patch(main, "oxyde_lib::platform::platform().claim_instance(&startup_locations)",
          "oxyde_lib::platform::InstanceClaim::Alone")
    for action in ("refresh_system_menus", "refresh_file_chooser_setting", "refresh_folder_handler"):
        patch(main, f"this.{action}(cx);", "")
    patch(main, 'trace_shutdown_stage("GPUI event loop returned");', 'ui::app::probe::finish();')
    patch(app / "updates.rs", "if !receives_updates() {",
          "if oxyde_lib::app_paths::is_portable() || !receives_updates() {")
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


def build(scratch, out):
    sha = output("git", "rev-parse", "HEAD")
    out.mkdir(parents=True)
    with tempfile.TemporaryDirectory(dir=scratch) as tmp:
        root = Path(tmp) / "src"
        export(sha, root)
        instrument(root)
        target = scratch / "ui-target"
        cmd = ["cargo", "build", "--release", "--offline", "--locked", *TARGET, "--target-dir", str(target)]
        for name in BINS:
            cmd.extend(["--bin", name])
        subprocess.run(cmd, check=True, cwd=root)
        release = (target / TRIPLE if WINDOWS else target) / "release"
        names = [name + SUFFIX for name in BINS] + (["pdfium.dll"] if WINDOWS else [])
        for name in names:
            shutil.copy2(release / name, out / name)
        info = dict(sha=sha, command=cmd, rustc=output("rustc", "-vV"), lock=digest(root / "Cargo.lock"),
                    probe=digest(PROBE), driver=digest(Path(__file__)),
                    artifacts={name: digest(out / name) for name in names})
        (out / "ui.json").write_text(json.dumps(info, indent=2), encoding="utf-8")


def run(folder, source, logs, tag):
    result = folder / "result.json"
    require(not result.exists(), "stale output")
    with (logs / f"{tag}.log").open("wb") as stream:
        subprocess.run([folder / ("oxyde" + SUFFIX)], cwd=folder, stdout=stream, stderr=stream,
                       env=dict(os.environ, OXYDE_PROBE_FOLDER=str(source)), timeout=45, check=True)
    data = json.loads(result.read_text(encoding="utf-8"))
    shutil.move(result, logs / f"{tag}.json")
    frames = data.pop("scroll_ms")
    require(len(frames) == 24 and min(frames) > 0 and min(data.values()) > 0, "invalid UI sample")
    return dict(**data, frame_ms=statistics.median(frames), slowest_ms=max(frames))


def capture(directories, scratch, out, machine):
    require(len(directories) in (2, 3), "supply two or three instrumented releases")
    labels = "ABC"[:len(directories)]
    out.mkdir(parents=True)
    logs = out / "logs"
    logs.mkdir()
    report = dict(machine=machine, os=platform.platform(), driver=digest(Path(__file__)),
                  versions={}, scratch=str(scratch), cache="new data, then reuse; OS cache not flushed")
    rows = {"first": [], "relaunch": []}
    with tempfile.TemporaryDirectory(dir=scratch) as tmp:
        base = Path(tmp)
        for label, directory in zip(labels, directories):
            info = json.loads((directory / "ui.json").read_text(encoding="utf-8"))
            require(info["probe"] == digest(PROBE), "different probe")
            report["versions"][label] = info
            (base / label).mkdir()
            for name, checksum in info["artifacts"].items():
                require(name == Path(name).name, "invalid artifact")
                copied = shutil.copy2(directory / name, base / label / name)
                require(digest(Path(copied)) == checksum, "changed artifact")
        source = corpus(base, ["copy-small"])["copy-small"]
        expected = manifest(source)
        report["manifest_sha256"] = hashlib.sha256(json.dumps(expected, sort_keys=True).encode()).hexdigest()
        for index in range(8):
            for label in labels:
                folder = base / label
                data = folder / "data"
                data.mkdir()
                try:
                    for scenario in rows:
                        tag = f"{index}-{label}-{scenario}"
                        metrics = run(folder, source, logs, tag)
                        require((data / "config.json").is_file(), "portable profile missing")
                        rows[scenario].append(dict(round=index, label=label, metrics=metrics))
                        print(tag, metrics, flush=True)
                finally:
                    if (data / "oxyde.log").is_file():
                        shutil.copyfile(data / "oxyde.log", logs / f"{index}-{label}-application.log")
                data.rename(base / f"profile-{index}-{label}")
        require(manifest(source) == expected, "source changed")
    report["scenarios"] = {name: dict(samples=samples, summary=summarize(samples, labels))
                           for name, samples in rows.items()}
    (out / "perf.json").write_text(json.dumps(report, indent=2), encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--environment", type=Path)
    parser.add_argument("release", type=Path, nargs="*")
    args = parser.parse_args()
    scratch = args.scratch.resolve(strict=True)
    if args.release:
        if not args.environment:
            parser.error("--environment required for captures")
        capture(args.release, scratch, args.out.resolve(), args.environment.read_text(encoding="utf-8"))
    else:
        build(scratch, args.out.resolve())
