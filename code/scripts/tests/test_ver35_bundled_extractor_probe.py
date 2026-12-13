"""Closed old extractor witnesses cannot borrow a different sealed native role."""

from __future__ import annotations

import copy
import json
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_definition_probe as definition_data
import test_ver35_extern_probe as extern_data
import test_ver35_fixture_json_probe as json_data
import test_ver35_mir_driver_probe as mir_data
import test_ver35_source_map_probe as source_data
import test_ver35_statement_probe as build_data
import ver35_bundled_extractor_probe as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import TOOL
from ver35_process import ToolResult

compiler = probe.compiler


def values(case, failure=None):
    if case in ("typed-mir-json-type-error", "source-map-json-type-error", "extern-json-type-error"):
        raw = json_data.payload(case)
        if failure == "primary":
            packet = json.loads(raw)
            for span in packet["spans"]:
                span["is_primary"] = False
            raw = json_data.encode(packet)
        return 1, b"", raw, b""
    positives = {"definition-driver-valid": definition_data.inventory, "typed-mir-valid": mir_data.projection,
                 "source-map-valid": source_data.packet, "extern-valid": extern_data.projection}
    if case in positives:
        raw = positives[case]()
        packet = json.loads(raw)
        if failure == "definition" and case == "definition-driver-valid":
            for row in packet["definitions"]:
                if row["kind"] == "associated_function":
                    row["kind"] = "function"
        elif failure == "mir" and case == "typed-mir-valid":
            packet["bodies"][0]["blocks"][-1]["callee"] = {"kind": "definition", "crate": 0, "index": 1,
                                                               "generic_arguments": "not-projected", "instance": "not-resolved"}
        elif failure == "extern" and case == "extern-valid":
            packet["bindings"][0]["alias"] = "different"
        elif failure == "source" and case == "source-map-valid":
            packet["files"][0]["raw_sha256"] = "0"*64
        return 0, b"", b"", extern_data.data.encode(packet)
    controls = {
        "definition-driver-unsupported": (3, probe.definitions.UNSUPPORTED),
        "definition-driver-argument-error": (4, b"ver35 definition producer refused\n"),
        "typed-mir-unsupported": (5, probe.mir.UNSUPPORTED),
        "typed-mir-definition-budget": (6, probe.mir.DEFINITION_BUDGET),
        "source-map-unsupported": (7, probe.source_map.UNSUPPORTED),
        "source-map-hash-control": (7, probe.source_map.UNSUPPORTED),
        "source-map-byte-budget": (8, probe.source_map.BUDGET),
        "extern-unsupported": (9, probe.externs.UNSUPPORTED),
    }
    status, stderr = controls.get(case, (1, b"error[E0308]: deliberate mismatch"))
    return status, b"", stderr, b""


class ExtractorDocker(FakeDocker):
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


class BundledExtractorTests(unittest.TestCase):
    def setUp(self):
        self.fixture = build_data.StatementProbeTests()
        self.fixture.setUp()
        self.addCleanup(self.fixture.doCleanups)
        self.built, self.arguments, self.root = self.fixture.built, self.fixture.arguments, self.fixture.root

    def capture(self, failure=None, tools=None):
        fake = ExtractorDocker(failure)
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.builder, "build_bundled_definition_driver", return_value=self.built) as owned, patch.object(
            compiler, "run_trusted_tool", fake
        ), patch.object(compiler, "_toolchain_bundle", side_effect=tools or (lambda *_a, **_k: (dict(build_data.RUNTIME), copy.deepcopy(build_data.TOOLS)))):
            result = probe.probe_bundled_extractor(**self.arguments, docker="/trusted/docker")
        return result, fake, owned

    def test_original_nineteen_ordered_maps_stage_only_verified_native_and_retain_separate_observations(self):
        result, fake, owned = self.capture()
        owned.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        expected = tuple("definition-driver-"+name for name in ("valid", "unsupported", "type-error", "argument-error"))
        expected += tuple("typed-mir-"+name for name in ("valid", "unsupported", "type-error", "definition-budget"))
        expected += tuple("source-map-"+name for name in ("valid", "unsupported", "hash-control", "byte-budget", "type-error"))
        expected += tuple("extern-"+name for name in ("valid", "unsupported", "type-error"))
        expected += ("typed-mir-json-type-error", "source-map-json-type-error", "extern-json-type-error")
        self.assertEqual(tuple(result["runtime"]), expected)
        self.assertEqual(len(fake.snapshots), 19)
        self.assertEqual(len(result["observations"]), 7)
        self.assertEqual(result["driver"], self.built["driver"])
        self.assertEqual(result["source_bundle"], self.built["source_bundle"])
        self.assertEqual(result["native_coverage"], "not-measured")
        self.assertEqual(result["legacy_error_premise"], "rendered-text-only")
        self.assertEqual(result["structured_error_premise"], "fixed-source-direct-primary-data")
        self.assertEqual(result["eligibility"], "not-evaluated")
        for staged, (case, files) in zip(fake.snapshots, probe._fixtures().items(), strict=True):
            for path, raw in files.items():
                self.assertEqual(staged[path], raw)
            self.assertEqual(probe._identity(staged["opt/rust/bin/ver35-definition-driver"]), self.built["driver"])
            self.assertNotIn("opt/rust/bin/ver35-bundled-definition-driver", staged)
            self.assertEqual(result["scripts"][case], compiler._script(case))
            self.assertNotIn("RUSTC_BOOTSTRAP", result["scripts"][case])
        self.assertEqual(len(probe._fixtures()["source-map-byte-budget"]["input/source-fixture.rs"]), 8*1024*1024+1)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_source_before_tools_closed_api_and_fixed_private_errors(self):
        with patch.object(probe.builder, "build_bundled_definition_driver", side_effect=AssertionError("before tools")), self.assertRaises(probe.BundledExtractorError):
            probe.probe_bundled_extractor(**(self.arguments | {"source_bundle_sha256": "invalid"}))
        for key in ("source_path", "source_sha256", "source_override", "native_override", "report_override", "fixture", "profile", "command"):
            with self.assertRaises(TypeError):
                probe.probe_bundled_extractor(**self.arguments, **{key: "other"})
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.builder, "build_bundled_definition_driver", side_effect=probe.builder.BundledBuildError("private_marker")), self.assertRaises(probe.BundledExtractorError) as error:
            probe.probe_bundled_extractor(**self.arguments)
        self.assertNotIn("private_marker", str(error.exception))

    def test_proper_source_role_native_elf_build_status_projection_and_stream_are_re_admitted(self):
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
            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=AssertionError("before runtime")), self.assertRaises(probe.BundledExtractorError):
                self.capture()
        self.built = saved

    def test_independently_valid_unintended_positive_packets_fail_original_own_predicates(self):
        for case, failure, decode in (("definition-driver-valid", "definition", probe.definitions.decode_inventory),
                                      ("typed-mir-valid", "mir", probe.mir.decode_projection),
                                      ("extern-valid", "extern", probe.externs.decode_extern_projection)):
            decode(values(case, failure)[3], profile="fixed-fixture")
            with self.subTest(case=case), self.assertRaises(probe.BundledExtractorError):
                self.capture(failure)
        for failure in ("source", "primary"):
            with self.subTest(failure=failure), self.assertRaises(probe.BundledExtractorError):
                self.capture(failure)

    def test_runtime_shape_case_argv_boolean_status_stream_staged_catalog_and_lifecycle_refuse(self):
        original = compiler._compiler_session
        for mode in ("type", "extra", "tools", "shared-tools", "cases", "argv", "status", "stream"):
            def drift(*args, mode=mode, **kwargs):
                value = original(*args, **kwargs)
                case = "definition-driver-valid"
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

            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=drift), self.assertRaises(probe.BundledExtractorError):
                self.capture()
        for selected in (1, 2, 9):
            count = 0

            def tools(*_a, selected=selected, **_k):
                nonlocal count
                count += 1
                payloads, identities = dict(build_data.RUNTIME), copy.deepcopy(build_data.TOOLS)
                if count == selected:
                    payloads["usr/bin/cc"] = b"inert trusted cc"
                    identities["/usr/bin/cc"] = copy.deepcopy(self.built["tools"]["/usr/bin/cc"])
                return payloads, identities

            with self.subTest(selected=selected), self.assertRaises(probe.BundledExtractorError):
                self.capture(tools=tools)
        for failure in ("run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.BundledExtractorError):
                self.capture(failure)


if __name__ == "__main__":
    unittest.main()
