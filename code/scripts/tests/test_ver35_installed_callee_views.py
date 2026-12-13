"""Installed callee data cannot inherit another invocation's import policy."""

from __future__ import annotations

import base64
import copy
import hashlib
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_installed_module_views as old_entry
import test_ver35_resolver_callee_probe as fixtures
import ver35_installed_callee_views as capture
from test_ver35_compiler_probe import frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_mir_callees import fixture as catalog_fixture
from test_ver35_mir_projection import encode
from ver35_process import ToolResult


class SixViewDocker(old_entry.FiveViewDocker):
    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            case = argv[argv.index("--name")+1].removeprefix(self.name+"-")
            if case == capture.compiler.INSTALLED_CALLEE_CASE:
                self.calls.append((argv, kwargs))
                value = catalog_fixture("installed-codec")
                if self.failure == "callee-profile":
                    value = catalog_fixture()
                elif self.failure == "callee-hash":
                    value["definitions"][0]["stable_crate_id"] = "0"*16
                elif self.failure == "callee-coverage":
                    value["definitions"] = []
                elif self.failure == "callee-empty":
                    value["definitions"] = []
                    value["mir"]["external_crates"] = []
                    for body in value["mir"]["bodies"]:
                        for block in body["blocks"]:
                            if block["callee"] is not None:
                                block["callee"] = {"kind": "function-pointer", "instance": "not-resolved"}
                if self.failure == "callee-empty":
                    capture.callees.decode_callees(encode(value), profile="installed-codec")
                return ToolResult(0, frame(artifact=encode(value)), b"")
        return super().__call__(argv, **kwargs)


class InstalledCalleeTests(unittest.TestCase):
    def setUp(self):
        self.old = old_entry.InstalledModuleTests()
        self.old.setUp()
        self.addCleanup(self.old.doCleanups)
        self.arguments = dict(self.old.arguments)
        premise = fixtures.ResolverCalleeTests()
        premise.setUp()
        self.fixed = premise.run_probe()[0]

    def run_capture(self, failure=None, premise=None):
        views, use = self.old.views, self.old.use
        fake = SixViewDocker(views.source_packet, views.import_packet, old_entry.prior.prior.journal(views.source.members),
                             use.use_packet, self.old.module_packet, failure)
        with patch.object(capture.probe, "probe_resolver_callees", side_effect=premise, return_value=self.fixed) as owned, patch.object(
            capture.compiler, "run_trusted_tool", fake
        ), patch.object(capture.compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))):
            result = capture.capture_installed_callee_views(**self.arguments, docker="/trusted/docker")
        return result, fake, owned

    def test_six_exact_views_share_original_image_and_keep_ids_imports_effects_unresolved(self):
        result, fake, owned = self.run_capture()
        self.assertEqual(result["callee_projection"]["external_definition_count"], 2)
        self.assertEqual(result["callee_projection"]["profile"], "installed-codec")
        self.assertEqual(result["callee_import_policy"], "not-established")
        self.assertEqual(result["compiler_local_ids"], "not-joined")
        self.assertEqual(result["view_relation"], "same-immutable-input-image")
        self.assertEqual(result["capability_verdict"], "not-evaluated")
        self.assertEqual(result["module_import_policy"]["observation"], "known-import-obligations-satisfied-data-only")
        self.assertEqual(sum(argv[2] == "import" for argv, _ in fake.calls), 1)
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 6)
        for name, raw in self.old.views.source.members.items():
            self.assertEqual(fake.staged["input/codec/"+name], raw)
        self.assertEqual(set(result["runtime"]["cases"]), set(capture.CASES))
        owned.assert_called_once_with(**{key: self.arguments[key] for key in
                                      ("toolchain", "metadata_pins", "support_pins", "source_sha256")}, docker="/trusted/docker")
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_source_admission_precedes_tools_and_retains_original_bytes_after_replacement(self):
        with patch.object(capture.probe, "probe_resolver_callees", side_effect=AssertionError("before tools")), self.assertRaises(capture.CalleeCaptureError):
            capture.capture_installed_callee_views(**(self.arguments | {"version": "other"}))
        digest = hashlib.sha256(self.old.views.source.artifact.read_bytes()).hexdigest()
        original = self.old.views.source.members["src/lib.rs"]

        def replace(**_kwargs):
            self.old.views.source.artifact.write_bytes(b"inert replacement")
            (self.old.views.source.repo/"code/packages/rust/wasm-leb128/src/lib.rs").write_bytes(b"inert replacement")
            return self.fixed

        result, fake, _ = self.run_capture(premise=replace)
        self.assertEqual(result["artifact"]["sha256"], digest)
        self.assertEqual(fake.staged["input/codec/src/lib.rs"], original)

    def test_all_ten_native_ids_source_roles_schema_and_projection_are_bound(self):
        original = copy.deepcopy(self.fixed)
        for index in range(10):
            self.fixed = copy.deepcopy(original)
            (self.fixed, *capture.probe._views(self.fixed["resolver_fixtures"]))[index]["driver"]["sha256"] = "b"*64
            with self.subTest(index=index), self.assertRaises(capture.CalleeCaptureError):
                self.run_capture()
        for mode in ("schema", "cases", "source", "build-schema", "projection", "missing"):
            self.fixed = copy.deepcopy(original)
            built = capture.probe._views(self.fixed["resolver_fixtures"])[-1]["build"]
            if mode == "schema":
                self.fixed["schema"] = "other"
            elif mode == "cases":
                self.fixed["runtime"] = {}
            elif mode == "source":
                built["source"]["sha256"] = "b"*64
            elif mode == "build-schema":
                built["schema"] = "other"
            elif mode == "projection":
                built["cases"]["trusted-definition-driver-build"]["native_projection"]["length"] = 1
            else:
                self.fixed = {}
            with self.subTest(mode=mode), self.assertRaises(capture.CalleeCaptureError):
                self.run_capture()

    def test_all_fourteen_original_json_and_callee_catalogs_agree_before_tools(self):
        views = capture.probe._views(self.fixed["resolver_fixtures"])
        runs = [view["runtime"]["valid"] for view in views[2:]] + list(views[0]["runtime"].values()) + list(self.fixed["runtime"].values())
        self.assertEqual(len(runs), 14)
        for run in runs:
            saved = run["tools"]
            run["tools"] = {}
            with patch.object(capture.compiler, "_compiler_session", side_effect=AssertionError("before runtime")), self.assertRaises(capture.CalleeCaptureError):
                self.run_capture()
            run["tools"] = saved

    def test_each_old_and_new_view_and_every_lifecycle_failure_refuses(self):
        for failure in ("callee-profile", "callee-hash", "callee-coverage", "callee-empty", "module-context", "module-std", "module-reference",
                        "use-context", "use-std", "use-reference", "loader-bytes", "loader-denied", "loader-cwd", "loader-budget",
                        "source-bytes", "import-profile", "import-binding", "run", "framing", "export-status", "remaining", "identity", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(capture.CalleeCaptureError):
                self.run_capture(failure)
        with self.assertRaises(capture.CalleeCaptureError):
            self.run_capture(premise=capture.probe.ResolverCalleeError("fixed"))

    def test_new_runtime_catalog_cases_argv_and_independent_stream_identity_are_required(self):
        original = capture.compiler._compiler_session
        for part in ("tools", "cases", "argv", "stream", "artifact"):
            def drift(*args, part=part, **kwargs):
                value = original(*args, **kwargs)
                if part == "tools":
                    value["tools"] = {}
                elif part == "cases":
                    del value["cases"]["module-installed"]
                elif part == "argv":
                    value["invocations"][capture.compiler.INSTALLED_CALLEE_CASE] = ["unreviewed"]
                elif part == "stream":
                    value["cases"][capture.compiler.INSTALLED_CALLEE_CASE]["streams"]["artifact"]["sha256"] = "b"*64
                else:
                    packet = catalog_fixture("installed-codec")
                    packet["definitions"][0]["stable_crate_id"] = "0"*16
                    raw = encode(packet)
                    value["cases"][capture.compiler.INSTALLED_CALLEE_CASE]["streams"]["artifact"] = {
                        "length": len(raw), "sha256": hashlib.sha256(raw).hexdigest(), "base64": base64.b64encode(raw).decode("ascii")}
                return value
            with self.subTest(part=part), patch.object(capture.compiler, "_compiler_session", side_effect=drift), self.assertRaises(capture.CalleeCaptureError):
                self.run_capture()

    def test_separate_installed_mode_never_enters_old_capture_or_compiler_cases(self):
        case = capture.compiler.INSTALLED_CALLEE_CASE
        self.assertEqual(capture.compiler._profile_argv(case), ("/opt/rust/bin/ver35-definition-driver", "mir-callees-installed"))
        self.assertEqual(len(capture.compiler.MIR_CALLEE_RUNS), 4)
        self.assertEqual(len(capture.compiler.CALLEE_COVERAGE_RUNS), 42)
        with self.assertRaises(capture.compiler.CompilerError):
            capture.compiler._rustc_argv(case)
        for mode in ("definition-coverage", "mir-coverage", "fixture-coverage", "resolver-coverage", "callee-coverage"):
            with self.assertRaises(capture.compiler.CompilerError):
                capture.compiler._script(case, capture=mode)
        for values in ((1, b"", b"", encode(catalog_fixture("installed-codec"))),
                       (0, b"unexpected", b"", encode(catalog_fixture("installed-codec"))),
                       (0, b"", b"warning", encode(catalog_fixture("installed-codec"))), (0, b"", b"", encode(catalog_fixture()))):
            with self.assertRaises(capture.compiler.CompilerError):
                capture.compiler._case(case, values)
        with self.assertRaises(TypeError):
            capture.capture_installed_callee_views(**self.arguments, report_override={})


if __name__ == "__main__":
    unittest.main()
