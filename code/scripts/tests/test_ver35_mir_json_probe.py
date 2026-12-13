"""Owned native MIR JSON control uses fixed data, never a report override."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_definition_coverage as builds
import ver35_mir_json_probe as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_linker_probe import ELF
from test_ver35_mir_refusal import good
from test_ver35_rust_diagnostics import encode, record
from ver35_process import ToolResult

compiler = probe.compiler


class MirJSONDocker(FakeDocker):
    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            payload = encode(record("E0433")) if self.failure == "root" else encode(good())
            return ToolResult(0, frame(1, stderr=payload, artifact=b""), b"")
        return super().__call__(argv, **kwargs)


class MirJSONProbeTests(unittest.TestCase):
    def setUp(self):
        fixture = builds.DefinitionCoverageTests()
        fixture.setUp()
        built = fixture.production_build
        inventory = {"build": built, "driver": probe._identity(ELF), "runtime": {"valid": {"tools": copy.deepcopy(TOOLS)}}}
        self.fixed = {"inventory_fixtures": inventory, "driver": probe._identity(ELF),
                      "runtime": {"valid": {"tools": copy.deepcopy(TOOLS)}}}
        self.arguments = {"toolchain": "/trusted", "metadata_pins": "/pins", "support_pins": "/support", "source_sha256": "a"*64}

    def run_probe(self, failure=None):
        fake = MirJSONDocker(failure)
        with patch.object(probe.prior, "probe_typed_mir", return_value=self.fixed), patch.object(
            compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))
        ), patch.object(compiler, "run_trusted_tool", fake):
            result = probe.probe_mir_json_refusal(**self.arguments, docker="/trusted/docker")
        return result, fake

    def test_owned_native_and_exact_fixed_source_cross_one_separate_runtime(self):
        result, fake = self.run_probe()
        self.assertEqual(fake.staged["opt/rust/bin/ver35-definition-driver"], ELF)
        self.assertEqual(fake.staged["input/mir-fixture.rs"], probe.refusal.SOURCE)
        self.assertEqual(result["refusal"]["code"], "E0308")
        self.assertEqual(result["refusal"]["scope"], "fixed-refusal-data-only")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(result["source_correspondence"], "owned-fixed-fixture")
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 1)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_runtime_mode_is_closed_json_and_not_a_compiler_or_coverage_profile(self):
        self.assertEqual(compiler._profile_argv(probe.CASE), ("/opt/rust/bin/ver35-definition-driver", "mir-fixture-json"))
        self.assertIn("LD_LIBRARY_PATH=", compiler._script(probe.CASE))
        self.assertNotIn("RUSTC_BOOTSTRAP", compiler._script(probe.CASE))
        with self.assertRaises(compiler.CompilerError):
            compiler._rustc_argv(probe.CASE)
        with self.assertRaises(compiler.CompilerError):
            compiler._script(probe.CASE, capture="definition-coverage")
        self.assertEqual(probe.refusal.SOURCE, compiler.FIXTURES["type-error"])
        with self.assertRaises(TypeError):
            probe.probe_mir_json_refusal(**self.arguments, source_override=b"other")

    def test_exit_output_and_structured_root_span_are_separate_obligations(self):
        valid = encode(good())
        compiler._case(probe.CASE, (1, b"", valid, b""))
        for values in ((0, b"", valid, b""), (139, b"", valid, b""), (1, b"unexpected", valid, b""),
                       (1, b"", valid, b"partial artifact"), (1, b"", b"error[E0308]: rendered text", b""),
                       (1, b"", encode(record("E0433", message="contains E0308")), b"")):
            with self.subTest(status=values[0]), self.assertRaises(compiler.CompilerError):
                compiler._case(probe.CASE, values)

    def test_owned_build_source_driver_and_projection_must_all_match(self):
        original = copy.deepcopy(self.fixed)
        for mode in ("source", "driver", "inventory-driver", "projection", "schema", "missing"):
            self.fixed = copy.deepcopy(original)
            if mode == "source":
                self.fixed["inventory_fixtures"]["build"]["source"]["sha256"] = "b"*64
            elif mode == "driver":
                self.fixed["driver"]["sha256"] = "b"*64
            elif mode == "inventory-driver":
                self.fixed["inventory_fixtures"]["driver"]["sha256"] = "b"*64
            elif mode == "projection":
                self.fixed["inventory_fixtures"]["build"]["cases"]["trusted-definition-driver-build"]["native_projection"]["length"] = 1
            elif mode == "schema":
                self.fixed["inventory_fixtures"]["build"]["schema"] = "other"
            else:
                self.fixed = {}
            with self.subTest(mode=mode), self.assertRaises(probe.MirJSONProbeError):
                self.run_probe()

    def test_each_original_and_new_runtime_catalog_must_correspond(self):
        for root in ("inventory", "mir"):
            selected = self.fixed["inventory_fixtures"] if root == "inventory" else self.fixed
            saved = selected["runtime"]["valid"]["tools"]
            selected["runtime"]["valid"]["tools"] = {}
            with self.subTest(root=root), self.assertRaises(probe.MirJSONProbeError):
                self.run_probe()
            selected["runtime"]["valid"]["tools"] = saved

    def test_root_transport_tool_and_teardown_refusals_never_gain_authority(self):
        for failure in ("root", "run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.MirJSONProbeError):
                self.run_probe(failure)
        with patch.object(probe.prior, "probe_typed_mir", side_effect=probe.prior.MirDriverError("fixed")), self.assertRaises(probe.MirJSONProbeError):
            probe.probe_mir_json_refusal(**self.arguments)


if __name__ == "__main__":
    unittest.main()
