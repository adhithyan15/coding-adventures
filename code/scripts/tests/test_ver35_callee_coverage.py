"""Every fixed loader input, including the denied file, belongs to its peer."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_resolver_coverage as earlier
import ver35_callee_coverage as coverage
from test_ver35_compiler_probe import FakeDocker
from test_ver35_definition_coverage import INSTRUMENTED, OPAQUE, instrumented_frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_linker_probe import ELF
from test_ver35_mir_callees import fixture as callee_fixture
from test_ver35_mir_projection import encode as packet
from test_ver35_mir_refusal import good as mir_good
from test_ver35_rust_diagnostics import encode
from ver35_process import ToolResult

compiler = coverage.compiler


def ordinary(case):
    if case == "mir-callees-valid":
        return (0, b"", b"", packet(callee_fixture()))
    if case == "mir-callees-unsupported":
        return (5, b"", b"ver35 MIR projection unsupported\n", b"")
    if case == "mir-callees-definition-budget":
        return (6, b"", b"ver35 definition budget exceeded\n", b"")
    if case == "mir-callees-type-error":
        return (1, b"", encode(mir_good()), b"")
    return earlier.ordinary(case)


class CalleeCoverageDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            case = argv[argv.index("--name")+1].removeprefix(self.name+"-")
            values = ordinary(case)
            if self.failure == "output-drift" and case == "loader-type-error":
                values = (1, b"", b"different but classified loader error", b"inert bounded journal")
            raw = b"" if self.failure == "missing-profile" else OPAQUE
            return ToolResult(0, instrumented_frame(values, raw), b"")
        result = super().__call__(argv, **kwargs)
        if argv[2] == "import":
            self.snapshots.append(dict(self.staged))
        return result


class CalleeCoverageTests(unittest.TestCase):
    def setUp(self):
        old = earlier.ResolverCoverageTests()
        old.setUp()
        self.built = old.built
        self.reference = {"schema": "ver35-resolver-callee-probe-v1", "resolver_fixtures": old.reference,
                          "driver": coverage._identity(ELF), "runtime": {}, "fixtures": {}}
        for name, raw in coverage.production.callee.FIXTURES.items():
            self.reference["fixtures"][name] = coverage._identity(raw)
            self.reference["runtime"][name] = self.session("mir-callees-"+name)
        self.arguments = dict(old.arguments)

    def session(self, case):
        return {"tools": copy.deepcopy(TOOLS), "cases": {case: compiler._case(case, ordinary(case))},
                "invocations": {case: list(compiler._profile_argv(case))}}

    def run_probe(self, failure=None):
        fake = CalleeCoverageDocker(failure)
        with patch.object(coverage.production, "probe_resolver_callees", return_value=self.reference), patch.object(
            coverage.builder, "build_definition_coverage_driver", return_value=self.built
        ), patch.object(compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))), patch.object(
            compiler, "run_trusted_tool", fake
        ):
            result = coverage.probe_callee_coverage(**self.arguments, docker="/trusted/docker")
        return result, fake

    def test_all_forty_two_exact_inputs_and_native_bytes_match_their_ordinary_peers(self):
        result, fake = self.run_probe()
        plans = coverage._plans(self.reference)
        self.assertEqual(len(plans), 42)
        self.assertEqual(set(result["runtime"]), compiler.CALLEE_COVERAGE_RUNS)
        self.assertEqual(len(fake.snapshots), 42)
        for snapshot, (case, sources, expected, identities) in zip(fake.snapshots, plans, strict=True):
            self.assertEqual(snapshot, dict(RUNTIME) | {"opt/rust/bin/ver35-definition-driver": INSTRUMENTED} | sources)
            self.assertEqual(coverage._identities(sources), identities)
            self.assertEqual(result["runtime"][case]["cases"], expected["cases"])
            self.assertEqual(result["runtime"][case]["schema"], "ver35-instrumented-callee-session-v1")
            self.assertEqual(result["runtime"][case]["capture_mode"], "callee-coverage")
            if case.startswith("loader-"):
                self.assertEqual(set(sources), {"input/source-fixture.rs", "input/source_module.rs", "input/ver35-denied.rs"})
                self.assertEqual(sources["input/ver35-denied.rs"], coverage.base.loader_probe.DENIED)
        self.assertEqual(result["measurement_status"], "not-measured")
        self.assertEqual(result["profile_format"], "not-validated")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_closed_selector_preserves_all_prior_case_sets_and_rejects_installed_or_build(self):
        self.assertEqual(tuple(map(len, (compiler.COVERAGE_RUNS, compiler.MIR_COVERAGE_RUNS,
                                       compiler.FIXTURE_COVERAGE_RUNS, compiler.RESOLVER_COVERAGE_RUNS, compiler.CALLEE_COVERAGE_RUNS))), (4, 9, 19, 38, 42))
        for case in compiler.PROFILES:
            if case in compiler.CALLEE_COVERAGE_RUNS:
                self.assertEqual(compiler._script(case, capture="callee-coverage").count("LLVM_PROFILE_FILE=/out/native.profraw"), 1)
            else:
                with self.assertRaises(compiler.CompilerError):
                    compiler._script(case, capture="callee-coverage")
        for profiles in (("module-installed",), ("trusted-definition-coverage-build",), (),
                         ("loader-valid", "loader-valid"), ("module-valid", "installed-validator")):
            with patch.object(compiler, "run_trusted_tool", side_effect=AssertionError("before host")), self.assertRaises(compiler.CompilerError):
                compiler._compiler_session("/trusted", lambda *_: self.fail("before bundle"), profiles,
                                           capture="callee-coverage", docker="/trusted/docker")
        with self.assertRaises(TypeError):
            coverage.probe_callee_coverage(**self.arguments, source_override=b"other")

    def test_every_fixed_root_support_identity_and_complete_case_set_is_checked_before_runtime(self):
        original = coverage._plans(self.reference)
        for index, (_, sources, _, _) in enumerate(original):
            for path in sources:
                plans = copy.deepcopy(original)
                plans[index][3][path]["sha256"] = "b"*64
                with self.subTest(case=original[index][0], path=path), patch.object(coverage, "_plans", return_value=plans), patch.object(
                    compiler, "_compiler_session", side_effect=AssertionError("before runtime")
                ), self.assertRaises(coverage.CalleeCoverageError):
                    self.run_probe()
        with patch.object(coverage, "_plans", return_value=()), self.assertRaises(coverage.CalleeCoverageError):
            self.run_probe()

    def test_loader_module_and_existing_denied_file_descriptors_cannot_drift(self):
        loader = coverage._views(self.reference)[5]
        for field in ("module", "synthetic_denied_file"):
            saved = loader[field]
            loader[field] = coverage._identity(b"other")
            with self.assertRaisesRegex(coverage.CalleeCoverageError, "fixed source identities"):
                self.run_probe()
            loader[field] = saved
        source = coverage._views(self.reference)[7]
        saved = source["fixtures"]["valid"]
        source["fixtures"]["valid"] = {"/input/../private-marker": coverage._identity(b"other")}
        with self.assertRaises(coverage.CalleeCoverageError) as error:
            self.run_probe()
        self.assertNotIn("private-marker", str(error.exception))
        source["fixtures"]["valid"] = saved

    def test_all_ten_production_ids_build_fields_source_and_native_roles_must_match(self):
        original = copy.deepcopy(self.reference)
        for index in range(10):
            self.reference = copy.deepcopy(original)
            coverage._views(self.reference)[index]["driver"]["sha256"] = "b"*64
            with self.subTest(index=index), self.assertRaises(coverage.CalleeCoverageError):
                self.run_probe()
        self.reference = copy.deepcopy(original)
        original_built = copy.deepcopy(self.built)
        for key in ("schema", "source", "metadata", "support", "tools", "llvm_linker_input", "cases"):
            self.built = copy.deepcopy(original_built)
            self.built[key] = {} if type(self.built[key]) is dict else "other"
            with self.subTest(key=key), self.assertRaises(coverage.CalleeCoverageError):
                self.run_probe()
        self.built = copy.deepcopy(original_built)
        self.built["cases"]["trusted-definition-coverage-build"] = copy.deepcopy(
            coverage._views(self.reference)[-1]["build"]["cases"]["trusted-definition-driver-build"]
        )
        with self.assertRaises(coverage.CalleeCoverageError):
            self.run_probe()
        self.built = copy.deepcopy(original_built)
        self.arguments["source_sha256"] = "b"*64
        with self.assertRaises(coverage.CalleeCoverageError):
            self.run_probe()
        self.arguments["source_sha256"] = "a"*64
        self.reference["schema"] = "other"
        with self.assertRaises(coverage.CalleeCoverageError):
            self.run_probe()

    def test_peer_catalog_invocation_and_ordinary_output_differences_refuse(self):
        peer = coverage._views(self.reference)[3]["runtime"]["valid"]
        for key in ("tools", "invocations", "cases"):
            saved = peer[key]
            peer[key] = {}
            with self.subTest(key=key), self.assertRaises(coverage.CalleeCoverageError):
                self.run_probe()
            peer[key] = saved
        with self.assertRaises(coverage.CalleeCoverageError):
            self.run_probe("output-drift")

    def test_profile_transport_original_tool_and_teardown_refusals_never_measure(self):
        for failure in ("missing-profile", "framing", "export-status", "run", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(coverage.CalleeCoverageError):
                self.run_probe(failure)
        with patch.object(coverage.production, "probe_resolver_callees", side_effect=coverage.production.ResolverCalleeError("fixed")), self.assertRaises(
            coverage.CalleeCoverageError
        ):
            coverage.probe_callee_coverage(**self.arguments)
        with patch.object(coverage.production, "probe_resolver_callees", return_value=self.reference), patch.object(
            coverage.builder, "build_definition_coverage_driver", side_effect=coverage.builder.DriverError("fixed")
        ), self.assertRaises(coverage.CalleeCoverageError):
            coverage.probe_callee_coverage(**self.arguments)


if __name__ == "__main__":
    unittest.main()
