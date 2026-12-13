"""Instrumented builds are separate artifacts, never production receipts."""

import hashlib
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_driver_build as fixtures
import ver35_driver_build as builder

CASE = "trusted-definition-coverage-build"


class CoverageBuildTests(unittest.TestCase):
    def setUp(self):
        self.base = fixtures.DriverTests("test_admitted_source_and_metadata_are_reserved_staged_and_bound")
        self.base.setUp()
        self.addCleanup(self.base.doCleanups)
        self.arguments = self.base.arguments

    def build(self, failure=None, *, coverage=True):
        fake = fixtures.DriverDocker(failure)
        with patch.object(builder, "DEFINITION_SOURCE", self.base.source), patch.object(builder.compiler, "run_trusted_tool", fake), patch.object(
            builder.linker, "_linker_tools_bundle", return_value=({"usr/bin/cc": b"inert trusted tool", builder.LLVM_TARGET: b"inert trusted LLVM"}, {})
        ):
            entry = builder.build_definition_coverage_driver if coverage else builder.build_definition_driver
            result = entry(**self.arguments, docker="/trusted/docker")
        return result, fake

    def test_distinct_build_schema_and_artifact_keep_measurement_and_production_unbound(self):
        result, fake = self.build()
        self.assertEqual(result["schema"], "ver35-definition-coverage-driver-build-v1")
        self.assertEqual(result["driver_kind"], "instrumented-local-definition-extractor")
        self.assertEqual(result["instrumentation_request"], "rust-llvm-line-only-v1")
        self.assertEqual(result["coverage_mapping"], "not-inspected")
        self.assertEqual(result["measurement_status"], "not-measured")
        self.assertEqual(result["production_artifact_relation"], "distinct-build-profile")
        self.assertEqual(result["build_receipt"], "not-authenticated")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(set(result["cases"]), {CASE})
        self.assertEqual(fake.staged["input/definition-driver.rs"], self.base.source.read_bytes())
        self.assertEqual(result["source"]["sha256"], self.arguments["source_sha256"])
        self.assertEqual(result["cases"][CASE]["native_projection"]["sha256"], hashlib.sha256(fixtures.ELF).hexdigest())
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 1)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])
        for profile in ("fixed", "definitions"):
            self.assertNotIn("instrumentation_request", builder._states(profile))

    def test_only_fixed_instrumentation_strip_and_output_policy_differ_from_production(self):
        production = builder.compiler._rustc_argv("trusted-definition-driver-build")
        instrumented = builder.compiler._rustc_argv(CASE)
        normalized = list(instrumented)
        index = normalized.index("instrument-coverage")
        self.assertEqual(normalized[index-1], "-C")
        del normalized[index-1:index+1]
        normalized[normalized.index("strip=none")] = "strip=symbols"
        self.assertEqual(normalized[-1], "/out/definition-driver.coverage")
        normalized[-1] = "/out/definition-driver"
        self.assertEqual(tuple(normalized), production)
        script = builder.compiler._script(CASE)
        self.assertIn("/usr/bin/env RUSTC_BOOTSTRAP=1", script)
        self.assertIn("instrument-coverage", script)
        self.assertNotIn("LLVM_PROFILE_FILE", script)
        self.assertNotIn("RUSTFLAGS", script)
        self.assertEqual(builder.compiler._frame_limits(CASE), (12*1024*1024, 8*1024*1024))
        self.assertNotIn("instrument-coverage", builder.compiler._script("trusted-definition-driver-build"))
        self.assertNotIn("RUSTC_BOOTSTRAP", builder.compiler._script("definition-driver-valid"))
        with self.assertRaises(TypeError):
            builder.build_definition_coverage_driver(**self.arguments, source_override=b"other")
        with self.assertRaises(builder.DriverError):
            builder._profile("unowned-profile")

    def test_original_production_entry_keeps_its_role_schema_and_noninstrumented_policy(self):
        result, fake = self.build(coverage=False)
        self.assertEqual(result["schema"], "ver35-definition-driver-build-v1")
        self.assertEqual(result["driver_kind"], "typed-local-definition-extractor")
        self.assertEqual(set(result["cases"]), {"trusted-definition-driver-build"})
        self.assertNotIn("instrumentation_request", result)
        self.assertEqual(fake.staged["input/definition-driver.rs"], self.base.source.read_bytes())

    def test_source_pin_refuses_before_tools_and_retained_source_survives_path_replacement(self):
        with patch.object(builder.compiler, "_compiler_session", side_effect=AssertionError("before tools")), self.assertRaises(builder.DriverError):
            builder.build_definition_coverage_driver(**(self.arguments | {"source_sha256": "0"*64}))
        original = builder.compiler._compiler_session
        source = self.base.source.read_bytes()
        def replaced(*args, **kwargs):
            self.base.source.write_bytes(b"inert later source replacement")
            return original(*args, **kwargs)
        with patch.object(builder.compiler, "_compiler_session", side_effect=replaced):
            _, fake = self.build()
        self.assertEqual(fake.staged["input/definition-driver.rs"], source)

    def test_native_transport_tool_and_scoped_cleanup_failures_are_not_measurements(self):
        for failure in ("native-status", "native-format", "run", "framing", "export-status", "remaining", "identity", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(builder.DriverError):
                self.build(failure)


if __name__ == "__main__":
    unittest.main()
