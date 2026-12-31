"""Tests for code/scripts/portfolio_checks.py (the portfolio check runner)."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from test_ci_metadata_consumer_split import step as workflow_step

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import portfolio_checks as pc

UNITTEST = ["-m", "unittest", "discover", "-s", "code/scripts/tests", "-p"]
NN58_CHECK = "nn58-warrant-ci-guard"
NN58_COMMAND = (*UNITTEST, "test_nn58_warrant_ci_gate.py")


def assert_nn58_registration(case: unittest.TestCase, root: Path) -> None:
    """Pin the exact guard through the production catalogue loader."""
    checks = {check.name: check for check in pc.load_registry(root)}
    case.assertIn(NN58_CHECK, checks, "required NN58 wiring guard is unregistered")
    case.assertEqual(checks[NN58_CHECK].commands, (NN58_COMMAND,))


class RegistryTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        (self.root / "code/scripts/tests").mkdir(parents=True)
        (self.root / pc.REGISTRY_DIR).mkdir(parents=True)
        (self.root / "code/scripts/ok.py").write_text("print('ok')\n")
        (self.root / "code/scripts/bad.py").write_text("raise SystemExit(3)\n")
        (self.root / "code/scripts/tests/test_ok.py").write_text(
            "import unittest\nclass T(unittest.TestCase):\n    def test_x(self): pass\n"
        )

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def write(self, name: str, data: object) -> None:
        (self.root / pc.REGISTRY_DIR / name).write_text(json.dumps(data))

    def entry(self, *commands: list[str]) -> dict:
        return {"description": "a check", "commands": list(commands)}

    def test_loads_script_and_unittest_commands_in_name_order(self) -> None:
        self.write("b-check.json", self.entry(["code/scripts/ok.py"]))
        self.write("a-check.json", self.entry([*UNITTEST, "test_ok.py"]))
        checks = pc.load_registry(self.root)
        self.assertEqual([c.name for c in checks], ["a-check", "b-check"])
        self.assertEqual(checks[1].commands, (("code/scripts/ok.py",),))

    def test_empty_registry_fails_closed(self) -> None:
        with self.assertRaisesRegex(pc.RegistryError, "no checks"):
            pc.load_registry(self.root)

    def test_missing_registry_dir_fails(self) -> None:
        (self.root / pc.REGISTRY_DIR).rmdir()
        with self.assertRaisesRegex(pc.RegistryError, "missing"):
            pc.load_registry(self.root)

    def test_rejects_bad_shapes(self) -> None:
        bad = {
            "Bad_Name.json": self.entry(["code/scripts/ok.py"]),
            "extra-key.json": {
                "description": "x",
                "commands": [["code/scripts/ok.py"]],
                "shell": True,
            },
            "no-description.json": {
                "description": " ",
                "commands": [["code/scripts/ok.py"]],
            },
            "no-commands.json": {"description": "x", "commands": []},
            "not-list.json": {"description": "x", "commands": ["code/scripts/ok.py"]},
            "empty-arg.json": self.entry(["code/scripts/ok.py", ""]),
            "other-program.json": self.entry(["/bin/sh", "-c", "true"]),
            "inline-code.json": self.entry(["-c", "print(1)"]),
            "module.json": self.entry(["-m", "http.server"]),
            "outside-scripts.json": self.entry(["code/other/ok.py"]),
            "traversal.json": self.entry(["code/scripts/../x.py"]),
            "missing-script.json": self.entry(["code/scripts/nope.py"]),
            "bad-unittest.json": self.entry([*UNITTEST, "test_ok.py", "-v"]),
            "unittest-name.json": self.entry([*UNITTEST, "../x.py"]),
            "missing-test.json": self.entry([*UNITTEST, "test_nope.py"]),
        }
        for name, data in bad.items():
            with self.subTest(name):
                for old in (self.root / pc.REGISTRY_DIR).iterdir():
                    old.unlink()
                self.write(name, data)
                with self.assertRaises(pc.RegistryError):
                    pc.load_registry(self.root)

    def test_rejects_invalid_json(self) -> None:
        (self.root / pc.REGISTRY_DIR / "broken.json").write_text("{")
        with self.assertRaisesRegex(pc.RegistryError, "unreadable"):
            pc.load_registry(self.root)

    def test_readme_is_ignored(self) -> None:
        (self.root / pc.REGISTRY_DIR / "README.md").write_text("# notes\n")
        self.write("one.json", self.entry(["code/scripts/ok.py"]))
        self.assertEqual(len(pc.load_registry(self.root)), 1)

    def test_run_reports_every_failure_and_keeps_going(self) -> None:
        self.write("a-bad.json", self.entry(["code/scripts/bad.py"]))
        self.write(
            "b-ok.json", self.entry(["code/scripts/ok.py"], [*UNITTEST, "test_ok.py"])
        )
        failures = pc.run(pc.load_registry(self.root), self.root)
        self.assertEqual(len(failures), 1)
        self.assertIn("a-bad", failures[0])
        self.assertIn("exit 3", failures[0])


class ChildBytecodeTests(unittest.TestCase):
    """The real dispatcher owns each direct child's interpreter flags.

    The outer driver is itself isolated and no-bytecode. Its explicit child
    environment omits the bytecode variable, so neither a caller's -B nor a
    helpful environment can accidentally satisfy the regression. Only fixed
    harmless files under this owned fixture are imported by check children.
    """

    def _check_mode(self, mode: str) -> None:
        with tempfile.TemporaryDirectory(
            prefix=".portfolio-child-bytecode-", dir=pc.REPO_ROOT
        ) as temporary:
            root = Path(temporary)
            scripts = root / "code/scripts"
            tests = scripts / "tests"
            tests.mkdir(parents=True)
            registry = root / pc.REGISTRY_DIR
            registry.mkdir()
            peer_directory = scripts if mode == "script" else tests
            (peer_directory / "owned_peer.py").write_text(
                "VALUE = 7\n", encoding="utf-8"
            )
            if mode == "script":
                (scripts / "owned_check.py").write_text(
                    "import sys\nfrom pathlib import Path\n"
                    "sys.path.insert(0, str(Path(__file__).resolve().parent))\n"
                    "import owned_peer\n"
                    "assert owned_peer.VALUE == 7\n"
                    "assert sys.flags.isolated == 1\n"
                    "assert sys.dont_write_bytecode, 'child bytecode must be disabled'\n"
                    "assert not Path(__file__).with_name('__pycache__').exists()\n",
                    encoding="utf-8",
                )
                command = ["code/scripts/owned_check.py"]
            else:
                (tests / "test_owned_check.py").write_text(
                    "import sys\nimport unittest\nfrom pathlib import Path\n"
                    "import owned_peer\n"
                    "class OwnedCheck(unittest.TestCase):\n"
                    "    def test_child_flags_and_owned_import(self):\n"
                    "        self.assertEqual(owned_peer.VALUE, 7)\n"
                    "        self.assertEqual(sys.flags.isolated, 0)\n"
                    "        self.assertTrue(sys.dont_write_bytecode, "
                    "'child bytecode must be disabled')\n"
                    "        self.assertFalse("
                    "Path(__file__).with_name('__pycache__').exists())\n",
                    encoding="utf-8",
                )
                command = [*UNITTEST, "test_owned_check.py"]
            (registry / "owned-check.json").write_text(
                json.dumps({"description": "Owned bytecode control", "commands": [command]}),
                encoding="utf-8",
            )
            driver = root / "driver.py"
            driver.write_text(
                "import sys\nfrom pathlib import Path\n"
                f"sys.path.insert(0, {str(Path(pc.__file__).resolve().parent)!r})\n"
                "import portfolio_checks as pc\n"
                "root = Path(sys.argv[1])\n"
                "raise SystemExit(bool(pc.run(pc.load_registry(root), root)))\n",
                encoding="utf-8",
            )
            environment = {
                key: value
                for key, value in os.environ.items()
                if key != "PYTHONDONTWRITEBYTECODE"
            }
            result = subprocess.run(
                [sys.executable, "-I", "-B", str(driver), str(root)],
                cwd=root,
                env=environment,
                capture_output=True,
                text=True,
                timeout=10,
                check=False,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertFalse((peer_directory / "__pycache__").exists())

    def test_isolated_script_child_disables_automatic_bytecode(self) -> None:
        self._check_mode("script")

    def test_unittest_child_disables_automatic_bytecode(self) -> None:
        self._check_mode("unittest")


class RealRegistryTests(unittest.TestCase):
    def test_new_required_guards_import_without_undeclared_yaml(self) -> None:
        code = """import sys, runpy
from pathlib import Path
root = Path.cwd()
class DenyYaml:
    def find_spec(self, fullname, path=None, target=None):
        if fullname == 'yaml' or fullname.startswith('yaml.'):
            raise ImportError('undeclared yaml dependency denied')
sys.meta_path.insert(0, DenyYaml())
sys.path[:0] = [str(root / 'code/scripts'), str(root / 'code/scripts/tests')]
for name in ['test_nn58_warrant_ci_gate.py', 'test_nn59_warrant_ci_gate.py', 'test_portfolio_checks.py']:
    runpy.run_path(str(root / 'code/scripts/tests' / name), run_name='registration_probe')
print('required guard imports use declared stdlib/repository closure')
"""
        result = subprocess.run([sys.executable, "-I", "-c", code], cwd=pc.REPO_ROOT,
                                capture_output=True, text=True, check=False, timeout=10)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_metadata_failure_suppression_is_rejected_by_actual_oracle(self) -> None:
        baseline = (pc.REPO_ROOT / ".github/workflows/ci.yml").read_text()
        anchor = "      - name: Verify repo-wide metadata contracts\n"
        self.assertEqual(baseline.count(anchor), 1)
        controls = {
            "continue-on-error": baseline.replace(anchor, anchor + "        continue-on-error: true\n"),
            "conditional": baseline.replace(anchor, anchor + "        if: false\n"),
            "catalogue-or-true": baseline.replace(
                "          python3 code/scripts/portfolio_checks.py\n",
                "          python3 code/scripts/portfolio_checks.py || true\n",
            ),
        }
        for name, source in controls.items():
            with self.subTest(control=name), tempfile.TemporaryDirectory(prefix="nn58-metadata-") as temporary:
                root = Path(temporary)
                (root / ".github/workflows").mkdir(parents=True)
                (root / ".github/workflows/ci.yml").write_text(source)
                with patch.object(pc, "REPO_ROOT", root), self.assertRaises(AssertionError):
                    self.test_required_metadata_invokes_the_catalogue_and_independent_guard()

    def test_reciprocal_metadata_activation_rejects_altered_invocations(self) -> None:
        baseline = (pc.REPO_ROOT / ".github/workflows/ci.yml").read_text()
        invocation = "          python3 -m unittest discover -s code/scripts/tests -p 'test_ci_metadata_consumer_split.py'\n"
        self.assertEqual(baseline.count(invocation), 1)
        controls = {
            "missing": baseline.replace(invocation, ""),
            "masked": baseline.replace(invocation, invocation.rstrip() + " || true\n"),
            "valid redirect": baseline.replace(invocation,
                invocation.replace("test_ci_metadata_consumer_split.py", "test_nn58_warrant_ci_gate.py")),
        }
        for label, source in controls.items():
            with self.subTest(control=label), tempfile.TemporaryDirectory(prefix="nn58-reciprocal-") as temporary:
                root = Path(temporary)
                (root / ".github/workflows").mkdir(parents=True)
                (root / ".github/workflows/ci.yml").write_text(source)
                with patch.object(pc, "REPO_ROOT", root), self.assertRaises(AssertionError):
                    self.test_required_metadata_invokes_the_catalogue_and_independent_guard()

    def test_nn59_guard_has_exact_canonical_registration(self) -> None:
        # This already-required suite is independent of NN59's own dispatch.
        checks = {check.name: check for check in pc.load_registry(pc.REPO_ROOT)}
        self.assertIn("nn59-warrant-ci-guard", checks, "required NN59 guard is unregistered")
        self.assertEqual(checks["nn59-warrant-ci-guard"].commands,
                         ((*UNITTEST, "test_nn59_warrant_ci_gate.py"),))

    def test_nn59_omission_and_valid_redirect_fail_independent_registration(self) -> None:
        # Do not restore/invoke a removed guard: the separately-required test
        # observes the real catalogue loader even when NN59 cannot dispatch.
        with tempfile.TemporaryDirectory(prefix="nn59-registration-") as temporary:
            root = Path(temporary)
            registry = root / pc.REGISTRY_DIR
            registry.mkdir(parents=True)
            tests = root / "code/scripts/tests"
            tests.mkdir()
            for name in ("test_nn59_warrant_ci_gate.py", "test_other.py"):
                (tests / name).write_text("# existing target for catalogue admission\n")
            entry = registry / "nn59-warrant-ci-guard.json"
            other = {"description": "unrelated valid check", "commands": [[*UNITTEST, "test_other.py"]]}
            (registry / "other.json").write_text(json.dumps(other))
            entry.write_text(json.dumps({"description": "NN59", "commands": [[*UNITTEST, "test_nn59_warrant_ci_gate.py"]]}))
            with patch.object(pc, "REPO_ROOT", root):
                self.test_nn59_guard_has_exact_canonical_registration()
                entry.unlink()
                self.assertEqual(len(pc.load_registry(root)), 1)
                with self.assertRaisesRegex(AssertionError, "NN59 guard is unregistered"):
                    self.test_nn59_guard_has_exact_canonical_registration()
                entry.write_text(json.dumps(other))
                self.assertEqual(len(pc.load_registry(root)), 2)
                with self.assertRaises(AssertionError):
                    self.test_nn59_guard_has_exact_canonical_registration()

    def test_nn58_guard_has_exact_canonical_registration(self) -> None:
        assert_nn58_registration(self, pc.REPO_ROOT)

    def test_required_metadata_invokes_the_catalogue_and_independent_guard(self) -> None:
        ci = (pc.REPO_ROOT / ".github/workflows/ci.yml").read_text()
        metadata = workflow_step(ci, "Verify repo-wide metadata contracts")
        header, run = metadata.split("        run: |\n", 1)
        # Only the exact package-local selector and benchmark base are
        # admitted before the required fail-closed command list.
        self.assertEqual(
            header,
            "      - name: Verify repo-wide metadata contracts\n"
            "        id: metadata-contracts\n"
            "        if: needs.detect.outputs.contracts_required == 'true'\n"
            "        env:\n"
            "          BENCHMARK_CONTENT_DIFF_BASE: ${{ needs.detect.outputs.metadata_diff_base }}\n",
        )
        commands = [line.strip() for line in run.splitlines()]
        self.assertEqual(commands.count("python3 code/scripts/portfolio_checks.py"), 1)
        # The directly invoked pair pins each other's activation. This is
        # bounded single-invocation assurance, not combined-removal protection.
        for pattern in ("test_portfolio_checks.py", "test_ci_metadata_consumer_split.py"):
            invocation = "python3 -m unittest discover -s code/scripts/tests -p '" + pattern + "'"
            self.assertEqual(commands.count(invocation), 1,
                             f"required {pattern} needs one plain unsuppressed invocation")

    def test_nn58_registration_removal_and_valid_target_redirect_are_rejected(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nn58-registration-") as temporary:
            root = Path(temporary)
            registry = root / pc.REGISTRY_DIR
            registry.mkdir(parents=True)
            tests = root / "code/scripts/tests"
            tests.mkdir()
            for name in ("test_nn58_warrant_ci_gate.py", "test_other.py"):
                (tests / name).write_text("# existing target for catalogue admission\n")
            (registry / "other.json").write_text(json.dumps({"description": "unrelated valid check", "commands": [[*UNITTEST, "test_other.py"]]}))
            entry = registry / (NN58_CHECK + ".json")
            entry.write_text(json.dumps({"description": "NN58 wiring guard", "commands": [list(NN58_COMMAND)]}))
            assert_nn58_registration(self, root)
            entry.unlink()
            with self.assertRaises((AssertionError, pc.RegistryError)):
                assert_nn58_registration(self, root)
            entry.write_text(json.dumps({"description": "redirected", "commands": [[*UNITTEST, "test_other.py"]]}))
            # A valid but wrong target is accepted by the generic loader, then
            # rejected by this separately required exact-registration oracle.
            self.assertEqual(len(pc.load_registry(root)), 2)
            with self.assertRaises(AssertionError):
                assert_nn58_registration(self, root)

    def test_real_registry_is_valid_and_covers_the_moved_checks(self) -> None:
        names = {c.name for c in pc.load_registry()}
        self.assertTrue({"benchmark-content-guard", "privacy-lint"} <= names, names)

    def test_ci_yml_runs_the_runner_not_individual_portfolio_steps(self) -> None:
        ci = (pc.REPO_ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        self.assertIn("python3 code/scripts/portfolio_checks.py", ci)
        for check in pc.load_registry():
            for command in check.commands:
                if command[0].startswith("code/scripts/"):
                    self.assertNotIn(
                        f"python3 {command[0]}",
                        ci,
                        f"{command[0]} is registered in portfolio_checks.d; "
                        "remove its separate ci.yml step",
                    )


if __name__ == "__main__":
    unittest.main()
