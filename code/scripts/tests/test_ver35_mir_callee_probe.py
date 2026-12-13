"""Structural identities and source witnesses retain independent obligations."""

from __future__ import annotations

import base64
import copy
import dataclasses
import importlib.util
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_definition_coverage as builds
import ver35_mir_callee_probe as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_linker_probe import ELF
from test_ver35_mir_callees import fixture as catalog_fixture
from test_ver35_mir_projection import encode
from test_ver35_mir_refusal import good
from test_ver35_rust_diagnostics import encode as diagnostic
from ver35_process import ToolResult

compiler = probe.compiler


def fixture():
    value = catalog_fixture()
    value["mir"]["bodies"][0]["blocks"][7]["callee"] = {"kind": "function-pointer", "instance": "not-resolved"}
    return value


class CalleeDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            case = argv[argv.index("--name")+1].removeprefix(self.name+"-mir-callees-")
            if case == "valid":
                packet = fixture()
                if self.failure == "packet":
                    packet["definitions"] = []
                values = (0, b"", b"", encode(packet))
            elif case == "type-error":
                row = good()
                if self.failure == "span":
                    row["spans"][0]["file_name"] = "/input/other.rs"
                values = (1, b"", diagnostic(row), b"")
            else:
                budget = case == "definition-budget"
                values = (6 if budget else 5, b"", b"ver35 definition budget exceeded\n" if budget
                          else b"ver35 MIR projection unsupported\n", b"")
            return ToolResult(0, frame(*values), b"")
        value = super().__call__(argv, **kwargs)
        if argv[2] == "import":
            self.snapshots.append(dict(self.staged))
        return value


class MirCalleeProbeTests(unittest.TestCase):
    def setUp(self):
        build = builds.DefinitionCoverageTests()
        build.setUp()
        self.arguments = build.arguments
        catalog = {"tools": copy.deepcopy(TOOLS)}
        inventory = {"build": build.production_build, "driver": probe._identity(ELF), "runtime": {"valid": copy.deepcopy(catalog)}}
        legacy = {"driver": probe._identity(ELF), "inventory_fixtures": inventory, "runtime": {"valid": copy.deepcopy(catalog)}}
        legacy["runtime"]["valid"]["cases"] = {"typed-mir-valid": compiler._case("typed-mir-valid", (0, b"", b"", encode(fixture()["mir"])))}
        self.reference = {"driver": probe._identity(ELF), "legacy_mir": legacy, "runtime": copy.deepcopy(catalog)}

    def run_probe(self, failure=None):
        fake = CalleeDocker(failure)
        with patch.object(probe.prior, "probe_mir_json_refusal", return_value=self.reference) as owned, patch.object(
            compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))
        ), patch.object(compiler, "run_trusted_tool", fake):
            result = probe.probe_mir_callees(**self.arguments, docker="/trusted/docker")
        return result, fake, owned

    def test_fresh_parent_then_four_closed_separate_roots_keep_unknowns_and_cleanup(self):
        result, fake, owned = self.run_probe()
        owned.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        self.assertEqual(len(fake.snapshots), 4)
        for snapshot, source in zip(fake.snapshots, probe.FIXTURES.values(), strict=True):
            self.assertEqual(snapshot["input/mir-fixture.rs"], source)
            self.assertEqual(snapshot["opt/rust/bin/ver35-definition-driver"], ELF)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])
        self.assertEqual(result["projection"]["external_definition_count"], 2)
        self.assertEqual(result["projection"]["unresolved_function_pointers"], 1)
        self.assertEqual(result["projection"]["instance_resolution"], "not-resolved")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(result["refusal"]["case"], "mir-callees-type-error")

    def test_closed_profiles_cannot_be_direct_compiler_or_previous_capture_modes(self):
        for case in compiler.MIR_CALLEE_RUNS:
            self.assertEqual(compiler._profile_argv(case), ("/opt/rust/bin/ver35-definition-driver", "mir-callees-fixture"))
            self.assertIn("LD_LIBRARY_PATH=", compiler._script(case))
            with self.assertRaises(compiler.CompilerError):
                compiler._rustc_argv(case)
            for selector in ("definition-coverage", "mir-coverage", "fixture-coverage", "resolver-coverage"):
                with self.assertRaises(compiler.CompilerError):
                    compiler._script(case, capture=selector)
        with self.assertRaises(TypeError):
            probe.probe_mir_callees(**self.arguments, source_override=b"other")

    def test_status_output_artifact_and_fixed_diagnostic_are_independent(self):
        valid = {"valid": (0, b"", b"", encode(fixture())), "unsupported": (5, b"", b"ver35 MIR projection unsupported\n", b""),
                 "definition-budget": (6, b"", b"ver35 definition budget exceeded\n", b""), "type-error": (1, b"", diagnostic(good()), b"")}
        for name, values in valid.items():
            case = "mir-callees-"+name
            compiler._case(case, values)
            for slot, changed in ((0, 139), (1, b"unexpected"), (2, b"unrelated"), (3, b"unrelated")):
                wrong = list(values)
                wrong[slot] = changed
                with self.subTest(case=case, slot=slot), self.assertRaises(compiler.CompilerError):
                    compiler._case(case, wrong)
        with self.assertRaises(compiler.CompilerError):
            compiler._case("mir-callees-type-error", (True, b"", diagnostic(good()), b""))

    def test_all_three_native_ids_source_schema_projection_and_streams_are_bound(self):
        original = copy.deepcopy(self.reference)
        for mode in ("outer", "mir", "inventory", "source", "schema", "projection", "stream", "missing"):
            self.reference = copy.deepcopy(original)
            legacy = self.reference["legacy_mir"]
            inventory = legacy["inventory_fixtures"]
            built = inventory["build"]
            if mode in ("outer", "mir", "inventory"):
                row = self.reference if mode == "outer" else legacy if mode == "mir" else inventory
                row["driver"]["sha256"] = "b"*64
            elif mode == "source":
                built["source"]["sha256"] = "b"*64
            elif mode == "schema":
                built["schema"] = "other"
            elif mode == "projection":
                built["cases"]["trusted-definition-driver-build"]["native_projection"]["length"] = 1
            elif mode == "stream":
                built["cases"]["trusted-definition-driver-build"]["streams"]["artifact"]["sha256"] = "b"*64
            else:
                del legacy["runtime"]
            with self.subTest(mode=mode), self.assertRaises(probe.MirCalleeProbeError):
                self.run_probe()

    def test_original_three_catalogs_new_packet_and_embedded_mir_are_rechecked(self):
        original = copy.deepcopy(self.reference)
        for mode in ("json", "mir", "inventory", "snapshot"):
            self.reference = copy.deepcopy(original)
            legacy = self.reference["legacy_mir"]
            if mode == "snapshot":
                packet = copy.deepcopy(fixture()["mir"])
                packet["bodies"][0]["blocks"][0]["statement_count"] += 1
                legacy["runtime"]["valid"]["cases"]["typed-mir-valid"] = compiler._case("typed-mir-valid", (0, b"", b"", encode(packet)))
            else:
                row = self.reference if mode == "json" else legacy if mode == "mir" else legacy["inventory_fixtures"]
                selected = row["runtime"] if mode == "json" else row["runtime"]["valid"]
                selected["tools"] = {}
            with self.subTest(mode=mode), self.assertRaises(probe.MirCalleeProbeError):
                self.run_probe()
        self.reference = original
        for failure in ("packet", "span", "run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.MirCalleeProbeError):
                self.run_probe(failure)
        with patch.object(probe.prior, "probe_mir_json_refusal", side_effect=probe.prior.MirJSONProbeError("private")), self.assertRaises(probe.MirCalleeProbeError):
            probe.probe_mir_callees(**self.arguments)

    def test_independent_receivers_recheck_transport_admitted_streams(self):
        result, _, _ = self.run_probe()
        for kind in ("empty", "invalid", "diagnostic"):
            selected = copy.deepcopy(result["runtime"])
            if kind == "diagnostic":
                row = good()
                row["spans"][0]["file_name"] = "/input/other.rs"
                payload = diagnostic(row)
                name, stream = "type-error", "stderr"
            else:
                packet = fixture()
                if kind == "empty":
                    packet["definitions"] = []
                    packet["mir"]["external_crates"] = []
                    for body in packet["mir"]["bodies"]:
                        for block in body["blocks"]:
                            if block["callee"] is not None:
                                block["callee"] = {"kind": "function-pointer", "instance": "not-resolved"}
                else:
                    packet["definitions"][0]["stable_crate_id"] = "0"*16
                payload = encode(packet)
                name, stream = "valid", "artifact"
            selected[name]["cases"]["mir-callees-"+name]["streams"][stream] = probe._identity(payload) | {
                "base64": base64.b64encode(payload).decode("ascii")}
            with patch.object(probe.prior, "probe_mir_json_refusal", return_value=self.reference), patch.object(
                compiler, "_compiler_session", side_effect=lambda _t, _a, cases, selected=selected, **_k: selected[cases[0].removeprefix("mir-callees-")]
            ), self.subTest(kind=kind), self.assertRaises(probe.MirCalleeProbeError):
                probe.probe_mir_callees(**self.arguments)

    def test_pure_source_wrapper_import_never_acquires_host_authority(self):
        name = "ver35_callee_refusal_pure_test"
        spec = importlib.util.spec_from_file_location(name, probe.refusal.__file__)
        module = importlib.util.module_from_spec(spec)
        sys.modules[name] = module
        self.addCleanup(sys.modules.pop, name, None)
        payload = diagnostic(good())
        with patch("builtins.open", side_effect=AssertionError("no file")), patch(
            "pathlib.Path.resolve", side_effect=AssertionError("no resolution")
        ), patch("os.open", side_effect=AssertionError("no file")), patch("subprocess.Popen", side_effect=AssertionError("no process")):
            spec.loader.exec_module(module)
            self.assertEqual(module.require_callee_type_error(payload).describe()["eligibility"], "not-evaluated")

    def test_source_wrapper_is_distinct_frozen_private_data_and_keeps_old_contract(self):
        payload = diagnostic(good())
        value = probe.refusal.require_callee_type_error(payload)
        self.assertEqual(value.describe()["schema"], "ver35-fixed-callee-source-refusal-data-v1")
        self.assertEqual(value.describe()["producer_origin"], "not-authenticated")
        self.assertEqual(value.describe()["source_predicate"], "ver35-fixed-mir-refusal-data-v1")
        with self.assertRaises(dataclasses.FrozenInstanceError):
            value.start = 0
        self.assertEqual(probe.prior.refusal.require_mir_type_error(payload).describe()["case"], "typed-mir-json-type-error")
        with self.assertRaises(probe.refusal.CalleeRefusalError) as error:
            probe.refusal.require_callee_type_error(b"private marker")
        self.assertNotIn("private marker", str(error.exception))


if __name__ == "__main__":
    unittest.main()
