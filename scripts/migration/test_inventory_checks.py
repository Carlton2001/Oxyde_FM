"""Run with python scripts/migration/test_inventory_checks.py."""
import copy
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import test_inventory as inventory


def sample():
    return {
        "schema": 1, "sha": "a" * 40, "os": "windows", "host": "x86_64-pc-windows-msvc",
        "toolchain": "rustc 1.100", "profile": "test", "features": "default",
        "compiled_examples": ["oxyde/example/tool"],
        "targets": [
            {"target": "oxyde/bin/oxyde", "tests": [
                {"name": name, "ignored": False, "result": "ok", "isolated": False}
                for name in ("ui::a", "ui::b")
            ]},
            {"target": "oxyde/test/linux_archive_workers", "tests": []},
        ],
    }


class Comparison(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.baseline = self.root / "baseline.json"
        self.previous = self.root / "previous.json"
        self.data = sample()
        inventory.write_json(self.baseline, self.data)
        inventory.write_json(self.previous, self.data)
        self.data["sha"] = "b" * 40
        self.rows = self.data["targets"][0]["tests"]

    def check(self, message=None, move=None):
        candidate = self.root / "candidate.json"
        inventory.write_json(candidate, self.data)
        command = [sys.executable, inventory.__file__]
        if move:
            path = self.root / "policy.toml"
            text = inventory.POLICY.read_text(encoding="utf-8")
            path.write_text(text + f'\n[moves.{"a"*40}.windows]\n"oxyde/bin/oxyde/ui::a" = "{move}"\n',
                            encoding="utf-8")
            command += ["--policy", path]
        result = subprocess.run([*command, "compare", self.baseline, self.previous, candidate],
                                capture_output=True, text=True)
        self.assertEqual(result.returncode, int(message is not None), result.stderr)
        if message:
            self.assertIn(message, result.stderr)

    def test_identical(self):
        self.check()

    def test_removed(self):
        self.rows.pop()
        self.check("removed:")

    def test_substitution(self):
        self.rows[0]["name"] = "ui::c"
        self.check("added:")

    def test_ignore(self):
        self.rows[0].update(ignored=True, result="ignored")
        self.check("newly ignored:")

    def test_rename(self):
        row = self.rows.pop(0)
        row["name"] = "c"
        self.data["targets"].append({"target": "oxyde-ui/lib/oxyde_ui", "tests": [row]})
        self.check(move="oxyde-ui/lib/oxyde_ui/c")

    def test_collision_with_unchanged(self):
        self.check("collision", move="oxyde/bin/oxyde/ui::b")

    def test_duplicate(self):
        self.rows.append(copy.copy(self.rows[0]))
        self.check("duplicate test")

    def test_not_executed(self):
        self.rows[0]["result"] = None
        self.check("incorrect execution")

    def test_empty_owner(self):
        self.data["targets"][1]["target"] = "oxyde/test/archive_io_pipeline"
        self.check("unexpected empty")

    def test_missing_empty_target(self):
        self.data["targets"].pop()
        self.check("changed empty")

    def test_missing_reference(self):
        self.previous.unlink()
        self.check("previous.json")

    def test_previous_also_checked(self):
        previous = sample()
        previous["targets"][0]["tests"].pop()
        inventory.write_json(self.previous, previous)
        self.check("added:")

    def test_empty_filter(self):
        for path in (self.previous, self.baseline):
            self.data.update(os="linux", host="x86_64-unknown-linux-gnu")
            self.data["targets"] = self.data["targets"][:1]
            inventory.write_json(path, self.data)
        self.check("preview_jobs selected zero")


class Capture(unittest.TestCase):
    def test_all_members(self):
        metadata = {"workspace_members": ["a", "b"], "workspace_default_members": ["a"],
                    "packages": [{"id": name, "name": name, "targets": [
                        {"kind": ["lib"], "name": name, "test": True, "doctest": True},
                        {"kind": ["example"], "name": "tool", "test": False, "doctest": False},
                    ]} for name in ("a", "b")]}
        found = dict(inventory.targets(metadata))
        self.assertEqual(len(found), 6)
        self.assertEqual(found["b/lib/b"], ["-p", "b", "--lib"])
        self.assertEqual(found["b/doc/b"], ["-p", "b", "--doc"])
        self.assertIsNone(found["b/example/tool"])

    def test_isolated_execution(self):
        outputs = iter([
            "preview_jobs::a: test\nb: test\n", "b: test\n",
            "running 1 test\ntest b ... ignored, reason\ntest result: ok. 0 passed; 0 failed; "
            "1 ignored; 0 measured; 1 filtered out; finished in 0.01s",
            "running 1 test\ntest preview_jobs::a ... ok\ntest result: ok. 1 passed; 0 failed; "
            "0 ignored; 0 measured; 1 filtered out; finished in 0.01s",
        ])
        commands = []

        def run(*args):
            commands.append(args)
            return next(outputs)

        rows = inventory.run_harness(run, ["cargo", "test"], True)
        self.assertEqual(commands[-2][-2:], ("--skip", "preview_jobs"))
        self.assertEqual(commands[-1][-2:], ("--", "preview_jobs"))
        self.assertTrue(rows[0]["ignored"])
        self.assertTrue(rows[1]["isolated"])

    def test_child_repeats_same_test(self):
        output = ("running 2 tests\ntest a ... \nrunning 1 test\ntest a ... ok\n\n"
                  "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; "
                  "1 filtered out; finished in 0.01s\n\nok\ntest b ... ok\n"
                  "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; "
                  "0 filtered out; finished in 0.02s")
        self.assertEqual(inventory.results(output, {"a", "b"}, 0), {"a": "ok", "b": "ok"})
        for invalid in (output.replace("test a ... ok", "test b ... ok"),
                        output.replace("1 filtered", "0 filtered"), output.replace("\nok\n", "\n")):
            with self.assertRaises(ValueError):
                inventory.results(invalid, {"a", "b"}, 0)

    def test_unreadable_or_truncated(self):
        with self.assertRaises(ValueError):
            inventory.listing("a: test\na: test")
        with self.assertRaises(ValueError):
            inventory.listing("a: unknown")
        with self.assertRaises(ValueError):
            inventory.results("running 1 test\ntest a ... ok\n", {"a"}, 0)
        with self.assertRaises(ValueError):
            inventory.results("", set(), 0)


if __name__ == "__main__":
    unittest.main()
