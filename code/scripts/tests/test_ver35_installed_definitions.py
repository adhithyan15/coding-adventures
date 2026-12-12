"""Exact Git/archive admission precedes any typed extractor tool work."""

from __future__ import annotations

import contextlib
import copy
import hashlib
import io
import runpy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_definition_probe as definition_fixtures
import test_ver35_export_judge as source_fixtures
import ver35_installed_definitions as capture
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_linker_probe import ELF
from ver35_process import ToolResult

compiler = capture.compiler
INVENTORY = definition_fixtures.inventory().replace(b'ver35_definition_fixture', b'wasm_leb128')


class InstalledDocker(FakeDocker):
    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "export-status", "framing"):
            self.calls.append((argv, kwargs))
            return ToolResult(0, frame(artifact=definition_fixtures.inventory() if self.failure == "context" else INVENTORY), b"")
        return super().__call__(argv, **kwargs)


class InstalledDefinitionTests(unittest.TestCase):
    def setUp(self):
        self.fixture = source_fixtures.JudgeTests("test_real_git_and_archive_correspondence_is_not_eligibility")
        self.fixture.setUp()
        self.addCleanup(self.fixture.doCleanups)
        self.arguments = self.fixture.arguments | {"toolchain": "/trusted/rust", "metadata_pins": "/pins",
                                                   "support_pins": "/support", "source_sha256": "a" * 64}
        self.fixed = {"driver": {"sha256": hashlib.sha256(ELF).hexdigest(), "length": len(ELF)},
                      "build": {"tools": copy.deepcopy(TOOLS), "cases": {
                          "trusted-definition-driver-build": compiler._case("trusted-definition-driver-build", (0, b"", b"", ELF))}},
                      "runtime": {"valid": {"tools": copy.deepcopy(TOOLS)}}}

    def run_capture(self, failure=None, fixed=None):
        fake = InstalledDocker(failure)
        with patch.object(capture.probe, "probe_definition_driver", return_value=self.fixed if fixed is None else fixed) as premise, patch.object(
            compiler, "run_trusted_tool", fake
        ), patch.object(compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))) as tools:
            result = capture.capture_installed_definitions(**self.arguments, docker="/trusted/docker")
        return result, fake, premise, tools

    def test_original_admitted_bytes_and_same_native_follow_passed_fixtures(self):
        digest = hashlib.sha256(self.fixture.artifact.read_bytes()).hexdigest()
        result, fake, premise, tools = self.run_capture()
        self.assertEqual(result["source_export_correspondence"], "matched")
        self.assertEqual(result["artifact"]["sha256"], digest)
        self.assertEqual(result["inventory"]["profile"], "installed-codec")
        self.assertEqual(result["capability_verdict"], "not-evaluated")
        self.assertEqual(fake.staged["opt/rust/bin/ver35-definition-driver"], ELF)
        for name, payload in self.fixture.members.items():
            self.assertEqual(fake.staged["input/codec/" + name], payload)
            self.assertEqual(result["installed_members"][name]["sha256"], hashlib.sha256(payload).hexdigest())
        self.assertEqual(result["declaration"], result["installed_members"]["required_capabilities.json"])
        self.assertEqual(tools.call_args.kwargs, {"input_files": len(self.fixture.members) + 1,
                         "input_bytes": len(ELF) + sum(map(len, self.fixture.members.values()))})
        self.assertEqual(premise.call_args.kwargs, {key: self.arguments[key] for key in
                         ("toolchain", "metadata_pins", "support_pins", "source_sha256")} | {"docker": "/trusted/docker"})
        self.assertEqual(result["runtime"]["invocations"]["definition-driver-installed"],
                         ["/opt/rust/bin/ver35-definition-driver", "installed-codec"])

    def test_source_admission_failure_happens_before_fixture_build(self):
        with patch.object(capture.probe, "probe_definition_driver", side_effect=AssertionError("must not build")):
            for change in ({"package": "other"}, {"version": "0.3.0"}, {"source_revision": "bad"},
                           {"artifact": None}, {"git_dir": "relative"}):
                with self.assertRaises(capture.DefinitionCaptureError):
                    capture.capture_installed_definitions(**(self.arguments | change))
            self.fixture.members["src/lib.rs"] += b"inert export drift"
            self.fixture.write_artifact()
            with self.assertRaises(capture.DefinitionCaptureError):
                capture.capture_installed_definitions(**self.arguments)

    def test_later_archive_and_checkout_replacement_cannot_change_selected_bytes(self):
        original = capture.probe.probe_definition_driver
        def premise(**kwargs):
            self.fixture.artifact.write_bytes(b"inert replacement")
            (self.fixture.repo / "code/packages/rust/wasm-leb128/src/lib.rs").write_bytes(b"inert checkout drift")
            return copy.deepcopy(self.fixed)
        fake = InstalledDocker()
        with patch.object(capture.probe, "probe_definition_driver", side_effect=premise), patch.object(
            compiler, "run_trusted_tool", fake
        ), patch.object(compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))):
            result = capture.capture_installed_definitions(**self.arguments, docker="/trusted/docker")
        self.assertEqual(fake.staged["input/codec/src/lib.rs"], self.fixture.members["src/lib.rs"])
        self.assertEqual(result["fixtures"], self.fixed)
        self.assertIs(capture.probe.probe_definition_driver, original)

    def test_fixture_failure_or_changed_native_prevents_installed_work(self):
        with patch.object(capture.probe, "probe_definition_driver", side_effect=capture.probe.DefinitionProbeError("fixed refusal")), patch.object(
            compiler, "_compiler_session", side_effect=AssertionError("must not analyze")
        ), self.assertRaises(capture.DefinitionCaptureError):
            capture.capture_installed_definitions(**self.arguments)
        changes = [{}, self.fixed | {"driver": {"sha256": "b" * 64, "length": len(ELF)}}]
        for fixed in changes:
            with self.assertRaises(capture.DefinitionCaptureError):
                self.run_capture(fixed=fixed)

    def test_installed_context_framing_runtime_and_teardown_refuse(self):
        for failure in ("context", "run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(capture.DefinitionCaptureError):
                self.run_capture(failure)
        changed = copy.deepcopy(self.fixed)
        changed["runtime"]["valid"]["tools"] = {}
        with self.assertRaises(capture.DefinitionCaptureError):
            self.run_capture(fixed=changed)

    def test_staging_resource_collision_and_invalid_paths_refuse(self):
        for members, limit in [({"../escape.rs": b"inert"}, compiler.MAX_BUNDLE),
                               ({"src/lib.rs": b"inert"}, 1)]:
            with patch.object(compiler, "_toolchain_bundle", return_value=(dict(RUNTIME), copy.deepcopy(TOOLS))), patch.object(
                compiler, "MAX_BUNDLE", limit
            ), self.assertRaises(compiler.CompilerError):
                capture._stage("/trusted", lambda *_a: self.fail("no real tools"), members, ELF, TOOLS)

    def test_cli_fixed_privacy_and_main_guard(self):
        args = [part for key, value in self.arguments.items() for part in ("--" + key.replace("_", "-"), str(value))]
        output = io.StringIO()
        with patch.object(capture, "capture_installed_definitions", side_effect=capture.DefinitionCaptureError("fixed refusal")), contextlib.redirect_stdout(output):
            self.assertEqual(capture.main(args), 1)
        self.assertNotIn(str(self.fixture.repo), output.getvalue())
        with patch.object(capture, "capture_installed_definitions", return_value={"eligibility": "not-evaluated"}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(capture.main(args), 0)
        with patch.object(sys, "argv", [capture.__file__, *args[:-1], "invalid"]), contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as error:
            runpy.run_path(capture.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
