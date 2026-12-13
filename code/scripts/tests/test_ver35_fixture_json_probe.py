"""Three owned fixed controls preserve the original four producer premises."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_definition_coverage as builds
import ver35_fixture_json_probe as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_fixture_refusal import CASES, good
from test_ver35_linker_probe import ELF
from test_ver35_mir_refusal import good as mir_good
from test_ver35_rust_diagnostics import encode, record
from ver35_process import ToolResult

compiler = probe.compiler


def payload(case):
    return encode(mir_good() if case == probe.MIR_CASE else good(next(context for context in CASES if context[0] == case)))


class FixtureJSONDocker(FakeDocker):
    def __init__(self, failure=None, corrupt_case=None):
        super().__init__(failure)
        self.snapshots = []
        self.corrupt_case = corrupt_case

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            case = argv[argv.index("--name")+1].removeprefix(self.name + "-")
            raw = encode(record("E0433")) if case == self.corrupt_case else payload(case)
            return ToolResult(0, frame(1, stderr=raw, artifact=b""), b"")
        result = super().__call__(argv, **kwargs)
        if argv[2] == "import":
            self.snapshots.append(dict(self.staged))
        return result


class FixtureJSONProbeTests(unittest.TestCase):
    def setUp(self):
        fixture = builds.DefinitionCoverageTests()
        fixture.setUp()
        shared = {"driver": probe._identity(ELF), "runtime": {"valid": {"tools": copy.deepcopy(TOOLS)}}}
        inventory = copy.deepcopy(shared) | {"build": fixture.production_build}
        mir = copy.deepcopy(shared) | {"inventory_fixtures": inventory}
        source = copy.deepcopy(shared) | {"mir_fixtures": mir}
        self.fixed = copy.deepcopy(shared) | {"source_fixtures": source}
        self.arguments = {"toolchain": "/trusted", "metadata_pins": "/pins", "support_pins": "/support", "source_sha256": "a"*64}

    def views(self):
        source = self.fixed["source_fixtures"]
        mir = source["mir_fixtures"]
        return (self.fixed, source, mir, mir["inventory_fixtures"])

    def run_probe(self, failure=None, corrupt_case=None):
        fake = FixtureJSONDocker(failure, corrupt_case)
        with patch.object(probe.prior, "probe_extern_driver", return_value=self.fixed) as original, patch.object(
            compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))
        ), patch.object(compiler, "run_trusted_tool", fake):
            result = probe.probe_fixture_json_refusals(**self.arguments, docker="/trusted/docker")
        return result, fake, original

    def test_retained_native_and_exact_root_support_bytes_cross_three_separate_roots(self):
        # Build-only tools may be a strict superset. Runtime identities must
        # match the independently selected complete subset, never the superset.
        self.views()[-1]["build"]["tools"]["/build-only/development-input"] = {"sha256": "b"*64, "length": 7}
        result, fake, original = self.run_probe()
        original.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        self.assertEqual(len(fake.snapshots), 3)
        for snapshot, (case, sources) in zip(fake.snapshots, probe._fixtures(), strict=True):
            self.assertEqual(snapshot, dict(RUNTIME) | {"opt/rust/bin/ver35-definition-driver": ELF} | sources)
            self.assertEqual(result["refusals"][case]["code"], "E0308")
            self.assertEqual(result["refusals"][case]["scope"], "fixed-refusal-data-only")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(result["producer_origin"], "not-authenticated")
        self.assertEqual(result["source_correspondence"], "owned-fixed-fixtures")
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 3)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_modes_and_arguments_are_closed_without_compiler_or_capture_authority(self):
        for case, mode in (("source-map-json-type-error", "source-fixture-json"), ("extern-json-type-error", "extern-fixture-json")):
            self.assertEqual(compiler._profile_argv(case), ("/opt/rust/bin/ver35-definition-driver", mode))
            self.assertIn("LD_LIBRARY_PATH=", compiler._script(case))
            self.assertNotIn("RUSTC_BOOTSTRAP", compiler._script(case))
            with self.assertRaises(compiler.CompilerError):
                compiler._rustc_argv(case)
            for capture in ("definition-coverage", "mir-coverage"):
                with self.assertRaises(compiler.CompilerError):
                    compiler._script(case, capture=capture)
            valid = payload(case)
            compiler._case(case, (1, b"", valid, b""))
            for values in ((0, b"", valid, b""), (139, b"", valid, b""), (1, b"unexpected", valid, b""),
                           (1, b"", valid, b"partial artifact"), (1, b"", b"error[E0308]", b""),
                           (1, b"", encode(record("E0433", message="contains E0308")), b"")):
                with self.assertRaises(compiler.CompilerError):
                    compiler._case(case, values)
        with self.assertRaises(TypeError):
            probe.probe_fixture_json_refusals(**self.arguments, source_override=b"other")

    def test_all_four_driver_identities_and_build_source_projection_schema_are_required(self):
        original = copy.deepcopy(self.fixed)
        for index in range(4):
            self.fixed = copy.deepcopy(original)
            self.views()[index]["driver"]["sha256"] = "b"*64
            with self.subTest(view=index), self.assertRaises(probe.FixtureJSONProbeError):
                self.run_probe()
        for field in ("source", "projection", "schema", "kind", "missing"):
            self.fixed = copy.deepcopy(original)
            built = self.views()[-1]["build"]
            if field == "source":
                built["source"]["sha256"] = "b"*64
            elif field == "projection":
                built["cases"]["trusted-definition-driver-build"]["native_projection"]["length"] = 1
            elif field == "schema":
                built["schema"] = "other"
            elif field == "kind":
                built["driver_kind"] = "other"
            else:
                self.fixed = {}
            with self.subTest(field=field), self.assertRaises(probe.FixtureJSONProbeError):
                self.run_probe()

    def test_each_original_runtime_catalog_and_build_selected_tools_must_match(self):
        for view in self.views():
            saved = view["runtime"]["valid"]["tools"]
            view["runtime"]["valid"]["tools"] = {}
            with self.assertRaises(probe.FixtureJSONProbeError):
                self.run_probe()
            view["runtime"]["valid"]["tools"] = saved
        self.views()[-1]["build"]["tools"] = {}
        with self.assertRaises(probe.FixtureJSONProbeError):
            self.run_probe()

    def test_each_root_and_lifecycle_refusal_retains_teardown_and_private_errors(self):
        for case, _ in probe._fixtures():
            with self.subTest(case=case), self.assertRaises(probe.FixtureJSONProbeError) as error:
                self.run_probe(corrupt_case=case)
            self.assertNotIn("/input", str(error.exception))
        for failure in ("run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.FixtureJSONProbeError):
                self.run_probe(failure)
        with patch.object(probe.prior, "probe_extern_driver", side_effect=probe.prior.ExternProbeError("fixed")), self.assertRaises(
            probe.FixtureJSONProbeError
        ):
            probe.probe_fixture_json_refusals(**self.arguments)

    def test_owned_application_rechecks_bounded_stderr_independently_of_transport(self):
        original = probe.refusal.require_fixture_type_error
        calls = []

        def recheck(raw, *, case):
            calls.append(case)
            if len(calls) == 2:
                raise probe.refusal.FixtureRefusalError("fixed")
            return original(raw, case=case)

        with patch.object(probe.refusal, "require_fixture_type_error", side_effect=recheck), self.assertRaises(probe.FixtureJSONProbeError):
            self.run_probe()
        self.assertEqual(calls, ["source-map-json-type-error"]*2)


if __name__ == "__main__":
    unittest.main()
