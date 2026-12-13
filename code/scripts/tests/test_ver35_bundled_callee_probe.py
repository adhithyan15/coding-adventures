"""Original callee/context predicates cannot borrow a different sealed role."""

from __future__ import annotations

import copy
import json
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_bundled_extractor_probe as original
import test_ver35_callee_context_probe as context_data
import test_ver35_mir_callee_probe as callee_data
import ver35_bundled_callee_probe as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import TOOL
from test_ver35_mir_projection import encode
from test_ver35_mir_refusal import good
from test_ver35_rust_diagnostics import encode as diagnostic
from ver35_process import ToolResult

compiler = probe.compiler


def values(case, failure=None):
    if case == "typed-mir-valid":
        return original.values(case, "mir" if failure == "mir" else None)
    if case == "mir-callees-valid":
        value = callee_data.fixture()
        value["mir"] = json.loads(original.values("typed-mir-valid")[3])
        if failure == "callee-mir":
            value["mir"]["bodies"][0]["blocks"][0]["statement_count"] += 1
        elif failure == "empty":
            value["definitions"], value["mir"]["external_crates"] = [], []
            for body in value["mir"]["bodies"]:
                for block in body["blocks"]:
                    call = block["callee"]
                    if call is not None and call.get("crate", 0) > 0:
                        block["callee"] = {"kind": "function-pointer", "instance": "not-resolved"}
        return 0, b"", b"", encode(value)
    if case.startswith("callee-context-") and case.removeprefix("callee-context-") in probe.contexts.ALIASES:
        name = case.removeprefix("callee-context-")
        value = context_data.packet(name)
        if name == "valid":
            if failure == "alias":
                value["extern_projection"]["bindings"][1]["alias"] = "other"
            elif failure == "implicit":
                value["extern_projection"]["bindings"][0]["alias"] = "other"
            elif failure == "body":
                value["callees"]["mir"]["bodies"][0]["blocks"][7]["callee"] = {
                    "kind": "definition", "crate": 0, "index": 1, "generic_arguments": "not-projected", "instance": "not-resolved"}
            elif failure == "declarations":
                rows = value["callees"]["mir"]["inventory"]["definitions"]
                rows.append({"index": len(rows), "kind": "extern_crate", "parent": 0, "payload": {}})
                value["extern_projection"]["inventory"] = copy.deepcopy(value["callees"]["mir"]["inventory"])
                value["extern_projection"]["bindings"].append({"definition": rows[-1]["index"], "kind": "external",
                                                            "declared_name": "core", "alias": "other_core", "crate": 1})
        return 0, b"", b"", encode(value)
    if case in ("mir-callees-type-error", "callee-context-type-error"):
        row = good()
        if failure == case+"-primary":
            row["spans"][0]["is_primary"] = False
        return 1, b"", diagnostic(row), b""
    budget = case.endswith("definition-budget")
    return (6 if budget else 5), b"", (b"ver35 definition budget exceeded\n" if budget else b"ver35 MIR projection unsupported\n"), b""


class CalleeDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            case = argv[argv.index("--name")+1].removeprefix(self.name+"-")
            return ToolResult(0, frame(*values(case, self.failure)), b"")
        result = super().__call__(argv, **kwargs)
        if argv[2] == "import":
            self.snapshots.append(dict(self.staged))
        return result


class BundledCalleeTests(unittest.TestCase):
    def setUp(self):
        self.fixture = original.BundledExtractorTests()
        self.fixture.setUp()
        self.addCleanup(self.fixture.doCleanups)
        self.built, self.arguments, self.root = self.fixture.built, self.fixture.arguments, self.fixture.root

    def capture(self, failure=None, tools=None):
        fake = CalleeDocker(failure)
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.builder, "build_bundled_definition_driver", return_value=self.built) as owned, patch.object(
            compiler, "run_trusted_tool", fake
        ), patch.object(compiler, "_toolchain_bundle", side_effect=tools or (lambda *_a, **_k: (dict(original.build_data.RUNTIME), copy.deepcopy(original.build_data.TOOLS)))):
            result = probe.probe_bundled_callees(**self.arguments, docker="/trusted/docker")
        return result, fake, owned

    def test_original_twelve_ordered_maps_and_own_policies_preserve_unknowns_and_cleanup(self):
        result, fake, owned = self.capture()
        owned.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        expected = ("typed-mir-valid",)+tuple("mir-callees-"+name for name in ("valid", "unsupported", "type-error", "definition-budget"))
        expected += tuple("callee-context-"+name for name in ("valid", "std", "core-alias", "self-alias", "unsupported", "type-error", "definition-budget"))
        self.assertEqual(tuple(result["runtime"]), expected)
        self.assertEqual(len(fake.snapshots), 12)
        self.assertEqual(len(result["observations"]), 8)
        self.assertEqual(result["driver"], self.built["driver"])
        self.assertEqual(result["source_bundle"], self.built["source_bundle"])
        self.assertEqual(result["mir_snapshot_relation"], "exact-original-canonical-data-only")
        self.assertEqual(result["import_policy_scope"], "own-four-combined-contexts-only")
        self.assertEqual(result["native_coverage"], "not-measured")
        self.assertEqual(result["instance_resolution"], "not-resolved")
        self.assertEqual(result["eligibility"], "not-evaluated")
        for name in probe.contexts.ALIASES:
            row = result["observations"]["callee-context-"+name]
            self.assertEqual(row["policy_outcome"], "expected-known-std-refusal" if name == "std" else "baseline-satisfied-data-only")
            self.assertEqual(row["context"]["callees"]["unresolved_function_pointers"], 1)
            self.assertEqual(row["context"]["callees"]["unavailable_function_count"], 1)
        for staged, (case, files) in zip(fake.snapshots, probe._fixtures().items(), strict=True):
            for path, raw in files.items():
                self.assertEqual(staged[path], raw)
            self.assertEqual(probe._identity(staged["opt/rust/bin/ver35-definition-driver"]), self.built["driver"])
            self.assertNotIn("opt/rust/bin/ver35-bundled-definition-driver", staged)
            self.assertEqual(result["scripts"][case], compiler._script(case))
            self.assertNotIn("RUSTC_BOOTSTRAP", result["scripts"][case])
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_source_before_tools_closed_api_and_fixed_private_errors(self):
        with patch.object(probe.builder, "build_bundled_definition_driver", side_effect=AssertionError("before tools")), self.assertRaises(probe.BundledCalleeError):
            probe.probe_bundled_callees(**(self.arguments | {"source_bundle_sha256": "invalid"}))
        for key in ("source_path", "source_sha256", "source_override", "native_override", "report_override", "fixture", "profile", "command"):
            with self.assertRaises(TypeError):
                probe.probe_bundled_callees(**self.arguments, **{key: "other"})
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.builder, "build_bundled_definition_driver", side_effect=probe.builder.BundledBuildError("private_marker")), self.assertRaises(probe.BundledCalleeError) as error:
            probe.probe_bundled_callees(**self.arguments)
        self.assertNotIn("private_marker", str(error.exception))

    def test_proper_source_role_native_elf_build_status_projection_and_stream_are_required(self):
        saved = copy.deepcopy(self.built)
        for mode in ("schema", "driver_kind", "source_bundle", "tools", "cases", "invocations", "driver", "status", "projection", "stream"):
            self.built = copy.deepcopy(saved)
            if mode in ("schema", "driver_kind", "source_bundle", "tools", "cases", "invocations", "driver"):
                self.built[mode] = {} if type(self.built[mode]) is dict else "other"
            else:
                row = self.built["cases"][probe.builder.PRODUCTION]
                if mode == "status":
                    row["returncode"] = False
                elif mode == "projection":
                    row["native_projection"]["length"] = 1
                else:
                    row["streams"]["artifact"]["sha256"] = "0"*64
            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=AssertionError("before runtime")), self.assertRaises(probe.BundledCalleeError):
                self.capture()
        self.built = saved

    def test_independently_valid_unintended_packets_and_wrong_structured_primary_refuse(self):
        for failure in ("mir", "callee-mir", "empty", "alias", "implicit", "body", "declarations"):
            if failure == "mir":
                probe.mir.decode_projection(values("typed-mir-valid", failure)[3], profile="fixed-fixture")
            elif failure in ("callee-mir", "empty"):
                value = probe.callees.callees.decode_callees(values("mir-callees-valid", failure)[3], profile="fixed-fixture")
                if failure == "callee-mir":
                    probe.mir._premise(value.mir)
            else:
                probe.contexts.context.decode_context(values("callee-context-valid", failure)[3])
            with self.subTest(failure=failure), self.assertRaises(probe.BundledCalleeError):
                self.capture(failure)
        for case in ("mir-callees-type-error", "callee-context-type-error"):
            with self.subTest(case=case), self.assertRaises(probe.BundledCalleeError):
                self.capture(case+"-primary")

    def test_disabled_std_or_invented_permitted_policy_outcomes_fail(self):
        value = probe.contexts.context.decode_context(encode(context_data.packet()))
        checked = probe.contexts.check_core_imports(value.extern_projection.canonical)
        with patch.object(probe.contexts, "check_core_imports", return_value=checked), self.assertRaisesRegex(probe.BundledCalleeError, "known std"):
            self.capture()
        with patch.object(probe.contexts, "check_core_imports", side_effect=probe.contexts.ImportPolicyError("private_marker")), self.assertRaisesRegex(probe.BundledCalleeError, "own import") as error:
            self.capture()
        self.assertNotIn("private_marker", str(error.exception))

    def test_runtime_shape_argv_boolean_status_stream_staged_catalog_and_lifecycle_refuse(self):
        session = compiler._compiler_session
        for mode in ("type", "extra", "tools", "shared-tools", "cases", "argv", "status", "stream"):
            def drift(*args, mode=mode, **kwargs):
                value = session(*args, **kwargs)
                case = "typed-mir-valid"
                if mode == "type":
                    return None
                if mode == "extra":
                    value["authority"] = "invented"
                elif mode in ("tools", "cases"):
                    value[mode] = {}
                elif mode == "shared-tools":
                    value["tools"][TOOL]["sha256"] = "0"*64
                elif mode == "argv":
                    value["invocations"][case] = ["unreviewed"]
                elif mode == "status":
                    value["cases"][case]["returncode"] = False
                else:
                    value["cases"][case]["streams"]["artifact"]["sha256"] = "0"*64
                return value

            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=drift), self.assertRaises(probe.BundledCalleeError):
                self.capture()
        for selected in (1, 2, 7):
            count = 0

            def tools(*_a, selected=selected, **_k):
                nonlocal count
                count += 1
                payloads, identities = dict(original.build_data.RUNTIME), copy.deepcopy(original.build_data.TOOLS)
                if count == selected:
                    payloads["usr/bin/cc"] = b"inert trusted cc"
                    identities["/usr/bin/cc"] = copy.deepcopy(self.built["tools"]["/usr/bin/cc"])
                return payloads, identities

            with self.subTest(selected=selected), self.assertRaises(probe.BundledCalleeError):
                self.capture(tools=tools)
        for failure in ("run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.BundledCalleeError):
                self.capture(failure)


if __name__ == "__main__":
    unittest.main()
