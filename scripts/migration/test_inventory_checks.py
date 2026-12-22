"""Run with python scripts/migration/test_inventory_checks.py."""
import copy
import subprocess
import sys
import tempfile
import tomllib
import unittest
from unittest.mock import patch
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

    def test_integration_targets(self):
        old = sample()
        old["targets"][0]["target"] = "oxyde/test/preview_worker"
        new = copy.deepcopy(old)
        policy = tomllib.loads(inventory.POLICY.read_text(encoding="utf-8"))
        policy["integrations"]["windows"] = [old["sha"]]
        moves = policy["integrations"]["targets"]
        policy["integrations"]["targets"] = {t["target"]: moves[t["target"]] for t in old["targets"]}
        for target in new["targets"]:
            target["target"] = moves[target["target"]]
        inventory.compare(old, new, policy)
        # An addition declared under the historical target follows the move.
        row = new["targets"][0]["tests"][0]
        for target in old["targets"]:
            target["tests"] = [t for t in target["tests"] if t["name"] != row["name"]]
        with self.assertRaisesRegex(ValueError, "added: "):
            inventory.compare(old, new, policy)
        policy["added"] = {old["sha"]: {old["os"]: {f"oxyde/test/preview_worker/{row['name']}": "New scenario."}}}
        inventory.compare(old, new, policy)
        row.update(ignored=True, result="ignored")
        with self.assertRaisesRegex(ValueError, "new ignored test"):
            inventory.compare(old, new, policy)
        new["targets"].pop()
        with self.assertRaisesRegex(ValueError, "invalid integration target move"):
            inventory.compare(old, new, policy)

    def test_interface_namespace(self):
        old = sample()
        new = copy.deepcopy(old)
        policy = tomllib.loads(inventory.POLICY.read_text(encoding="utf-8"))
        moved = "oxyde-ui/lib/oxyde_ui"
        scenario = moved + "/new"
        policy["interface"].update(
            windows=[old["sha"]], prefixes={"oxyde/bin/oxyde/ui::": moved + "/"}, added={},
            examples={"oxyde/example/tool": "oxyde-fs/example/tool"})
        # Earlier rules keep the former names.
        policy["added"] = {old["sha"]: {"windows": {"oxyde/bin/oxyde/ui::late": "Earlier lot."}}}
        new["compiled_examples"] = ["oxyde-fs/example/tool"]
        harness = new["targets"][0]
        harness["target"] = moved
        for row in harness["tests"]:
            row["name"] = row["name"].removeprefix("ui::")
        harness["tests"].append(dict(harness["tests"][0], name="late"))
        with self.assertRaisesRegex(ValueError, "missing new empty"):
            inventory.compare(old, new, policy)
        new["targets"].append({"target": "oxyde-ui/doc/oxyde_ui", "tests": []})
        inventory.compare(old, new, policy)

        def refused(message, edit):
            changed = copy.deepcopy(new)
            edit(changed)
            with self.assertRaisesRegex(ValueError, message):
                inventory.compare(old, changed, policy)

        refused("removed: " + moved + "/a", lambda data: data["targets"][0]["tests"].pop(0))
        refused("newly ignored", lambda data: data["targets"][0]["tests"][0].update(
            ignored=True, result="ignored"))
        refused("left under a moved prefix", lambda data: data["targets"].append(
            {"target": "oxyde/bin/oxyde", "tests": [dict(harness["tests"][0], name="ui::a")]}))
        refused("invalid example move", lambda data: data["compiled_examples"].append("oxyde/example/tool"))
        refused("added: " + scenario, lambda data: data["targets"][0]["tests"].append(
            dict(harness["tests"][0], name="new")))
        policy["interface"]["added"] = {scenario: "New contract."}
        refused("stale test exception", lambda data: None)
        policy["interface"]["added"] = {}
        policy["interface"]["prefixes"]["oxyde/lib/oxyde_lib/x::"] = moved + "/x::"
        refused("unused prefix", lambda data: None)

    def test_helper_executables(self):
        old = sample()
        program, helper = "oxyde/bin/oxyde-archive-io-worker", "oxyde-archive-io-worker/bin/oxyde-archive-io-worker"
        silent, launcher = "oxyde/bin/oxyde-folder-launcher", "oxyde-folder-launcher/bin/oxyde-folder-launcher"
        entry = dict(old["targets"][0]["tests"][0], name="commands::entry::reply")
        old["targets"] += [{"target": "oxyde/lib/oxyde_lib", "tests": [dict(entry), dict(entry, name="kept")]},
                           {"target": program, "tests": []}, {"target": silent, "tests": []}]
        new = copy.deepcopy(old)
        policy = tomllib.loads(inventory.POLICY.read_text(encoding="utf-8"))
        policy["empty"]["windows"][launcher] = "Entry point only"
        policy["executables"] = {
            "windows": [old["sha"]], "targets": {program: helper, silent: launcher},
            "prefixes": {"oxyde/lib/oxyde_lib/commands::entry::": helper + "/entry::"}}
        library, worker, last = new["targets"][-3:]
        worker.update(target=helper, tests=[dict(library["tests"].pop(0), name="entry::reply")])
        last["target"] = launcher
        inventory.compare(old, new, policy)

        def refused(message, edit):
            changed = copy.deepcopy(new)
            edit(changed["targets"])
            with self.assertRaisesRegex(ValueError, message):
                inventory.compare(old, changed, policy)

        refused("unexpected empty target", lambda targets: targets[-2]["tests"].clear())
        refused("removed: " + helper, lambda targets: targets[-2]["tests"][0].update(name="entry::other"))
        refused("newly ignored", lambda targets: targets[-2]["tests"][0].update(ignored=True, result="ignored"))
        refused("left under a moved prefix", lambda targets: targets[-3]["tests"].append(dict(entry)))
        refused("invalid executable move", lambda targets: targets.append({"target": program, "tests": []}))
        refused("invalid executable move", lambda targets: targets.pop())
        refused("added: " + launcher, lambda targets: targets[-1]["tests"].append(dict(entry, name="new")))

    def test_facade_removal(self):
        old = sample()
        library, owner = "oxyde/lib/oxyde_lib", "oxyde-platform-windows/lib/oxyde_platform_windows"
        row = dict(old["targets"][0]["tests"][0], name="models::contract::a")
        old["targets"] += [{"target": library, "tests": [row]}, {"target": owner, "tests": [dict(row, name="kept")]}]
        new = copy.deepcopy(old)
        policy = tomllib.loads(inventory.POLICY.read_text(encoding="utf-8"))
        policy["facade"] = {"windows": [old["sha"]], "gone": [library], "prefixes": {},
                            "windows_prefixes": {library + "/models::contract::": owner + "/contract_tests::"}}
        new["targets"][-1]["tests"].append(dict(row, name="contract_tests::a"))
        with self.assertRaisesRegex(ValueError, "invalid facade removal"):
            inventory.compare(old, new, policy)
        del new["targets"][-2]
        inventory.compare(old, new, policy)

        def refused(message, edit):
            changed = copy.deepcopy(new)
            edit(changed["targets"])
            with self.assertRaisesRegex(ValueError, message):
                inventory.compare(old, changed, policy)

        refused("removed: " + owner, lambda targets: targets[-1]["tests"].pop())
        refused("newly ignored", lambda targets: targets[-1]["tests"][1].update(ignored=True, result="ignored"))
        refused("added: " + owner, lambda targets: targets[-1]["tests"].append(dict(row, name="new")))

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

    def test_native_move_requires_the_inactive_harness(self):
        old = copy.deepcopy(self.data)
        old["sha"] = "a" * 40
        policy = tomllib.loads(inventory.POLICY.read_text(encoding="utf-8"))
        name = "oxyde-platform-linux/lib/oxyde_platform_linux"
        doc = name.replace("/lib/", "/doc/")
        policy["native"] = {"linux": {"target": name, "windows": [old["sha"]]}}
        policy["empty"]["windows"].update({name: "inactive", doc: "no examples"})
        self.data["targets"].append({"target": doc, "tests": []})
        with self.assertRaisesRegex(ValueError, "missing new empty"):
            inventory.compare(old, self.data, policy)
        self.data["targets"].append({"target": name, "tests": []})
        inventory.compare(old, self.data, policy)
        self.data["targets"][-1]["tests"] = self.rows[:1]
        with self.assertRaisesRegex(ValueError, "missing new empty"):
            inventory.compare(old, self.data, policy)

    def test_portable_package_moves_on_each_system(self):
        policy = tomllib.loads(inventory.POLICY.read_text(encoding="utf-8"))
        old = copy.deepcopy(self.data)
        old["sha"] = "a" * 40
        target = "oxyde-rename/lib/oxyde_rename"
        old["targets"][0]["target"] = "oxyde/lib/oxyde_lib"
        self.data["targets"][0]["target"] = target
        policy["packages"] = {"rename": {"target": target, "windows": [], "linux": [],
                                         "names": ["ui::a", "ui::b"]}}
        with self.assertRaisesRegex(ValueError, "removed:"):
            inventory.compare(old, self.data, policy)
        policy["packages"]["rename"]["windows"] = [old["sha"]]
        inventory.compare(old, self.data, policy)
        policy["packages"]["rename"]["linux_names"] = ["ui::c"]
        inventory.compare(old, self.data, policy)
        policy["packages"]["rename"]["windows_names"] = ["ui::c"]
        with self.assertRaisesRegex(ValueError, "unknown move sources"):
            inventory.compare(old, self.data, policy)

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

        self.assertEqual(dict(inventory.targets(metadata, True))["a/example/tool"],
                         ["-p", "a", "--example", "tool"])

    def test_script_change(self):
        data = sample()
        data.update(schema=2, scripts=inventory.scripts("windows"), compiled_examples=[])
        for row in data["targets"][0]["tests"]:
            row["nocapture"] = False
        candidate = copy.deepcopy(data)
        candidate["scripts"].pop(next(iter(candidate["scripts"])))
        with self.assertRaisesRegex(ValueError, "script scenarios"):
            inventory.compare(data, candidate, tomllib.loads(inventory.POLICY.read_text()))

    def test_justified_changes(self):
        data = sample()
        candidate = copy.deepcopy(data)
        candidate["targets"][0]["tests"][0]["name"] = "ui::c"
        policy = tomllib.loads(inventory.POLICY.read_text())
        policy["removed"][data["sha"]] = {"windows": {"oxyde/bin/oxyde/ui::a": "obsolete"}}
        policy["added"][data["sha"]] = {"windows": {"oxyde/bin/oxyde/ui::c": "new contract"}}
        inventory.compare(data, candidate, policy)
        with self.assertRaisesRegex(ValueError, "stale"):
            inventory.compare(data, data, policy)
        policy["added"][data["sha"]]["windows"]["oxyde/bin/oxyde/ui::c"] = " "
        with self.assertRaisesRegex(ValueError, "justification"):
            inventory.compare(data, candidate, policy)

    def test_ignored_fixtures(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "fixtures"
            policy = {"fixtures": {"linux": ["pkg/lib/pkg/fixture"]}}
            streams = ["a" * 40, "fixture: test\nother: test", "fixture: test",
                       "running 1 test\ntest fixture ... ok\ntest result: ok. 1 passed; 0 failed; "
                       "0 ignored; 0 measured; 1 filtered out; finished in 0.01s", "a" * 40]
            with patch.object(inventory.platform, "system", return_value="Linux"), \
                    patch.dict(inventory.os.environ, OXYDE_TEST_SECOND_VOLUME=tmp), \
                    patch.object(inventory, "check_volumes"), \
                    patch.object(inventory.Recorder, "run", side_effect=streams) as run:
                inventory.fixtures(path, policy)
            self.assertIn("--exact", run.call_args_list[-2].args)
            self.assertIn("--ignored", run.call_args_list[-2].args)
            self.assertTrue((path / "fixtures.json").is_file())

    def test_strict_pass(self):
        outputs = iter([
            "linux_sandbox::a: test\nb: test\n", "",
            "running 1 test\ntest b ... ok\ntest result: ok. 1 passed; 0 failed; "
            "0 ignored; 0 measured; 1 filtered out; finished in 0.01s",
            "running 1 test\ntest linux_sandbox::a ... ok\ntest result: ok. 1 passed; 0 failed; "
            "0 ignored; 0 measured; 1 filtered out; finished in 0.01s",
        ])
        commands = []

        def run(*args):
            commands.append(args)
            return next(outputs)

        self.assertEqual(len(inventory.run_harness(run, ["cargo", "test"], True)), 2)
        self.assertIn("--nocapture", commands[-1])
        with tempfile.TemporaryDirectory() as tmp:
            recorder = inventory.Recorder(Path(tmp) / "run")
            with self.assertRaisesRegex(ValueError, "skipped prerequisite"):
                recorder.run(sys.executable, "-c", "import sys; print('skipped: codec', file=sys.stderr)",
                             "--nocapture")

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
