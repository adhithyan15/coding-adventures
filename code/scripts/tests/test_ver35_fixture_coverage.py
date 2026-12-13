"""Closed nineteen-peer capture checks complete fixed support-source context."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_definition_coverage as definitions
import test_ver35_fixture_json_probe as structured
import test_ver35_mir_coverage as mir_cases
import ver35_fixture_coverage as coverage
from test_ver35_compiler_probe import FakeDocker
from test_ver35_definition_coverage import INSTRUMENTED, OPAQUE, instrumented_frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_linker_probe import ELF
from ver35_process import ToolResult

compiler = coverage.compiler


def ordinary(case):
    if case in compiler.FIXTURE_JSON_RUNS:
        return (1, b"", structured.payload(case), b"")
    if case in compiler.MIR_COVERAGE_RUNS:
        return mir_cases.ordinary(case)
    if case in ("source-map-valid", "extern-valid"):
        return (0, b"", b"", b"inert bounded projection data")
    if case in ("source-map-type-error", "extern-type-error"):
        return (1, b"", b"error[E0308]: deliberate mismatch", b"")
    if case == "source-map-byte-budget":
        return (8, b"", b"ver35 local source map budget exceeded\n", b"")
    expected = b"ver35 extern projection unsupported\n" if case == "extern-unsupported" else b"ver35 local source map unsupported\n"
    return (9 if case == "extern-unsupported" else 7, b"", expected, b"")


class FixtureCoverageDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            case = argv[argv.index("--name")+1].removeprefix(self.name+"-")
            values = ordinary(case)
            if self.failure == "output-drift" and case == "extern-type-error":
                values = (1, b"", b"error[E0308]: changed but classified negative", b"")
            raw = b"" if self.failure == "missing-profile" else OPAQUE
            return ToolResult(0, instrumented_frame(values, raw), b"")
        result = super().__call__(argv, **kwargs)
        if argv[2] == "import":
            self.snapshots.append(dict(self.staged))
        return result


class FixtureCoverageTests(unittest.TestCase):
    def setUp(self):
        fixture = definitions.DefinitionCoverageTests()
        fixture.setUp()
        self.built = fixture.built
        shared = {"driver": coverage._identity(ELF), "fixtures": {}, "runtime": {}}
        inventory = copy.deepcopy(shared) | {"build": fixture.production_build}
        mir = copy.deepcopy(shared) | {"inventory_fixtures": inventory}
        source = copy.deepcopy(shared) | {"mir_fixtures": mir}
        extern = copy.deepcopy(shared) | {"source_fixtures": source}
        self.reference = {"schema": "ver35-fixture-json-probe-v1", "driver": coverage._identity(ELF),
                          "legacy_extern": extern, "runtime": {}, "refusals": {}}
        for view, prefix, fixtures in ((inventory, "definition-driver-", coverage.definitions.FIXTURES),
                                       (mir, "typed-mir-", coverage.mir_probe.FIXTURES),
                                       (extern, "extern-", coverage.production.prior.FIXTURES)):
            for name, raw in fixtures.items():
                view["fixtures"][name] = coverage._identity(raw)
                view["runtime"][name] = self.session(prefix+name)
        for name, sources in coverage.source_probe.FIXTURES.items():
            source["fixtures"][name] = coverage._identities(sources)
            source["runtime"][name] = self.session("source-map-"+name)
        for case, _ in coverage.production._fixtures():
            raw = structured.payload(case)
            value = (coverage.production.mir_refusal.require_mir_type_error(raw) if case == coverage.production.MIR_CASE
                     else coverage.production.refusal.require_fixture_type_error(raw, case=case))
            self.reference["refusals"][case] = value.describe()
            self.reference["runtime"][case] = self.session(case)
        self.arguments = {"toolchain": "/trusted", "metadata_pins": "/pins", "support_pins": "/support", "source_sha256": "a"*64}

    def session(self, case):
        return {"tools": copy.deepcopy(TOOLS), "cases": {case: compiler._case(case, ordinary(case))},
                "invocations": {case: list(compiler._profile_argv(case))}}

    def views(self):
        extern = self.reference["legacy_extern"]
        source = extern["source_fixtures"]
        mir = source["mir_fixtures"]
        return (self.reference, extern, source, mir, mir["inventory_fixtures"])

    def run_probe(self, failure=None):
        fake = FixtureCoverageDocker(failure)
        with patch.object(coverage.production, "probe_fixture_json_refusals", return_value=self.reference), patch.object(
            coverage.builder, "build_definition_coverage_driver", return_value=self.built
        ), patch.object(compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))), patch.object(
            compiler, "run_trusted_tool", fake
        ):
            result = coverage.probe_fixture_coverage(**self.arguments, docker="/trusted/docker")
        return result, fake

    def test_nineteen_exact_root_support_and_native_plans_retain_all_ordinary_peers(self):
        result, fake = self.run_probe()
        plans = coverage._plans(self.reference)
        self.assertEqual(len(plans), 19)
        self.assertEqual(set(result["runtime"]), compiler.FIXTURE_COVERAGE_RUNS)
        self.assertEqual(len(fake.snapshots), 19)
        for snapshot, (case, sources, expected, identities) in zip(fake.snapshots, plans, strict=True):
            self.assertEqual(snapshot, dict(RUNTIME) | {"opt/rust/bin/ver35-definition-driver": INSTRUMENTED} | sources)
            self.assertEqual(coverage._identities(sources), identities)
            self.assertEqual(result["runtime"][case]["cases"], expected["cases"])
            self.assertEqual(result["runtime"][case]["schema"], "ver35-instrumented-fixture-session-v1")
            self.assertEqual(result["runtime"][case]["capture_mode"], "fixture-coverage")
        unsupported = next(sources for case, sources, _, _ in plans if case == "source-map-unsupported")
        self.assertEqual(len(unsupported), 3)
        self.assertEqual(result["measurement_status"], "not-measured")
        self.assertEqual(result["profile_format"], "not-validated")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_selector_is_closed_and_preserves_old_four_and_nine_selections(self):
        self.assertEqual((len(compiler.COVERAGE_RUNS), len(compiler.MIR_COVERAGE_RUNS), len(compiler.FIXTURE_COVERAGE_RUNS)), (4, 9, 19))
        for case in compiler.PROFILES:
            if case in compiler.FIXTURE_COVERAGE_RUNS:
                self.assertEqual(compiler._script(case, capture="fixture-coverage").count("LLVM_PROFILE_FILE=/out/native.profraw"), 1)
            else:
                with self.assertRaises(compiler.CompilerError):
                    compiler._script(case, capture="fixture-coverage")
        for profiles in (("source-map-installed",), ("trusted-definition-coverage-build",), (),
                         ("extern-valid", "extern-valid"), ("extern-valid", "use-valid")):
            with patch.object(compiler, "run_trusted_tool", side_effect=AssertionError("before host")), self.assertRaises(compiler.CompilerError):
                compiler._compiler_session("/trusted", lambda *_: self.fail("before bundle"), profiles,
                                           capture="fixture-coverage", docker="/trusted/docker")
        with self.assertRaises(TypeError):
            coverage.probe_fixture_coverage(**self.arguments, source_override=b"other")

    def test_every_planned_source_identity_is_checked_before_any_runtime(self):
        original = coverage._plans(self.reference)
        for index, (_, sources, _, _) in enumerate(original):
            for path in sources:
                plans = copy.deepcopy(original)
                plans[index][3][path]["sha256"] = "b"*64
                with self.subTest(case=original[index][0], path=path), patch.object(coverage, "_plans", return_value=plans), patch.object(
                    compiler, "_compiler_session", side_effect=AssertionError("before runtime")
                ), self.assertRaises(coverage.FixtureCoverageError):
                    self.run_probe()
        with patch.object(coverage, "_plans", return_value=()), self.assertRaises(coverage.FixtureCoverageError):
            self.run_probe()

    def test_complete_source_map_and_ordered_structured_roles_cannot_be_dropped_or_added(self):
        source = self.views()[2]
        saved = copy.deepcopy(source["fixtures"]["valid"])
        for mode in ("missing", "extra"):
            source["fixtures"]["valid"] = copy.deepcopy(saved)
            if mode == "missing":
                source["fixtures"]["valid"].pop("/input/source_module.rs")
            else:
                source["fixtures"]["valid"]["/input/extra.rs"] = coverage._identity(b"extra")
            with self.assertRaises(coverage.FixtureCoverageError):
                self.run_probe()
        source["fixtures"]["valid"] = saved
        reported = self.reference["refusals"]["source-map-json-type-error"]
        saved = copy.deepcopy(reported["sources"])
        for roles in (saved[::-1], saved[:1], saved+saved[:1]):
            reported["sources"] = roles
            with self.assertRaises(coverage.FixtureCoverageError):
                self.run_probe()
        reported["sources"] = saved

    def test_native_source_all_five_driver_ids_and_build_contexts_must_match(self):
        original = copy.deepcopy(self.reference)
        for index in range(5):
            self.reference = copy.deepcopy(original)
            self.views()[index]["driver"]["sha256"] = "b"*64
            with self.subTest(index=index), self.assertRaises(coverage.FixtureCoverageError):
                self.run_probe()
        self.reference = original
        original_built = copy.deepcopy(self.built)
        for key in ("schema", "source", "metadata", "support", "tools", "llvm_linker_input", "cases"):
            self.built = copy.deepcopy(original_built)
            self.built[key] = {} if type(self.built[key]) is dict else "other"
            with self.subTest(key=key), self.assertRaises(coverage.FixtureCoverageError):
                self.run_probe()
        self.built = copy.deepcopy(original_built)
        # Equal ELF bytes under different role labels do not become a separate
        # instrumented build. Reuse the complete valid production packet here.
        self.built["cases"]["trusted-definition-coverage-build"] = copy.deepcopy(
            self.views()[-1]["build"]["cases"]["trusted-definition-driver-build"]
        )
        with self.assertRaises(coverage.FixtureCoverageError):
            self.run_probe()
        self.built = copy.deepcopy(original_built)
        # Matching both build descriptions still cannot override the caller's
        # independently required source digest.
        self.built["source"]["sha256"] = "b"*64
        self.views()[-1]["build"]["source"]["sha256"] = "b"*64
        with self.assertRaises(coverage.FixtureCoverageError):
            self.run_probe()
        self.views()[-1]["build"]["source"]["sha256"] = "a"*64
        self.built = copy.deepcopy(original_built)
        self.reference["schema"] = "other"
        with self.assertRaises(coverage.FixtureCoverageError):
            self.run_probe()

    def test_peer_tool_invocation_and_ordinary_output_drift_refuses(self):
        peer = self.views()[1]["runtime"]["valid"]
        for key in ("tools", "invocations", "cases"):
            saved = peer[key]
            peer[key] = {}
            with self.subTest(key=key), self.assertRaises(coverage.FixtureCoverageError):
                self.run_probe()
            peer[key] = saved
        with self.assertRaises(coverage.FixtureCoverageError):
            self.run_probe("output-drift")

    def test_profile_transport_tool_and_teardown_failures_cannot_measure(self):
        for failure in ("missing-profile", "framing", "export-status", "run", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(coverage.FixtureCoverageError):
                self.run_probe(failure)
        with patch.object(coverage.production, "probe_fixture_json_refusals", side_effect=coverage.production.FixtureJSONProbeError("fixed")), self.assertRaises(
            coverage.FixtureCoverageError
        ):
            coverage.probe_fixture_coverage(**self.arguments)
        with patch.object(coverage.production, "probe_fixture_json_refusals", return_value=self.reference), patch.object(
            coverage.builder, "build_definition_coverage_driver", side_effect=coverage.builder.DriverError("fixed")
        ), self.assertRaises(
            coverage.FixtureCoverageError
        ):
            coverage.probe_fixture_coverage(**self.arguments)


if __name__ == "__main__":
    unittest.main()
