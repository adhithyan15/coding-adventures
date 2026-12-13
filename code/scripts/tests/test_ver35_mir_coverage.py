"""Nine inert profiles cannot substitute for native measurement or approval."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_definition_coverage as definitions
import ver35_mir_coverage as coverage
from test_ver35_compiler_probe import FakeDocker
from test_ver35_definition_coverage import INSTRUMENTED, OPAQUE, instrumented_frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_linker_probe import ELF
from test_ver35_mir_projection import encode as encode_mir
from test_ver35_mir_projection import fixture as mir_fixture
from test_ver35_mir_refusal import good
from test_ver35_rust_diagnostics import encode
from ver35_process import ToolResult

compiler = coverage.compiler


def ordinary(case):
    if case.startswith("definition-driver-"):
        return definitions.ordinary(case.removeprefix("definition-driver-"))
    return {"typed-mir-valid": (0, b"", b"", encode_mir(mir_fixture())),
            "typed-mir-unsupported": (5, b"", b"ver35 MIR projection unsupported\n", b""),
            "typed-mir-type-error": (1, b"", b"error[E0308]: deliberate mismatch", b""),
            "typed-mir-definition-budget": (6, b"", b"ver35 definition budget exceeded\n", b""),
            "typed-mir-json-type-error": (1, b"", encode(good()), b"")}[case]


class MirCoverageDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            case = argv[argv.index("--name")+1].removeprefix(self.name+"-")
            values = ordinary(case)
            if self.failure == "output-drift" and case == "typed-mir-type-error":
                values = (1, b"", b"error[E0308]: changed but classified negative", b"")
            raw = b"" if self.failure == "missing-profile" else OPAQUE
            return ToolResult(0, instrumented_frame(values, raw), b"")
        result = super().__call__(argv, **kwargs)
        if argv[2] == "import":
            self.snapshots.append(dict(self.staged))
        return result


class MirCoverageTests(unittest.TestCase):
    def setUp(self):
        fixture = definitions.DefinitionCoverageTests()
        fixture.setUp()
        built = fixture.production_build
        self.built = fixture.built
        inventory = {"build": built, "driver": coverage._identity(ELF), "fixtures": {}, "runtime": {}}
        mir = {"inventory_fixtures": inventory, "driver": coverage._identity(ELF), "fixtures": {}, "runtime": {}}
        self.reference = {"legacy_mir": mir, "driver": coverage._identity(ELF), "runtime": {},
                          "refusal": coverage.refusal.require_mir_type_error(encode(good())).describe()}
        for name in coverage.definition_probe.FIXTURES:
            case = "definition-driver-"+name
            inventory["fixtures"][name] = coverage._identity(coverage.definition_probe.FIXTURES[name])
            inventory["runtime"][name] = self.session(case)
        for name in coverage.mir_probe.FIXTURES:
            case = "typed-mir-"+name
            mir["fixtures"][name] = coverage._identity(coverage.mir_probe.FIXTURES[name])
            mir["runtime"][name] = self.session(case)
        self.reference["runtime"] = self.session("typed-mir-json-type-error")
        self.arguments = {"toolchain": "/trusted", "metadata_pins": "/pins", "support_pins": "/support", "source_sha256": "a"*64}

    def session(self, case):
        return {"tools": copy.deepcopy(TOOLS), "cases": {case: compiler._case(case, ordinary(case))},
                "invocations": {case: list(compiler._profile_argv(case))}}

    def run_probe(self, failure=None):
        fake = MirCoverageDocker(failure)
        with patch.object(coverage.production, "probe_mir_json_refusal", return_value=self.reference), patch.object(
            coverage.builder, "build_definition_coverage_driver", return_value=self.built
        ), patch.object(compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))), patch.object(
            compiler, "run_trusted_tool", fake
        ):
            result = coverage.probe_mir_coverage(**self.arguments, docker="/trusted/docker")
        return result, fake

    def test_nine_exact_owned_sources_and_native_bytes_retain_ordinary_peers(self):
        result, fake = self.run_probe()
        plans = coverage._plans(self.reference)
        self.assertEqual(len(plans), 9)
        self.assertEqual(set(result["runtime"]), compiler.MIR_COVERAGE_RUNS)
        self.assertEqual(len(fake.snapshots), 9)
        for snapshot, (case, path, source, expected, identity) in zip(fake.snapshots, plans, strict=True):
            self.assertEqual(snapshot["opt/rust/bin/ver35-definition-driver"], INSTRUMENTED)
            self.assertEqual(snapshot[path], source)
            self.assertEqual(coverage._identity(source), identity)
            self.assertEqual(result["runtime"][case]["cases"], expected["cases"])
            self.assertEqual(result["runtime"][case]["schema"], "ver35-instrumented-mir-session-v1")
            self.assertEqual(result["runtime"][case]["capture_mode"], "mir-coverage")
        self.assertEqual(result["measurement_status"], "not-measured")
        self.assertEqual(result["profile_format"], "not-validated")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_new_selector_admits_only_nine_cases_and_old_selector_remains_four(self):
        self.assertEqual(len(compiler.MIR_COVERAGE_RUNS), 9)
        for case in compiler.PROFILES:
            if case in compiler.MIR_COVERAGE_RUNS:
                new = compiler._script(case, capture="mir-coverage")
                self.assertEqual(new.count("LLVM_PROFILE_FILE=/out/native.profraw"), 1)
                self.assertNotIn("RUSTC_BOOTSTRAP", new)
            else:
                with self.assertRaises(compiler.CompilerError):
                    compiler._script(case, capture="mir-coverage")
            if case not in compiler.COVERAGE_RUNS:
                with self.assertRaises(compiler.CompilerError):
                    compiler._script(case, capture="definition-coverage")
        for profiles in (("typed-mir-installed",), ("trusted-definition-coverage-build",), (),
                         ("typed-mir-valid", "typed-mir-valid"), ("typed-mir-valid", "use-valid")):
            with self.subTest(profiles=profiles), patch.object(compiler, "run_trusted_tool", side_effect=AssertionError("before host")), self.assertRaises(compiler.CompilerError):
                compiler._compiler_session("/trusted", lambda *_: self.fail("before bundle"), profiles,
                                           capture="mir-coverage", docker="/trusted/docker")
        with self.assertRaises(TypeError):
            coverage.probe_mir_coverage(**self.arguments, source_override=b"other")

    def test_fixed_plan_source_identity_must_match_each_owning_production_descriptor(self):
        original = copy.deepcopy(self.reference)
        for family in ("definition", "mir", "json"):
            self.reference = copy.deepcopy(original)
            if family == "definition":
                self.reference["legacy_mir"]["inventory_fixtures"]["fixtures"]["valid"]["sha256"] = "b"*64
            elif family == "mir":
                self.reference["legacy_mir"]["fixtures"]["valid"]["sha256"] = "b"*64
            else:
                self.reference["refusal"]["source"]["sha256"] = "b"*64
            with self.subTest(family=family), self.assertRaises(coverage.MirCoverageError):
                self.run_probe()
        self.reference = original
        with patch.object(coverage, "_plans", return_value=()), self.assertRaises(coverage.MirCoverageError):
            self.run_probe()

    def test_native_roles_source_and_all_build_context_fields_are_rechecked(self):
        original = copy.deepcopy(self.built)
        for key in ("schema", "source", "metadata", "support", "tools", "llvm_linker_input", "cases"):
            self.built = copy.deepcopy(original)
            self.built[key] = {} if type(original[key]) is dict else "other"
            with self.subTest(key=key), self.assertRaises(coverage.MirCoverageError):
                self.run_probe()
        self.built = original
        self.reference["driver"]["sha256"] = "b"*64
        with self.assertRaises(coverage.MirCoverageError):
            self.run_probe()

    def test_peer_tools_invocations_and_ordinary_output_cannot_be_inherited(self):
        session = self.reference["legacy_mir"]["runtime"]["valid"]
        for key in ("tools", "invocations", "cases"):
            saved = session[key]
            session[key] = {}
            with self.subTest(key=key), self.assertRaises(coverage.MirCoverageError):
                self.run_probe()
            session[key] = saved
        with self.assertRaises(coverage.MirCoverageError):
            self.run_probe("output-drift")

    def test_profile_transport_tools_controls_and_teardown_failures_do_not_measure(self):
        for failure in ("missing-profile", "run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(coverage.MirCoverageError):
                self.run_probe(failure)
        for owner, name, error in ((coverage.production, "probe_mir_json_refusal", coverage.production.MirJSONProbeError),
                                   (coverage.builder, "build_definition_coverage_driver", coverage.builder.DriverError)):
            with patch.object(owner, name, side_effect=error("fixed")), self.assertRaises(coverage.MirCoverageError):
                coverage.probe_mir_coverage(**self.arguments)


if __name__ == "__main__":
    unittest.main()
