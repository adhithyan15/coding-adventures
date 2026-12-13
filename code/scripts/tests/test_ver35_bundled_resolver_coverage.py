"""Instrumented resolver packets cannot borrow source roles or namespace facts."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_bundled_resolver_probe as original
import ver35_bundled_resolver_coverage as probe
from test_ver35_compiler_probe import frame
from test_ver35_definition_coverage import INSTRUMENTED, OPAQUE, instrumented_frame
from test_ver35_driver_probe import TOOL
from test_ver35_statement_coverage import stream
from ver35_process import ToolResult

compiler = probe.compiler


def different_packet():
    value = original.use_data.fixture()
    definitions = value["extern_projection"]["inventory"]["definitions"]
    definitions.append({"index": len(definitions), "kind": "function", "parent": 0, "payload": {}})
    return original.module_data.encode(value)


class ResolverCoverageDocker(original.ResolverDocker):
    def __init__(self, reference, failure=None):
        super().__init__(failure)
        self.reference = reference

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            case = argv[argv.index("--name")+1].removeprefix(self.name+"-")
            family, _, name = case.partition("-")
            row = self.reference["runtime"][family][name]["cases"][case]
            values = (row["returncode"], *(probe.capture._stream(row["streams"][key], compiler.MAX_CAPTURE) for key in ("stdout", "stderr", "artifact")))
            if self.failure == "different-peer" and case == "use-valid":
                values = (0, b"", b"", different_packet())
            raw = b"" if self.failure == "missing-profile" else OPAQUE
            if self.failure == "profile-budget":
                raw = b"x"*(512*1024+1)
            output = frame(*values) if self.failure == "ordinary-frame" else instrumented_frame(values, raw)
            return ToolResult(0, output, b"")
        return super().__call__(argv, **kwargs)


class BundledResolverCoverageTests(unittest.TestCase):
    def setUp(self):
        self.fixture = original.BundledResolverTests()
        self.fixture.setUp()
        self.addCleanup(self.fixture.doCleanups)
        self.reference = self.fixture.capture()[0]
        self.arguments, self.root = self.fixture.arguments, self.fixture.root
        self.built = copy.deepcopy(self.reference["build"]) | probe.builder._states(True)
        case = probe.capture.CASE
        self.built.update(cases={case: compiler._case(case, (0, b"", b"", INSTRUMENTED))},
                          invocations={case: list(compiler._profile_argv(case))}, driver=probe._identity(INSTRUMENTED))

    def capture(self, failure=None, tools=None):
        fake = ResolverCoverageDocker(self.reference, failure)
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.production, "probe_bundled_resolver", return_value=self.reference) as owned, patch.object(
            probe.builder, "build_bundled_definition_coverage_driver", return_value=self.built
        ) as build, patch.object(compiler, "run_trusted_tool", fake), patch.object(
            compiler, "_toolchain_bundle", side_effect=tools or (lambda *_a, **_k: (dict(original.build_data.RUNTIME), copy.deepcopy(original.build_data.TOOLS)))):
            result = probe.probe_bundled_resolver_coverage(**self.arguments, docker="/trusted/docker")
        return result, fake, owned, build

    def test_twelve_fixed_sources_native_alias_and_complete_original_peers_remain_exact(self):
        result, fake, owned, build = self.capture()
        for call in (owned, build):
            call.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        self.assertEqual(len(fake.snapshots), 12)
        self.assertEqual(result["driver"], probe._identity(INSTRUMENTED))
        self.assertEqual(result["source_bundle"], self.built["source_bundle"])
        self.assertEqual(result["native_binary_alias"], probe.ALIAS)
        self.assertEqual(result["measurement_status"], "not-measured")
        self.assertEqual(result["profile_format"], "not-validated")
        self.assertEqual(result["eligibility"], "not-evaluated")
        fixtures = [(family, name, raw) for family, values in probe.production.FIXTURES.items() for name, raw in values.items()]
        for staged, (family, name, raw) in zip(fake.snapshots, fixtures, strict=True):
            self.assertEqual(staged["input/"+family+"-fixture.rs"], raw)
            self.assertEqual(staged["opt/rust/bin/ver35-definition-driver"], INSTRUMENTED)
            self.assertNotIn("opt/rust/bin/ver35-bundled-definition-driver", staged)
            run, case = result["runtime"][family][name], family+"-"+name
            self.assertEqual((run["schema"], run["capture_mode"]), (probe.SCHEMA, probe.MODE))
            for key in ("tools", "cases", "invocations"):
                self.assertEqual(run[key], self.reference["runtime"][family][name][key])
            self.assertEqual(probe.capture._stream(run["coverage_profiles"][case]["raw_profile"], 512*1024), OPAQUE)
            self.assertNotIn("RUSTC_BOOTSTRAP", result["scripts"][family][name])
            self.assertIn("LLVM_PROFILE_FILE=/out/native.profraw", result["scripts"][family][name])
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 12)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_source_before_tools_closed_public_api_and_private_error_mapping(self):
        with patch.object(probe.production, "probe_bundled_resolver", side_effect=AssertionError("before tools")), self.assertRaises(probe.BundledResolverCoverageError):
            probe.probe_bundled_resolver_coverage(**(self.arguments | {"source_bundle_sha256": "invalid"}))
        for key in ("source_path", "source_override", "native_override", "report_override", "profile", "fixture", "command", "capture"):
            with self.assertRaises(TypeError):
                probe.probe_bundled_resolver_coverage(**self.arguments, **{key: "other"})
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.production, "probe_bundled_resolver", side_effect=probe.production.BundledResolverError("private_marker")), self.assertRaises(probe.BundledResolverCoverageError) as error:
            probe.probe_bundled_resolver_coverage(**self.arguments)
        self.assertNotIn("private_marker", str(error.exception))

    def test_complete_original_owner_then_source_roles_family_projections_and_context_drift_refuse(self):
        saved = copy.deepcopy(self.reference)
        for mode in ("schema", "source_bundle", "driver", "native_binary_alias", "runtime", "fixtures", "scripts", "projections", "family", "case", "argv", "status", "tools", "stable-tools", "build-subset", "own-predicate"):
            self.reference = copy.deepcopy(saved)
            if mode in ("schema", "source_bundle", "driver", "native_binary_alias", "runtime", "fixtures", "scripts", "projections"):
                self.reference[mode] = {} if type(self.reference[mode]) is dict else "other"
            elif mode == "family":
                self.reference["runtime"]["module"] = {}
            else:
                row = self.reference["runtime"]["use"]["valid"]
                if mode in ("case", "argv", "tools"):
                    row[{"case": "cases", "argv": "invocations", "tools": "tools"}[mode]] = {}
                elif mode == "status":
                    row["cases"]["use-valid"]["returncode"] = False
                elif mode in ("stable-tools", "build-subset"):
                    targets = [run for runs in self.reference["runtime"].values() for run in runs.values()] if mode == "build-subset" else [row]
                    for target in targets:
                        target["tools"][TOOL]["sha256"] = "0"*64
                else:
                    value = original.use_data.fixture()
                    value["uses"][0]["alias"] = "different"
                    raw = original.module_data.encode(value)
                    probe.uses.uses.decode_use_projection(raw, profile="fixed-fixture")
                    row["cases"]["use-valid"] = compiler._case("use-valid", (0, b"", b"", raw))
            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=AssertionError("before instrumented runtime")), self.assertRaises(probe.BundledResolverCoverageError):
                self.capture()
        self.reference = saved

    def test_distinct_proper_instrumented_role_and_all_build_context_fields_are_required(self):
        saved = copy.deepcopy(self.built)
        for mode in ("schema", "driver_kind", "instrumentation_request", "source_bundle", "metadata", "support", "tools", "llvm_linker_input", "cases", "invocations", "driver", "status", "stdout", "projection", "stream", "not-elf", "same-native"):
            self.built = copy.deepcopy(saved)
            row = self.built["cases"][probe.capture.CASE]
            if mode in ("schema", "driver_kind", "instrumentation_request", "source_bundle", "metadata", "support", "tools", "llvm_linker_input", "cases", "invocations", "driver"):
                self.built[mode] = {} if type(self.built[mode]) is dict else "other"
            elif mode == "status":
                row["returncode"] = False
            elif mode == "stdout":
                row["streams"]["stdout"] = stream(b"unexpected")
            elif mode == "projection":
                row["native_projection"]["length"] = 1
            elif mode == "stream":
                row["streams"]["artifact"]["sha256"] = "0"*64
            elif mode == "not-elf":
                row["streams"]["artifact"] = stream(b"not ELF")
            else:
                self.built["cases"][probe.capture.CASE] = copy.deepcopy(self.reference["build"]["cases"][probe.builder.PRODUCTION])
                self.built["driver"] = copy.deepcopy(self.reference["driver"])
            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=AssertionError("before instrumented runtime")), self.assertRaises(probe.BundledResolverCoverageError):
                self.capture()
        self.built = saved

    def test_profile_frame_case_hash_status_and_independently_valid_different_peer_refuse(self):
        decoded = probe.uses.uses.decode_use_projection(different_packet(), profile="fixed-fixture")
        probe.uses._obligations(decoded, "valid")
        session = compiler._compiler_session
        for mode in ("type", "extra", "schema", "capture_mode", "cases", "invocations", "coverage_profiles", "profile-extra", "profile-type", "diagnostic", "status", "stream", "profile-hash", "empty-profile", "shared-tools", "tools", "no-stage"):
            positive = self.capture()[0]["runtime"]["use"]["valid"] if mode == "no-stage" else None

            def drift(*args, mode=mode, positive=positive, **kwargs):
                if mode == "no-stage":
                    return copy.deepcopy(positive)
                value = session(*args, **kwargs)
                case = next(iter(value["cases"]))
                row = value["cases"][case]
                if mode == "type":
                    return None
                if mode == "extra":
                    value["eligibility"] = "invented-pass"
                elif mode in ("schema", "capture_mode", "cases", "invocations", "coverage_profiles", "tools"):
                    value[mode] = {} if type(value[mode]) is dict else "other"
                elif mode == "profile-extra":
                    value["coverage_profiles"][case]["authority"] = "invented"
                elif mode == "profile-type":
                    value["coverage_profiles"][case] = None
                elif mode == "diagnostic":
                    value["coverage_profiles"][case]["diagnostic"]["status"] = 1
                elif mode == "status":
                    row["returncode"] = False
                elif mode == "stream":
                    row["streams"]["artifact"]["sha256"] = "0"*64
                elif mode == "profile-hash":
                    value["coverage_profiles"][case]["raw_profile"]["sha256"] = "0"*64
                elif mode == "empty-profile":
                    value["coverage_profiles"][case]["raw_profile"] = stream(b"")
                else:
                    value["tools"][TOOL]["sha256"] = "0"*64
                return value

            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=drift), self.assertRaises(probe.BundledResolverCoverageError):
                self.capture()
        for failure in ("missing-profile", "ordinary-frame", "profile-budget", "different-peer"):
            with self.subTest(failure=failure), self.assertRaises(probe.BundledResolverCoverageError):
                self.capture(failure)

    def test_only_twelve_noninstalled_cases_and_all_cleanup_failures_remain_closed(self):
        allowed = (compiler.USE_RUNS | compiler.MODULE_RUNS)-{"use-installed", "module-installed"}
        self.assertEqual(len(allowed), 12)
        for case in compiler.PROFILES:
            if case in allowed:
                compiler._capture_mode((case,), probe.MODE)
            else:
                with self.subTest(case=case), self.assertRaises(compiler.CompilerError):
                    compiler._capture_mode((case,), probe.MODE)
        for failure in ("run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.BundledResolverCoverageError):
                self.capture(failure)


if __name__ == "__main__":
    unittest.main()
