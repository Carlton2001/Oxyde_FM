"""Synthetic comparisons and negative cases. No build, worker or graphical desktop."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import baseline_check
import build_perf
import perf_protocol as protocol
import release_check
import runtime_check
import runtime_perf
import ui_perf


MACHINE = "cpu=x\nram=x\nstorage=x\npower=x\ngpu=x\ndisplay=x\ndefender=x\nwslconfig=x"


def version(label):
    return dict(sha=label.lower() * 40, lock="a" * 64, dependencies="b" * 64)


def release(label):
    return dict(**version(label), **protocol.context(), driver="1" * 64, probe_source="2" * 64,
                probe_sha256="3" * 64, rustc="linux", build=["cargo", "build"],
                artifacts={name: dict(size=1_000_000, imports=["libc"], sha256="d" * 64)
                           for name in protocol.bins(False)})


def engine():
    rows = [dict(scenario="image", round=n, label=label,
                 metrics=dict(ms=100, child_peak_rss_bytes=1_000_000, parent_peak_rss_bytes=2_000_000))
            for n, label in protocol.schedule("ABC")]
    return dict(**protocol.context(), machine=MACHINE, os="Linux", scratch="/tmp", cache="test", driver_sha256="1" * 64,
                versions={label: release(label) for label in "ABC"},
                scenarios={"image": dict(samples=rows, manifest_sha256="1" * 64,
                                         summary=runtime_perf.summarize(rows, "ABC"))})


class Comparisons(unittest.TestCase):
    def setUp(self):
        self.data = engine()
        self.rows = self.data["scenarios"]["image"]["samples"]

    def audit(self, previous=None):
        self.data["scenarios"]["image"]["summary"] = runtime_perf.summarize(self.rows, "ABC")
        return runtime_check.audit(self.data, ["image"], previous)

    def test_both_references(self):
        for row in self.rows:
            if row["label"] == "B":
                row["metrics"]["ms"] = 80
        self.assertEqual(self.audit(), {"image/ms/C-vs-B": ["regression"]})
        for row in self.rows:
            if row["label"] == "C":
                row["metrics"]["ms"] = 60
        self.assertEqual(self.audit(), {})

    def test_direct_runtime(self):
        self.data["direct"] = True
        del self.data["versions"]["B"]
        self.rows[:] = [dict(scenario="image", round=n, label=label, metrics=dict(
            ms=100 if label == "A" else 115, child_peak_rss_bytes=1, parent_peak_rss_bytes=2))
                        for n, label in protocol.schedule("AC")]
        self.data["scenarios"]["image"]["summary"] = runtime_perf.summarize(self.rows, "AC")
        self.data["versions"]["C"]["artifacts"]["oxyde"]["imports"] = ["libextra"]
        self.assertEqual(runtime_check.audit(self.data, ["image"]), {
            "image/ms/C-vs-A": ["regression"], "release/oxyde/C-vs-A": ["imports"]})
        with self.assertRaisesRegex(ValueError, "incomplete"):
            release_check.compare(self.data["versions"])
        with self.assertRaisesRegex(ValueError, "incomplete"), patch.dict(self.data, direct=False):
            runtime_check.audit(self.data, ["image"])
        self.data["versions"]["C"]["sha"] = self.data["versions"]["A"]["sha"]
        with self.assertRaisesRegex(ValueError, "candidate must differ"):
            runtime_check.audit(self.data, ["image"])

    def test_paired_noise_and_floor(self):
        for row in self.rows:
            row["metrics"]["ms"] = 10 * (1 + row["round"])
            if row["label"] == "C":
                row["metrics"]["child_peak_rss_bytes"] *= 3
                row["metrics"]["parent_peak_rss_bytes"] += 200_000
        self.assertEqual(self.audit(), {})
        for row in self.rows:
            if row["label"] == "C":
                row["metrics"]["ms"] *= (1, 0.8, 1.2)[row["round"] % 3]
        self.assertIn("noise", self.audit()["image/ms/C-vs-A"])

    def test_repeat_and_warmup(self):
        for row in self.rows:
            if row["round"] == 0:
                row["metrics"]["ms"] = 1
            else:
                row["metrics"]["ms"] *= 2
        self.assertEqual(self.audit(), {})
        self.assertIn("image/ms/A-repeat", self.audit(engine()))

    def test_historical_manifest_cannot_replace_candidate(self):
        data = self.data["versions"]
        with self.assertRaises(ValueError):
            release_check.compare(data, historical=True)
        data["C"] = data["A"]
        with self.assertRaisesRegex(ValueError, "duplicate candidate"):
            release_check.compare(data)

    def test_missing_and_added_files(self):
        files = self.data["versions"]["C"]["artifacts"]
        files["extra"] = files.pop("oxyde")
        with self.assertRaisesRegex(ValueError, "wrong release files"):
            self.audit()

    def test_import_and_size(self):
        file = self.data["versions"]["C"]["artifacts"]["oxyde"]
        file.update(imports=["libextra"], size=1_150_000)
        result = release_check.compare(self.data["versions"])["release/oxyde/C-vs-B"]
        self.assertEqual(result["added"], ["libextra"])
        self.assertEqual(result["removed"], ["libc"])
        self.assertEqual(result["alerts"], ["imports", "growth"])
        self.assertIn("release/oxyde/C-vs-A", self.audit())

    def test_incompatible_inputs(self):
        for field in ("dependencies", "probe_source", "rustc", "settings"):
            with self.subTest(field=field), patch.dict(self.data["versions"]["C"], {field: "f" * 64}):
                with self.assertRaises(ValueError):
                    self.audit()

    def test_incomplete_environment(self):
        self.data["machine"] = MACHINE.replace("power=x", "power=")
        with self.assertRaisesRegex(ValueError, "power"):
            self.audit()

    def test_edit_parity(self):
        for parity in (0, 1):
            first = [protocol.order("AB", n)[0] for n in range(parity, 8, 2)]
            self.assertEqual(first.count("A"), 2)

    def test_fixed_order(self):
        self.rows.sort(key=lambda row: (row["round"], row["label"]))
        with self.assertRaisesRegex(ValueError, "order"):
            self.audit()

    def test_repeated_builds(self):
        data = self.data
        data["versions"] = {"A": release("A"), "B": release("A")}
        self.rows[:] = [dict(scenario="image", round=n, label=label, metrics=dict(
            ms=10 if label == "A" else 9, child_peak_rss_bytes=1, parent_peak_rss_bytes=2))
                        for n, label in protocol.schedule("AB")]
        data["scenarios"]["image"]["summary"] = runtime_perf.summarize(self.rows, "AB")
        self.assertEqual(runtime_check.audit(data, ["image"]), {"image/ms/B-vs-A": ["drift"]})


class Capture(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.out = self.root / "out"

    def test_build_driver(self):
        def fake_export(sha, folder):
            for source in build_perf.EDITS.values():
                path = folder / source
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(sha.encode())

        def fake_measure(folder, logs, label, scenario, index):
            metrics = {name + "_bytes": 1000 for name in build_perf.BINS}
            metrics.update(check_s=10, build_s=13 if label == "C" else 10, tests_s=1, oxyde_s=1, oxyde_lib_s=1)
            return dict(label=label, round=index, scenario=scenario, metrics=metrics,
                        passed=sorted(prefix + "test" for prefix in build_perf.FILTERS.values()))

        with patch.object(build_perf, "measure", fake_measure), patch.object(build_perf, "export", fake_export), \
                patch.object(build_perf, "version_info", version):
            build_perf.collect(self.out, self.root, MACHINE, "ABC")
            build_perf.collect(self.root / "partial", self.root, MACHINE, "ABC", "copy")
        partial = self.root / "partial/perf.json"
        with self.assertRaisesRegex(ValueError, "scope"):
            baseline_check.audit(partial)
        self.assertEqual(len(baseline_check.audit(partial, scenario="copy")), 2)
        result = baseline_check.audit(self.out / "perf.json")
        self.assertEqual(len(result), 10)
        self.assertIn("clean/build_s/C-vs-B", result)
        self.assertIn("native/build_s/C-vs-A", result)

    def test_ui_candidate(self):
        self.check_ui("ABC")

    def test_direct_ui(self):
        self.check_ui("AC")

    def check_ui(self, labels):
        logs = self.out / "logs"
        logs.mkdir(parents=True)
        data = dict(**protocol.context(), machine=MACHINE, os="Linux", scratch="/tmp", cache="test", driver="ui", manifest_sha256="hash",
                    versions={}, scenarios={}, errors={}, refresh_hz=60)
        if labels == "AC":
            data["direct"] = True
        for label in labels:
            data["versions"][label] = dict(**version(label), driver="ui", rustc="linux", command=["cargo"],
                                           probe="probe", artifacts=dict.fromkeys(protocol.bins(False), "hash"))
        for scenario in ("first", "relaunch"):
            rows = []
            for n, label in protocol.schedule(labels):
                raw = dict(draw_ms=[6 if label == "C" else 4] * 24, scroll_ms=[16.67] * 24,
                           ready_ms=10, preview_ms=33, width=800, height=600, peak_bytes=1000)
                tag = f"{n}-{label}"
                (logs / f"{tag}-{scenario}.json").write_text(json.dumps(raw))
                log = logs / f"{tag}-application.log"
                log.write_text(" INFO oxyde: session start;\n" * 2)
                data["errors"][tag] = ui_perf.errors(log)
                rows.append(dict(round=n, label=label, metrics=ui_perf.frame_metrics(raw, 60)))
            data["scenarios"][scenario] = dict(samples=rows, summary=runtime_perf.summarize(rows, labels))
        path = self.out / "perf.json"
        path.write_text(json.dumps(data))
        self.assertIn("first/draw_ms/C-vs-A", baseline_check.audit(path))
        log.write_text(log.read_text() + " ERROR new failure")
        with self.assertRaisesRegex(ValueError, "application errors"):
            baseline_check.audit(path)

    def test_handle_error_after_shutdown_only(self):
        log = self.root / "application.log"
        start = " INFO oxyde: session start;\n"
        close = " INFO oxyde: shutdown requested: migration probe\n"
        handle = " ERROR vendor\\gpui_windows\\src\\platform.rs:480: handle (0x80070578)\n"
        log.write_text(start + close + handle + start + handle + close + " ERROR unknown")
        self.assertEqual(ui_perf.errors(log), dict(known_handles=1, unexpected=2))


if __name__ == "__main__":
    unittest.main()
