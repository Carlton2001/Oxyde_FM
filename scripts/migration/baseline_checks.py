"""Negative cases for build and GPUI evidence, without starting either benchmark."""
import copy
import json
from pathlib import Path
import tempfile
import unittest

import baseline_check
import build_perf
import runtime_perf


class Baseline(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.path = Path(temp.name) / "perf.json"
        self.logs = self.path.parent / "logs"
        self.logs.mkdir()

    def check(self, data):
        self.path.write_text(json.dumps(data), encoding="utf-8")
        return baseline_check.audit(self.path)

    def builds(self):
        metrics = dict(check_s=10, build_s=11, tests_s=1, oxyde_s=1, oxyde_lib_s=1,
                       oxyde_bytes=1000)
        metrics.update({"oxyde-archive-io-worker_bytes": 100, "oxyde-archive-list-worker_bytes": 90})
        tests = sorted(prefix + "example" for prefix in build_perf.FILTERS.values())
        rows = [dict(scenario="clean", round=n, label=label, metrics=metrics.copy(), passed=tests)
                for n, label in enumerate("ABC")]
        rows.extend(dict(scenario=key, round=n, label=label, metrics=metrics.copy(), passed=tests)
                    for key in build_perf.EDITS for n in range(8) for label in "AB")
        return dict(samples=rows, summary=build_perf.summarize(rows), filters=build_perf.FILTERS,
                    edits=build_perf.EDITS, rustc="linux", machine="fixture", driver="fixture", sha="sha")

    def ui(self):
        raw = dict(scroll_ms=[10] * 24, ready_ms=10, preview_ms=10, peak_bytes=20, width=800, height=600)
        metrics = dict(raw, frame_ms=10, slowest_ms=10)
        del metrics["scroll_ms"]
        rows = [dict(round=n, label=label, metrics=metrics.copy())
                for n in range(8) for label in "AB"]
        scenarios = {}
        for scenario in ("first", "relaunch"):
            for row in rows:
                path = self.logs / f"{row['round']}-{row['label']}-{scenario}.json"
                path.write_text(json.dumps(raw), encoding="utf-8")
            scenarios[scenario] = dict(samples=copy.deepcopy(rows), summary=runtime_perf.summarize(rows, "AB"))
        build = dict(artifacts={"oxyde": "binary"})
        return dict(scenarios=scenarios, versions=dict(A=build, B=build),
                    machine="fixture", driver="fixture", manifest_sha256="fixture")

    def test_partial_build(self):
        data = self.builds()
        self.assertEqual(self.check(data), {})
        data["samples"].pop()
        with self.assertRaises(ValueError):
            self.check(data)

    def test_changed_tests(self):
        data = self.builds()
        data["samples"][2]["passed"] = ["substitution"]
        with self.assertRaises(ValueError):
            self.check(data)

    def test_build_drift(self):
        data = self.builds()
        for row in data["samples"]:
            if row["label"] == "B" and row["scenario"] == "native":
                row["metrics"]["build_s"] *= 1.2
        data["summary"] = build_perf.summarize(data["samples"])
        self.assertEqual(self.check(data), {"native/build_s": 20})

    def test_missing_frame(self):
        data = self.ui()
        self.assertEqual(self.check(data), {})
        path = self.logs / "6-B-relaunch.json"
        raw = json.loads(path.read_text())
        raw["scroll_ms"].pop()
        path.write_text(json.dumps(raw))
        with self.assertRaises(ValueError):
            self.check(data)

    def test_different_runs(self):
        data = self.builds()
        self.check(data)
        previous = self.path.with_name("previous.json")
        self.path.rename(previous)
        for row in data["samples"]:
            if row["scenario"] == "ui":
                row["metrics"]["build_s"] *= 1.15
        data["summary"] = build_perf.summarize(data["samples"])
        self.assertEqual(self.check(data), {})
        self.assertEqual(baseline_check.audit(self.path, previous), {"ui/build_s": 15})
        data["machine"] = "elsewhere"
        self.check(data)
        with self.assertRaises(ValueError):
            baseline_check.audit(self.path, previous)

    def test_inventory(self):
        data = self.builds()
        self.check(data)
        inventory = self.path.with_name("tests.json")
        rows = [dict(name=name, result="ok") for name in data["samples"][0]["passed"]]
        native = dict(targets=[dict(tests=rows)], sha=data["sha"], toolchain=data["rustc"])
        inventory.write_text(json.dumps(native))
        self.assertEqual(baseline_check.audit(self.path, inventory=inventory), {})
        rows.pop()
        inventory.write_text(json.dumps(native))
        with self.assertRaises(ValueError):
            baseline_check.audit(self.path, inventory=inventory)

    def test_wrong_ui_summary(self):
        data = self.ui()
        data["scenarios"]["first"]["summary"]["frame_ms"]["B"]["median"] = 20
        with self.assertRaises(ValueError):
            self.check(data)

    def test_ui_relaunch_required(self):
        data = self.ui()
        del data["scenarios"]["relaunch"]
        with self.assertRaises(ValueError):
            self.check(data)


if __name__ == "__main__":
    unittest.main()
