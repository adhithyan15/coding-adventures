"""Successful compilation cannot replace a missing independently decoded tag."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_statement_probe as original
import ver35_statement_extra_probe as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import TOOL
from ver35_process import ToolResult

compiler = probe.compiler


def packet(name, failure=None):
    value = original.packet()
    rows = value["bodies"][0]["blocks"][0]["statements"]
    if failure in {"repeat", "aggregate", "unary-op", "discriminant"}:
        for row in rows:
            if row["rvalue"] == failure:
                row["rvalue"] = "use"
    elif failure == "assume":
        for row in rows:
            if row["intrinsic"] == "assume":
                row["intrinsic"] = "copy-non-overlapping"
    elif failure in {"std", "unreviewed"}:
        crates = value["context"]["extern_projection"]["external_crates"]
        crates.append({"index": max(row["index"] for row in crates)+1, "name": failure, "stable_crate_id": "e"*16})
    elif failure == "alias":
        value["context"]["extern_projection"]["bindings"][1]["alias"] = "other"
    elif failure == "rows":
        rows.clear()
        value["context"]["callees"]["mir"]["bodies"][0]["blocks"][0]["statement_count"] = 0
    elif failure == "assignment":
        for row in rows:
            if row["kind"] == "assign":
                row.update(kind="nop", rvalue=None)
    return value


class ExtraDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            name = argv[argv.index("--name")+1].removeprefix(self.name+"-statement-extra-")
            return ToolResult(0, frame(0, artifact=original.encode(packet(name, self.failure))), b"")
        value = super().__call__(argv, **kwargs)
        if argv[2] == "import":
            self.snapshots.append(dict(self.staged))
        return value


class StatementExtraTests(unittest.TestCase):
    def setUp(self):
        self.fixture = original.StatementProbeTests()
        self.fixture.setUp()
        self.addCleanup(self.fixture.doCleanups)
        self.reference = self.fixture.run_probe()[0]
        self.arguments, self.root = self.fixture.arguments, self.fixture.root

    def run_probe(self, failure=None):
        fake = ExtraDocker(failure)
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.production, "probe_bundled_statements", return_value=self.reference) as owned, patch.object(
            compiler, "run_trusted_tool", fake
        ), patch.object(compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(original.RUNTIME), copy.deepcopy(original.TOOLS))):
            result = probe.probe_statement_extras(**self.arguments, docker="/trusted/docker")
        return result, fake, owned

    def test_three_owned_witnesses_stage_original_bytes_and_check_their_own_policy(self):
        result, fake, owned = self.run_probe()
        owned.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        self.assertEqual(len(fake.snapshots), 3)
        self.assertEqual(result["driver"], self.reference["driver"])
        self.assertEqual(result["source_bundle"], self.reference["source_bundle"])
        self.assertEqual(result["native_coverage"], "not-measured")
        self.assertEqual(result["eligibility"], "not-evaluated")
        for staged, (name, raw) in zip(fake.snapshots, probe.FIXTURES.items(), strict=True):
            self.assertEqual(staged["input/mir-fixture.rs"], raw)
            self.assertEqual(probe._identity(staged["opt/rust/bin/ver35-bundled-definition-driver"]), result["driver"])
            row = result["observations"][name]
            self.assertEqual(row["import_policy"]["projection"], row["statements"]["context"]["extern_projection"]["identity"])
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 3)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_source_admission_before_tools_and_closed_public_override_surface(self):
        with patch.object(probe.production, "probe_bundled_statements", side_effect=AssertionError("before tools")), self.assertRaises(probe.StatementExtraError):
            probe.probe_statement_extras(**(self.arguments | {"source_bundle_sha256": "invalid"}))
        for key in ("source_override", "native_override", "report_override", "profile", "fixture", "command"):
            with self.assertRaises(TypeError):
                probe.probe_statement_extras(**self.arguments, **{key: "other"})

    def test_complete_parent_then_owner_source_native_script_catalog_drift_refuses(self):
        saved = copy.deepcopy(self.reference)
        for mode in ("schema", "source_bundle", "driver", "sources", "scripts", "runtime", "feature", "native", "catalog", "subset"):
            self.reference = copy.deepcopy(saved)
            if mode in ("schema", "source_bundle", "driver", "sources", "scripts", "runtime"):
                self.reference[mode] = {} if type(self.reference[mode]) is dict else "other"
            elif mode == "feature":
                self.reference["intrinsic_feature_context"] = "all-contexts"
            elif mode == "native":
                self.reference["build"]["driver"]["sha256"] = "0"*64
            else:
                selected = self.reference["runtime"].values() if mode == "subset" else (self.reference["runtime"]["valid"],)
                for run in selected:
                    run["tools"][TOOL]["sha256"] = "0"*64
            with self.subTest(mode=mode), self.assertRaises(probe.StatementExtraError):
                self.run_probe()
        self.reference = saved

    def test_independently_valid_missing_witnesses_and_bad_snapshot_policies_refuse(self):
        failures = ("repeat", "aggregate", "unary-op", "discriminant", "assume", "rows", "assignment", "alias", "std", "unreviewed")
        for failure in failures:
            for name in probe.FIXTURES:
                probe.production.statements.decode_statements(original.encode(packet(name, failure)))
            with self.subTest(failure=failure), self.assertRaises(probe.StatementExtraError):
                self.run_probe(failure)
        # Both malicious imports are unbound, leaving exactly the two intended
        # core declarations intact. Their own import policy must still run.
        for failure in ("std", "unreviewed"):
            value = probe.production.statements.decode_statements(original.encode(packet("scalar", failure)))
            probe.production.prior._intended(value.context, "valid")
            with patch.object(probe, "check_core_imports", wraps=probe.check_core_imports) as checker, self.assertRaises(probe.StatementExtraError):
                self.run_probe(failure)
            self.assertEqual(checker.call_count, 1)

    def test_exact_case_argv_stream_status_and_actual_staged_catalog_re_admitted(self):
        original_session = compiler._compiler_session
        for mode in ("type", "extra", "tools", "shared-tools", "case", "argv", "status", "stream"):
            def drift(*args, mode=mode, **kwargs):
                value = original_session(*args, **kwargs)
                case = "statement-extra-scalar"
                if mode == "type":
                    return None
                if mode == "extra":
                    value["authority"] = "invented"
                elif mode in ("tools", "case"):
                    value["tools" if mode == "tools" else "cases"] = {}
                elif mode == "shared-tools":
                    value["tools"][TOOL]["sha256"] = "0"*64
                elif mode == "argv":
                    value["invocations"][case] = ["unreviewed"]
                elif mode == "status":
                    value["cases"][case]["returncode"] = False
                else:
                    value["cases"][case]["streams"]["artifact"]["sha256"] = "0"*64
                return value
            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=drift), self.assertRaises(probe.StatementExtraError):
                self.run_probe()
        for failure in ("run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.StatementExtraError):
                self.run_probe(failure)

    def test_exact_three_standard_modes_and_only_two_direct_intrinsic_feature_cases(self):
        self.assertEqual(compiler.STATEMENT_EXTRA_RUNS, {"statement-extra-scalar", "statement-extra-enum", "statement-extra-assume"})
        self.assertEqual(compiler.STATEMENT_FEATURE_CONTROLS, {"statement-categories-intrinsic", "statement-extra-assume"})
        self.assertEqual(len(compiler.STATEMENT_RUNS), 10)
        for case in compiler.STATEMENT_EXTRA_RUNS:
            self.assertEqual(compiler._profile_argv(case), ("/opt/rust/bin/ver35-bundled-definition-driver", "statement-categories-fixture"))
            self.assertEqual("RUSTC_BOOTSTRAP=1" in compiler._script(case), case == "statement-extra-assume")
            for mode in ("definition-coverage", "mir-coverage", "fixture-coverage", "resolver-coverage", "callee-coverage", "statement-coverage"):
                with self.assertRaises(compiler.CompilerError):
                    compiler._script(case, capture=mode)
            with self.assertRaises(compiler.CompilerError):
                compiler._rustc_argv(case)
        self.assertNotIn("RUSTC_BOOTSTRAP", compiler._script(compiler.INSTALLED_STATEMENT_CASE))


if __name__ == "__main__":
    unittest.main()
