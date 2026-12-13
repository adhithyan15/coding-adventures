"""Extra peers share owned bytes, never profile roles or policy authority."""

from __future__ import annotations

import copy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_statement_coverage as parent_data
import test_ver35_statement_extra_probe as extra_data
import ver35_statement_extra_coverage as probe
from test_ver35_compiler_probe import frame
from test_ver35_definition_coverage import OPAQUE, instrumented_frame
from test_ver35_driver_probe import TOOL
from ver35_process import ToolResult

compiler = probe.compiler


class ExtraCoverageDocker(extra_data.ExtraDocker):
    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            name = argv[argv.index("--name")+1].removeprefix(self.name+"-statement-extra-")
            instrumented = "LLVM_PROFILE_FILE" in argv[-1]
            value = extra_data.packet(name, "repeat" if self.failure == "missing-witness" else None)
            if instrumented and self.failure == "different-peer":
                value["bodies"][0]["local_count"] = 3
            values = (0, b"", b"", extra_data.original.encode(value))
            if instrumented:
                profile = b"" if self.failure == "missing-profile" else OPAQUE
                return ToolResult(0, frame(*values) if self.failure == "ordinary-frame" else instrumented_frame(values, profile), b"")
            return ToolResult(0, frame(*values), b"")
        return super().__call__(argv, **kwargs)


class ExtraCoverageTests(unittest.TestCase):
    def setUp(self):
        self.fixture = parent_data.StatementCoverageTests()
        self.fixture.setUp()
        self.addCleanup(self.fixture.doCleanups)
        self.captured = self.fixture.capture()[0]
        self.arguments, self.root = self.fixture.arguments, self.fixture.root

    def capture(self, failure=None):
        fake = ExtraCoverageDocker(failure)
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.capture, "probe_statement_coverage", return_value=self.captured) as owned, patch.object(
            compiler, "run_trusted_tool", fake
        ), patch.object(compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(extra_data.original.RUNTIME), copy.deepcopy(extra_data.original.TOOLS))):
            result = probe.probe_statement_extra_coverage(**self.arguments, docker="/trusted/docker")
        return result, fake, owned

    def test_owned_original_twenty_two_and_six_extra_roots_reuse_both_native_roles(self):
        result, fake, owned = self.capture()
        owned.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        self.assertIs(result["extra_production"]["production"], result["original"]["production"])
        self.assertEqual(result["driver"], self.captured["driver"])
        self.assertEqual(result["source_bundle"], self.captured["source_bundle"])
        self.assertEqual(len(fake.snapshots), 6)
        self.assertEqual(result["measurement_status"], "not-measured")
        self.assertEqual(result["profile_format"], "not-validated")
        self.assertEqual(result["eligibility"], "not-evaluated")
        for index, staged in enumerate(fake.snapshots):
            name = tuple(probe.extra.FIXTURES)[index % 3]
            self.assertEqual(staged["input/mir-fixture.rs"], probe.extra.FIXTURES[name])
            expected = result["extra_production"]["driver"] if index < 3 else result["driver"]
            self.assertEqual(probe._identity(staged["opt/rust/bin/ver35-bundled-definition-driver"]), expected)
        for name, run in result["runtime"].items():
            self.assertEqual(run["schema"], probe.SCHEMA)
            self.assertEqual(run["capture_mode"], probe.MODE)
            for key in ("cases", "tools", "invocations"):
                self.assertEqual(run[key], result["extra_production"]["runtime"][name][key])
        self.assertEqual(sum(argv[2] == "run" for argv, _ in fake.calls), 6)
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_source_before_tools_and_public_override_surface_remains_closed(self):
        with patch.object(probe.capture, "probe_statement_coverage", side_effect=AssertionError("before tools")), self.assertRaises(probe.ExtraCoverageError):
            probe.probe_statement_extra_coverage(**(self.arguments | {"source_bundle_sha256": "invalid"}))
        for key in ("source_path", "source_override", "native_override", "report_override", "profile", "fixture", "command"):
            with self.assertRaises(TypeError):
                probe.probe_statement_extra_coverage(**self.arguments, **{key: "other"})
        with patch.object(probe.sources, "ROOT", self.root), patch.object(probe.capture, "probe_statement_coverage", side_effect=probe.capture.StatementCoverageError("private_marker")), self.assertRaises(probe.ExtraCoverageError) as error:
            probe.probe_statement_extra_coverage(**self.arguments)
        self.assertNotIn("private_marker", str(error.exception))

    def test_complete_original_owner_then_source_roles_build_context_and_old_profiles_refuse_drift(self):
        saved = copy.deepcopy(self.captured)
        for mode in ("schema", "source_bundle", "driver", "runtime", "fixtures", "scripts", "feature", "source", "metadata", "support", "tools", "llvm", "native", "same-native", "old-case", "old-profile", "old-schema", "old-peer"):
            self.captured = copy.deepcopy(saved)
            if mode in ("schema", "source_bundle", "driver", "runtime", "fixtures", "scripts"):
                self.captured[mode] = {} if type(self.captured[mode]) is dict else "other"
            elif mode == "feature":
                self.captured["intrinsic_feature_context"] = "all-contexts"
            elif mode in ("source", "metadata", "support", "tools", "llvm"):
                key = {"source": "source_bundle", "llvm": "llvm_linker_input"}.get(mode, mode)
                self.captured["build"][key] = {}
            elif mode == "native":
                self.captured["build"]["driver"]["sha256"] = "0"*64
            elif mode == "same-native":
                built, original = self.captured["build"], self.captured["production"]["build"]
                built["cases"][probe.builder.INSTRUMENTED] = copy.deepcopy(original["cases"][probe.builder.PRODUCTION])
                built["driver"] = copy.deepcopy(self.captured["production"]["driver"])
            else:
                run = self.captured["runtime"]["valid"]
                if mode == "old-case":
                    run["cases"] = {}
                elif mode == "old-profile":
                    run["coverage_profiles"]["statement-categories-valid"]["raw_profile"]["sha256"] = "0"*64
                elif mode == "old-schema":
                    run["schema"] = "other"
                else:
                    run["tools"] = {}
            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=AssertionError("before extra roots")), self.assertRaises(probe.ExtraCoverageError):
                self.capture()
        self.captured = saved

    def test_new_profile_schema_mode_frame_status_streams_and_actual_catalog_are_re_admitted(self):
        original_session = compiler._compiler_session
        for mode in ("type", "schema", "mode", "extra", "case", "argv", "profile", "diagnostic", "status", "stream", "shared-tools", "tools"):
            def drift(*args, mode=mode, **kwargs):
                value = original_session(*args, **kwargs)
                if kwargs.get("capture") != probe.MODE:
                    return value
                case = "statement-extra-scalar"
                if mode == "type":
                    return None
                if mode == "extra":
                    value["authority"] = "invented"
                elif mode in ("schema", "mode"):
                    value["schema" if mode == "schema" else "capture_mode"] = probe.capture.SCHEMA if mode == "schema" else probe.capture.MODE
                elif mode == "case":
                    value["cases"] = {}
                elif mode == "argv":
                    value["invocations"][case] = ["unreviewed"]
                elif mode == "profile":
                    value["coverage_profiles"][case]["raw_profile"]["sha256"] = "0"*64
                elif mode == "diagnostic":
                    value["coverage_profiles"][case]["diagnostic"]["status"] = 1
                elif mode == "status":
                    value["cases"][case]["returncode"] = False
                elif mode == "stream":
                    value["cases"][case]["streams"]["artifact"]["sha256"] = "0"*64
                elif mode == "tools":
                    value["tools"] = {}
                else:
                    value["tools"][TOOL]["sha256"] = "0"*64
                return value
            with self.subTest(mode=mode), patch.object(compiler, "_compiler_session", side_effect=drift), self.assertRaises(probe.ExtraCoverageError):
                self.capture()
        for failure in ("different-peer", "missing-witness", "missing-profile", "ordinary-frame", "run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.ExtraCoverageError):
                self.capture(failure)

    def test_new_selector_preserves_all_old_capture_roles_and_feature_authority(self):
        for case in compiler.PROFILES:
            if case not in compiler.STATEMENT_EXTRA_RUNS:
                with self.assertRaises(compiler.CompilerError):
                    compiler._script(case, capture=probe.MODE)
                continue
            old = compiler._script(case)
            new = compiler._script(case, capture=probe.MODE)
            expected = old.replace("/usr/bin/env ", "/usr/bin/env LLVM_PROFILE_FILE=/out/native.profraw ", 1).replace(
                "ver35-compiler-fixture-v1", "ver35-instrumented-native-frame-v1"
            ) + "[ -s /out/native.profraw ] || exit 125\n/usr/bin/base64 -w 0 /out/native.profraw || exit 125\nprintf '\\n' || exit 125\n"
            self.assertEqual(new, expected)
            self.assertEqual("RUSTC_BOOTSTRAP=1" in new, case == "statement-extra-assume")
            for old_mode in ("definition-coverage", "mir-coverage", "fixture-coverage", "resolver-coverage", "callee-coverage", "statement-coverage"):
                with self.assertRaises(compiler.CompilerError):
                    compiler._script(case, capture=old_mode)
        self.assertNotIn("RUSTC_BOOTSTRAP", compiler._script(compiler.INSTALLED_STATEMENT_CASE))


if __name__ == "__main__":
    unittest.main()
