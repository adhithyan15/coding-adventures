"""Every fixed loader input, including the denied file, belongs to its peer."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_fixture_coverage as earlier
import ver35_resolver_coverage as coverage
from test_ver35_compiler_probe import FakeDocker
from test_ver35_definition_coverage import INSTRUMENTED, OPAQUE, instrumented_frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_linker_probe import ELF
from test_ver35_resolver_refusal import CASES, good
from test_ver35_rust_diagnostics import encode
from ver35_process import ToolResult

compiler = coverage.compiler


def ordinary(case):
    if case in compiler.FIXTURE_COVERAGE_RUNS:
        return earlier.ordinary(case)
    if case == "loader-source-budget":
        return (11, b"", b"ver35 source loader refused\n", b"")
    if case in compiler.LOADER_RUNS:
        return (0, b"", b"", b"inert bounded journal") if case == "loader-valid" else (
            1, b"", b"harmless fixed loader error", b"inert bounded journal")
    family = "use" if case in compiler.USE_RUNS else "module"
    if case == family+"-unsupported" or case == family+"-budget":
        budget = case.endswith("budget")
        return ((12 if family == "use" else 14)+int(budget), b"",
                f"ver35 {family} projection {'budget exceeded' if budget else 'unsupported'}\n".encode(), b"")
    if case == family+"-type-error":
        return (1, b"", encode(good(CASES[0 if family == "use" else 1])), b"")
    # Pure transport packets stand in for the independently tested original
    # producer in this mocked owning-composer fixture, never a live receipt.
    return (0, b"", b"", b"inert bounded resolver data")


class ResolverCoverageDocker(FakeDocker):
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


class ResolverCoverageTests(unittest.TestCase):
    def setUp(self):
        fixture = earlier.FixtureCoverageTests()
        fixture.setUp()
        self.built = fixture.built
        old = fixture.reference
        shared = {"driver": coverage._identity(ELF), "fixtures": {}, "runtime": {}}
        loader = copy.deepcopy(shared) | {"premises": old["legacy_extern"], "module": coverage._identity(coverage.loader_probe.MODULE),
                                         "synthetic_denied_file": coverage._identity(coverage.loader_probe.DENIED)}
        uses = copy.deepcopy(shared) | {"premises": loader}
        modules = copy.deepcopy(shared) | {"premises": uses}
        for prefix, fixtures, view in (("loader-", coverage.loader_probe.FIXTURES, loader),
                                       ("use-", coverage.use_probe.FIXTURES, uses), ("module-", coverage.module_probe.FIXTURES, modules)):
            for name, raw in fixtures.items():
                view["fixtures"][name] = coverage._identity(raw)
                view["runtime"][name] = self.session(prefix+name)
        primary = {"schema": "ver35-resolver-json-probe-v1", "driver": coverage._identity(ELF), "legacy_modules": modules,
                   "refusals": {case: {} for case, *_ in CASES}}
        self.reference = {"schema": "ver35-resolver-fixture-json-probe-v1", "resolver": primary, "driver": coverage._identity(ELF),
                          "runtime": old["runtime"], "refusals": old["refusals"]}
        self.arguments = dict(fixture.arguments)

    def session(self, case):
        return {"tools": copy.deepcopy(TOOLS), "cases": {case: compiler._case(case, ordinary(case))},
                "invocations": {case: list(compiler._profile_argv(case))}}

    def run_probe(self, failure=None):
        fake = ResolverCoverageDocker(failure)
        with patch.object(coverage.production, "probe_resolver_fixture_json", return_value=self.reference), patch.object(
            coverage.builder, "build_definition_coverage_driver", return_value=self.built
        ), patch.object(compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))), patch.object(
            compiler, "run_trusted_tool", fake
        ):
            result = coverage.probe_resolver_coverage(**self.arguments, docker="/trusted/docker")
        return result, fake

    def test_all_thirty_eight_exact_inputs_and_native_bytes_match_their_ordinary_peers(self):
        result, fake = self.run_probe()
        plans = coverage._plans(self.reference)
        self.assertEqual(len(plans), 38)
        self.assertEqual(set(result["runtime"]), compiler.RESOLVER_COVERAGE_RUNS)
        self.assertEqual(len(fake.snapshots), 38)
        for snapshot, (case, sources, expected, identities) in zip(fake.snapshots, plans, strict=True):
            self.assertEqual(snapshot, dict(RUNTIME) | {"opt/rust/bin/ver35-definition-driver": INSTRUMENTED} | sources)
            self.assertEqual(coverage.base._identities(sources), identities)
            self.assertEqual(result["runtime"][case]["cases"], expected["cases"])
            self.assertEqual(result["runtime"][case]["schema"], "ver35-instrumented-resolver-session-v1")
            self.assertEqual(result["runtime"][case]["capture_mode"], "resolver-coverage")
            if case.startswith("loader-"):
                self.assertEqual(set(sources), {"input/source-fixture.rs", "input/source_module.rs", "input/ver35-denied.rs"})
                self.assertEqual(sources["input/ver35-denied.rs"], coverage.loader_probe.DENIED)
        self.assertEqual(result["measurement_status"], "not-measured")
        self.assertEqual(result["profile_format"], "not-validated")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_closed_selector_preserves_four_nine_nineteen_and_rejects_installed_or_build(self):
        self.assertEqual(tuple(map(len, (compiler.COVERAGE_RUNS, compiler.MIR_COVERAGE_RUNS,
                                       compiler.FIXTURE_COVERAGE_RUNS, compiler.RESOLVER_COVERAGE_RUNS))), (4, 9, 19, 38))
        for case in compiler.PROFILES:
            if case in compiler.RESOLVER_COVERAGE_RUNS:
                self.assertEqual(compiler._script(case, capture="resolver-coverage").count("LLVM_PROFILE_FILE=/out/native.profraw"), 1)
            else:
                with self.assertRaises(compiler.CompilerError):
                    compiler._script(case, capture="resolver-coverage")
        for profiles in (("module-installed",), ("trusted-definition-coverage-build",), (),
                         ("loader-valid", "loader-valid"), ("module-valid", "installed-validator")):
            with patch.object(compiler, "run_trusted_tool", side_effect=AssertionError("before host")), self.assertRaises(compiler.CompilerError):
                compiler._compiler_session("/trusted", lambda *_: self.fail("before bundle"), profiles,
                                           capture="resolver-coverage", docker="/trusted/docker")
        with self.assertRaises(TypeError):
            coverage.probe_resolver_coverage(**self.arguments, source_override=b"other")

    def test_every_fixed_root_support_identity_and_complete_case_set_is_checked_before_runtime(self):
        original = coverage._plans(self.reference)
        for index, (_, sources, _, _) in enumerate(original):
            for path in sources:
                plans = copy.deepcopy(original)
                plans[index][3][path]["sha256"] = "b"*64
                with self.subTest(case=original[index][0], path=path), patch.object(coverage, "_plans", return_value=plans), patch.object(
                    compiler, "_compiler_session", side_effect=AssertionError("before runtime")
                ), self.assertRaises(coverage.ResolverCoverageError):
                    self.run_probe()
        with patch.object(coverage, "_plans", return_value=()), self.assertRaises(coverage.ResolverCoverageError):
            self.run_probe()

    def test_loader_module_and_existing_denied_file_descriptors_cannot_drift(self):
        loader = coverage._views(self.reference)[4]
        for field in ("module", "synthetic_denied_file"):
            saved = loader[field]
            loader[field] = coverage._identity(b"other")
            with self.assertRaisesRegex(coverage.ResolverCoverageError, "fixed source identities"):
                self.run_probe()
            loader[field] = saved
        source = coverage._views(self.reference)[6]
        saved = source["fixtures"]["valid"]
        source["fixtures"]["valid"] = {"/input/../private-marker": coverage._identity(b"other")}
        with self.assertRaises(coverage.ResolverCoverageError) as error:
            self.run_probe()
        self.assertNotIn("private-marker", str(error.exception))
        source["fixtures"]["valid"] = saved

    def test_all_nine_production_ids_build_fields_source_and_native_roles_must_match(self):
        original = copy.deepcopy(self.reference)
        for index in range(9):
            self.reference = copy.deepcopy(original)
            coverage._views(self.reference)[index]["driver"]["sha256"] = "b"*64
            with self.subTest(index=index), self.assertRaises(coverage.ResolverCoverageError):
                self.run_probe()
        self.reference = copy.deepcopy(original)
        original_built = copy.deepcopy(self.built)
        for key in ("schema", "source", "metadata", "support", "tools", "llvm_linker_input", "cases"):
            self.built = copy.deepcopy(original_built)
            self.built[key] = {} if type(self.built[key]) is dict else "other"
            with self.subTest(key=key), self.assertRaises(coverage.ResolverCoverageError):
                self.run_probe()
        self.built = copy.deepcopy(original_built)
        self.built["cases"]["trusted-definition-coverage-build"] = copy.deepcopy(
            coverage._views(self.reference)[-1]["build"]["cases"]["trusted-definition-driver-build"]
        )
        with self.assertRaises(coverage.ResolverCoverageError):
            self.run_probe()
        self.built = copy.deepcopy(original_built)
        self.arguments["source_sha256"] = "b"*64
        with self.assertRaises(coverage.ResolverCoverageError):
            self.run_probe()
        self.arguments["source_sha256"] = "a"*64
        self.reference["schema"] = "other"
        with self.assertRaises(coverage.ResolverCoverageError):
            self.run_probe()

    def test_peer_catalog_invocation_and_ordinary_output_differences_refuse(self):
        peer = coverage._views(self.reference)[2]["runtime"]["valid"]
        for key in ("tools", "invocations", "cases"):
            saved = peer[key]
            peer[key] = {}
            with self.subTest(key=key), self.assertRaises(coverage.ResolverCoverageError):
                self.run_probe()
            peer[key] = saved
        with self.assertRaises(coverage.ResolverCoverageError):
            self.run_probe("output-drift")

    def test_profile_transport_original_tool_and_teardown_refusals_never_measure(self):
        for failure in ("missing-profile", "framing", "export-status", "run", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(coverage.ResolverCoverageError):
                self.run_probe(failure)
        with patch.object(coverage.production, "probe_resolver_fixture_json", side_effect=coverage.production.ResolverFixtureError("fixed")), self.assertRaises(
            coverage.ResolverCoverageError
        ):
            coverage.probe_resolver_coverage(**self.arguments)
        with patch.object(coverage.production, "probe_resolver_fixture_json", return_value=self.reference), patch.object(
            coverage.builder, "build_definition_coverage_driver", side_effect=coverage.builder.DriverError("fixed")
        ), self.assertRaises(coverage.ResolverCoverageError):
            coverage.probe_resolver_coverage(**self.arguments)


if __name__ == "__main__":
    unittest.main()
