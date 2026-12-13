"""An eighth installed snapshot must satisfy its own import predicate."""

from __future__ import annotations

import copy
import hashlib
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_installed_callee_context as older
import test_ver35_mir_statements as statement_data
import test_ver35_statement_probe as fixed_data
import ver35_installed_statements as capture
from test_ver35_compiler_probe import frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_mir_projection import encode
from ver35_process import ToolResult


def packet(failure=None):
    value = statement_data.fixture()
    nested = value["context"]
    if failure in ("statement-std", "statement-unreviewed"):
        nested["extern_projection"]["external_crates"][1]["name"] = "std" if failure == "statement-std" else "private_crate"
    elif failure == "statement-unresolved":
        nested["extern_projection"]["bindings"][2].update(kind="unresolved", crate=None)
    elif failure == "statement-empty":
        nested["callees"]["definitions"] = []
        nested["callees"]["mir"]["external_crates"] = []
        for body in nested["callees"]["mir"]["bodies"]:
            for block in body["blocks"]:
                if block["callee"] is not None:
                    block["callee"] = {"kind": "function-pointer", "instance": "not-resolved"}
    elif failure == "statement-rows":
        for body, expected in zip(value["bodies"], nested["callees"]["mir"]["bodies"], strict=True):
            for block, block_expected in zip(body["blocks"], expected["blocks"], strict=True):
                block["statements"] = []
                block_expected["statement_count"] = 0
    elif failure == "statement-no-assign":
        for row in value["bodies"][0]["blocks"][0]["statements"]:
            if row["kind"] == "assign":
                row.update(kind="nop", rvalue=None)
    elif failure == "statement-inventory":
        nested["extern_projection"]["inventory"]["definitions"].append({"index": 999, "kind": "module", "parent": 0, "payload": {}})
    if failure != "statement-inventory":
        capture.statements.decode_statements(encode(value))
    return value


class EightViewDocker(older.SevenViewDocker):
    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            case = argv[argv.index("--name")+1].removeprefix(self.name+"-")
            if case == capture.compiler.INSTALLED_STATEMENT_CASE:
                self.calls.append((argv, kwargs))
                return ToolResult(0, frame(artifact=encode(packet(self.failure))), b"")
        return super().__call__(argv, **kwargs)


class InstalledStatementsTests(unittest.TestCase):
    def setUp(self):
        self.old = older.InstalledContextTests()
        self.old.setUp()
        self.addCleanup(self.old.doCleanups)
        fixed = fixed_data.StatementProbeTests()
        fixed.setUp()
        self.addCleanup(fixed.doCleanups)
        self.fixed = fixed.run_probe()[0]
        self.root = fixed.root
        self.arguments = dict(self.old.arguments)
        self.arguments.pop("source_sha256")
        self.arguments.update(fixed.arguments)

    def run_capture(self, failure=None, premise=None):
        old = self.old.old.old
        fake = EightViewDocker(old.views.source_packet, old.views.import_packet,
                               older.old_entry.old_entry.prior.prior.journal(old.views.source.members),
                               old.use.use_packet, old.module_packet, failure)
        with patch.object(capture.probe.sources, "ROOT", self.root), patch.object(capture.probe, "probe_bundled_statements", side_effect=premise, return_value=self.fixed) as owned, patch.object(
            capture.compiler, "run_trusted_tool", fake
        ), patch.object(capture.compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))):
            result = capture.capture_installed_statements(**self.arguments, docker="/trusted/docker")
        return result, fake, owned

    def test_eight_views_stage_one_native_twice_and_check_seventh_eighth_policies_independently(self):
        with patch.object(capture.probe.prior, "_premise", side_effect=AssertionError("fixed body obligations are not installed obligations")):
            result, fake, owned = self.run_capture()
        self.assertEqual(len(result["runtime"]["cases"]), 8)
        self.assertEqual(result["native_binary_aliases"], "one-verified-native-two-fixed-paths")
        self.assertEqual(fake.staged[capture.ALIAS], fake.staged[capture.LEGACY_ALIAS])
        self.assertEqual(capture._identity(fake.staged[capture.ALIAS]), result["driver"])
        self.assertEqual(result["compiler_local_ids"], "not-joined")
        self.assertEqual(result["callee_import_policy"], "not-established")
        self.assertEqual(result["context_import_policy"]["projection"], result["callee_import_context"]["extern_projection"]["identity"])
        self.assertEqual(result["statement_import_policy"]["projection"], result["statements"]["context"]["extern_projection"]["identity"])
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(result["sdk_body_effects"], "not-projected")
        self.assertEqual(result["native_coverage"], "not-measured")
        self.assertEqual(sum(argv[2] == "import" for argv, _ in fake.calls), 1)
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 8)
        for name, raw in self.old.old.old.views.source.members.items():
            self.assertEqual(fake.staged["input/codec/"+name], raw)
        owned.assert_called_once_with(**{key: self.arguments[key] for key in
                                      ("toolchain", "metadata_pins", "support_pins", "source_bundle_sha256")}, docker="/trusted/docker")
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_package_admission_before_tools_retains_original_bytes_after_replacement(self):
        with patch.object(capture.probe, "probe_bundled_statements", side_effect=AssertionError("before tools")), self.assertRaises(capture.InstalledStatementError):
            capture.capture_installed_statements(**(self.arguments | {"version": "other"}))
        source = self.old.old.old.views.source
        digest = hashlib.sha256(source.artifact.read_bytes()).hexdigest()
        raw = source.members["src/lib.rs"]

        def replace(**_kwargs):
            source.artifact.write_bytes(b"inert replacement")
            (source.repo/"code/packages/rust/wasm-leb128/src/lib.rs").write_bytes(b"inert replacement")
            return self.fixed

        result, fake, _ = self.run_capture(premise=replace)
        self.assertEqual(result["artifact"]["sha256"], digest)
        self.assertEqual(fake.staged["input/codec/src/lib.rs"], raw)

    def test_all_fixed_source_native_owner_roles_and_ten_catalogs_are_readmitted(self):
        original = copy.deepcopy(self.fixed)
        for mode in ("schema", "driver", "source", "runtime", "sources", "feature", "scripts", "build-kind", "build-driver"):
            self.fixed = copy.deepcopy(original)
            if mode == "schema":
                self.fixed["schema"] = "legacy"
            elif mode == "driver":
                self.fixed["driver"]["sha256"] = "b"*64
            elif mode == "source":
                self.fixed["source_bundle"]["identity"]["sha256"] = "b"*64
            elif mode == "runtime":
                self.fixed["runtime"] = {}
            elif mode == "sources":
                self.fixed["sources"]["pointer"]["sha256"] = "b"*64
            elif mode == "feature":
                self.fixed["intrinsic_feature_context"] = "inherited"
            elif mode == "scripts":
                self.fixed["scripts"] = {}
            elif mode == "build-kind":
                self.fixed["build"]["driver_kind"] = "legacy"
            else:
                self.fixed["build"]["driver"]["sha256"] = "b"*64
            with self.subTest(mode=mode), patch.object(capture.compiler, "_compiler_session", side_effect=AssertionError("before installed runtime")), self.assertRaises(capture.InstalledStatementError):
                self.run_capture()
        self.fixed = copy.deepcopy(original)
        for run in self.fixed["runtime"].values():
            saved = run["tools"]
            run["tools"] = {}
            with self.assertRaises(capture.InstalledStatementError):
                self.run_capture()
            run["tools"] = saved
        self.fixed["runtime"]["std"]["tools"] = dict(self.fixed["runtime"]["std"]["tools"]) | {"/usr/bin/cc": copy.deepcopy(self.fixed["build"]["tools"]["/usr/bin/cc"])}
        with self.assertRaises(capture.InstalledStatementError):
            self.run_capture()
        self.fixed = copy.deepcopy(original)
        for run in self.fixed["runtime"].values():
            next(iter(run["tools"].values()))["sha256"] = "b"*64
        # All ten catalogs agree, but cannot borrow an identity absent from
        # their own admitted build even when case packets remain well formed.
        with self.assertRaises(capture.InstalledStatementError):
            self.run_capture()

    def test_eighth_own_bad_imports_refuse_after_the_seventh_policy_passes(self):
        for failure in ("statement-std", "statement-unresolved", "statement-unreviewed"):
            with patch.object(capture, "check_core_imports", wraps=capture.check_core_imports) as policies, self.assertRaises(capture.InstalledStatementError):
                self.run_capture(failure)
            self.assertEqual(policies.call_count, 2)
            self.assertEqual(policies.call_args.args, (capture.statements.decode_statements(encode(packet(failure))).context.extern_projection.canonical,))

    def test_every_old_new_view_nonempty_premise_and_lifecycle_refusal_is_retained(self):
        for failure in ("statement-empty", "statement-rows", "statement-no-assign", "statement-inventory", "context-profile", "context-inventory",
                        "context-crate", "context-empty", "context-std", "callee-profile", "callee-hash", "callee-empty", "module-context", "module-std",
                        "use-context", "use-std", "loader-bytes", "loader-denied", "loader-cwd", "loader-budget", "source-bytes", "import-profile",
                        "import-binding", "run", "framing", "export-status", "remaining", "identity", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(capture.InstalledStatementError):
                self.run_capture(failure)
        with self.assertRaises(capture.InstalledStatementError) as error:
            self.run_capture(premise=capture.probe.StatementProbeError("private_marker"))
        self.assertNotIn("private_marker", str(error.exception))

    def test_reported_runtime_catalog_cases_argv_status_and_artifact_metadata_are_rechecked(self):
        original = capture.compiler._compiler_session
        for mode in ("root", "tools", "cases", "argv", "status", "extra", "stream"):
            def drift(*args, mode=mode, **kwargs):
                value = original(*args, **kwargs)
                case = capture.compiler.INSTALLED_STATEMENT_CASE
                if mode == "root":
                    return None
                if mode == "tools":
                    value["tools"] = {}
                elif mode == "cases":
                    del value["cases"][case]
                elif mode == "argv":
                    value["invocations"][case] = []
                elif mode == "status":
                    value["cases"][case]["returncode"] = False
                elif mode == "extra":
                    value["cases"][case]["unreviewed"] = True
                else:
                    value["cases"][case]["streams"]["artifact"]["sha256"] = "b"*64
                return value
            with self.subTest(mode=mode), patch.object(capture.compiler, "_compiler_session", side_effect=drift), self.assertRaises(capture.InstalledStatementError):
                self.run_capture()

    def test_alias_staging_checks_source_native_equality_and_unchanged_runtime_budgets(self):
        for payloads, limit in (({}, None), ({capture.LEGACY_ALIAS: b"wrong"}, None),
                                ({capture.LEGACY_ALIAS: b"native", capture.ALIAS: b"collision"}, None),
                                ({capture.LEGACY_ALIAS: b"native"}, "files"), ({capture.LEGACY_ALIAS: b"native"}, "bytes")):
            with patch.object(capture.staging, "_stage", return_value=(dict(payloads), {})), patch.object(
                capture.compiler, "MAX_FILES", 1 if limit == "files" else 256
            ), patch.object(capture.compiler, "MAX_BUNDLE", 1 if limit == "bytes" else 768*1024*1024), self.assertRaises(capture.compiler.CompilerError):
                capture._stage("unused", lambda *_a: self.fail("no tools"), {}, b"native", {})

    def test_installed_statement_case_never_inherits_fixture_bootstrap_or_capture_modes(self):
        case = capture.compiler.INSTALLED_STATEMENT_CASE
        self.assertEqual(capture.compiler._profile_argv(case), ("/opt/rust/bin/ver35-bundled-definition-driver", "statement-categories-installed"))
        self.assertNotIn("RUSTC_BOOTSTRAP", capture.compiler._script(case))
        self.assertNotIn(case, capture.compiler.STATEMENT_RUNS)
        with self.assertRaises(capture.compiler.CompilerError):
            capture.compiler._rustc_argv(case)
        for mode in ("definition-coverage", "mir-coverage", "fixture-coverage", "resolver-coverage", "callee-coverage"):
            with self.assertRaises(capture.compiler.CompilerError):
                capture.compiler._script(case, capture=mode)
        for key in ("source_override", "report_override", "native_override", "profile"):
            with self.assertRaises(TypeError):
                capture.capture_installed_statements(**self.arguments, **{key: {}})


if __name__ == "__main__":
    unittest.main()
