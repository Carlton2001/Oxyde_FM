"""Negative checks for the native lot 0 measurements. No worker or large corpus required."""
import json
from pathlib import Path
import tempfile
import unittest

from runtime_check import audit
from runtime_perf import corpus, manifest, package, stage, stats, summarize, verify


def sample():
    artifact = {"sha256": "abc", "imports": ["libc.so.6"], "size": 20}
    build = {"rustc": "x86_64-unknown-linux-gnu", "sha": "1" * 40, "lock": "2" * 64,
             "artifacts": {name: artifact for name in (
                 "oxyde", "oxyde-archive-io-worker", "oxyde-archive-list-worker")}}
    rows = [{"scenario": "image", "round": n, "label": label,
             "metrics": {"ms": 10 if n else 1000, "parent_peak_rss_bytes": 60,
                         "child_peak_rss_bytes": 100}}
            for n in range(8) for label in ("A", "B")]
    record = {"manifest_sha256": "3" * 64, "samples": rows, "summary": summarize(rows, ["A", "B"])}
    return {"machine": "fixture", "os": "Linux", "driver_sha256": "a" * 64, "scratch": "/tmp",
            "cache": "fresh", "python": "3.13", "zlib": "1.3", "versions": {"A": build, "B": dict(build)},
            "scenarios": {"image": record}}


class Performance(unittest.TestCase):
    def setUp(self):
        self.data = sample()
        self.image = self.data["scenarios"]["image"]
        self.rows = self.image["samples"]

    def audit(self):
        return audit(self.data, ("image",))

    def test_warm_up_excluded(self):
        self.assertEqual(self.image["summary"]["ms"]["A"]["median"], 10)
        self.assertEqual(self.audit(), {})
        self.assertEqual(stats([10, 9, 10, 11, 12, 8, 10])["mad"], 1)

    def test_missing_pair_or_wrong_order(self):
        self.rows.reverse()
        with self.assertRaises(ValueError):
            self.audit()
        self.rows.reverse()
        self.rows.pop()
        with self.assertRaises(ValueError):
            self.audit()

    def test_wrong_version(self):
        self.data["versions"]["B"]["sha"] = "4" * 40
        with self.assertRaises(ValueError):
            self.audit()

    def test_missing_imports(self):
        self.data["versions"]["A"]["artifacts"]["oxyde"]["imports"] = []
        with self.assertRaises(ValueError):
            self.audit()

    def test_bad_counter_or_summary(self):
        self.rows[1]["metrics"]["ms"] = float("nan")
        with self.assertRaises(ValueError):
            self.audit()
        self.rows[1]["metrics"]["ms"] = 1000
        self.image["summary"]["ms"]["A"]["median"] = 11
        with self.assertRaises(ValueError):
            self.audit()

    def test_noise_requires_repeat(self):
        for row in self.rows:
            if row["label"] == "B":
                row["metrics"]["ms"] = 11
        self.image["summary"] = summarize(self.rows, ["A", "B"])
        self.assertEqual(self.audit(), {"image": ["ms"]})

    def test_change_between_two_internally_stable_runs(self):
        previous = sample()
        for row in self.rows:
            row["metrics"]["ms"] = 11
        self.image["summary"] = summarize(self.rows, ["A", "B"])
        self.assertEqual(self.audit(), {})
        self.assertEqual(audit(self.data, ("image",), previous), {"image": ["ms"]})

    def test_unrelated_runs(self):
        previous = sample()
        previous["scenarios"]["image"]["manifest_sha256"] = "b" * 64
        with self.assertRaisesRegex(ValueError, "corpus changed"):
            audit(self.data, ("image",), previous)
        with self.assertRaisesRegex(ValueError, "different driver"):
            audit(self.data, ("image",), dict(previous, driver_sha256="changed"))

    def test_substituted_binary(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "worker").write_bytes(b"changed")
            (root / "release.json").write_text(json.dumps({
                "artifacts": {"worker": {"sha256": "bad"}}, "probe_sha256": "xyz",
            }), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "changed artifact"):
                stage(root, root / "stage")

    def test_wrong_file_or_member(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            inputs = corpus(base, ["extract"])
            expected = manifest(inputs["compress"])
            verify("extract", inputs["compress"], expected)
            (inputs["compress"] / "000.txt").write_bytes(b"changed")
            with self.assertRaises(ValueError):
                verify("extract", inputs["compress"], expected)
            wrong = base / "wrong.zip"
            package(wrong, {"archive/000.txt": b"changed"})
            with self.assertRaises(ValueError):
                verify("compress", wrong, expected)


if __name__ == "__main__":
    unittest.main()
