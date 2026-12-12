"""Exact admitted source precedes fixed native premises and installed MIR."""

from __future__ import annotations

import contextlib
import copy
import hashlib
import io
import json
import runpy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_export_judge as source_fixtures
import test_ver35_mir_driver_probe as mir_fixtures
import ver35_installed_mir_projection as capture
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_linker_probe import ELF
from ver35_process import ToolResult

compiler = capture.compiler


def installed_projection():
    value = json.loads(mir_fixtures.projection())
    value["crate_name"] = value["inventory"]["crate_name"] = "wasm_leb128"
    return mir_fixtures.fixtures.encode(value)


class InstalledDocker(FakeDocker):
    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "export-status", "framing"):
            self.calls.append((argv, kwargs))
            return ToolResult(0, frame(artifact=mir_fixtures.projection() if self.failure == "context" else installed_projection()), b"")
        return super().__call__(argv, **kwargs)


class InstalledMirTests(unittest.TestCase):
    def setUp(self):
        self.source = source_fixtures.JudgeTests("test_real_git_and_archive_correspondence_is_not_eligibility")
        self.source.setUp()
        self.addCleanup(self.source.doCleanups)
        self.arguments = self.source.arguments | {"toolchain": "/trusted/rust", "metadata_pins": "/pins",
                                                 "support_pins": "/support", "source_sha256": "a" * 64}
        native = compiler._case("trusted-definition-driver-build", (0, b"", b"", ELF))
        identity = {"sha256": hashlib.sha256(ELF).hexdigest(), "length": len(ELF)}
        self.fixed = {"driver": dict(identity), "inventory_fixtures": {"driver": dict(identity),
                      "build": {"tools": copy.deepcopy(TOOLS), "cases": {"trusted-definition-driver-build": native}}},
                      "runtime": {"valid": {"tools": copy.deepcopy(TOOLS)}}}

    def run_capture(self, failure=None, fixed=None):
        fake = InstalledDocker(failure)
        with patch.object(capture.probe, "probe_typed_mir", return_value=self.fixed if fixed is None else fixed) as premise, patch.object(
            compiler, "run_trusted_tool", fake
        ), patch.object(compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))) as tools:
            result = capture.capture_installed_mir_projection(**self.arguments, docker="/trusted/docker")
        return result, fake, premise, tools

    def test_admitted_original_members_and_fixture_tested_native_reach_one_installed_root(self):
        result, fake, premise, tools = self.run_capture()
        self.assertEqual(result["source_export_correspondence"], "matched")
        self.assertEqual(result["projection"]["profile"], "installed-codec")
        self.assertEqual(result["capability_verdict"], "not-evaluated")
        self.assertEqual(fake.staged["opt/rust/bin/ver35-definition-driver"], ELF)
        for name, payload in self.source.members.items():
            self.assertEqual(fake.staged["input/codec/" + name], payload)
            self.assertEqual(result["installed_members"][name]["sha256"], hashlib.sha256(payload).hexdigest())
        self.assertEqual(result["declaration"], result["installed_members"]["required_capabilities.json"])
        self.assertEqual(tools.call_args.kwargs, {"input_files": len(self.source.members) + 1,
                         "input_bytes": len(ELF) + sum(map(len, self.source.members.values()))})
        self.assertEqual(premise.call_args.kwargs, {key: self.arguments[key] for key in
                         ("toolchain", "metadata_pins", "support_pins", "source_sha256")} | {"docker": "/trusted/docker"})
        self.assertEqual(result["runtime"]["invocations"]["typed-mir-installed"],
                         ["/opt/rust/bin/ver35-definition-driver", "mir-installed"])

    def test_source_drift_fails_before_compiler_or_fixture_tools(self):
        with patch.object(capture.probe, "probe_typed_mir", side_effect=AssertionError("must not build")):
            for change in ({"package": "other"}, {"version": "0.3.0"}, {"source_revision": "bad"},
                           {"artifact": None}, {"git_dir": "relative"}):
                with self.assertRaises(capture.MirCaptureError):
                    capture.capture_installed_mir_projection(**(self.arguments | change))
            self.source.members["src/lib.rs"] += b"inert export drift"
            self.source.write_artifact()
            with self.assertRaises(capture.MirCaptureError):
                capture.capture_installed_mir_projection(**self.arguments)

    def test_mutable_path_replacement_after_admission_does_not_select_new_bytes(self):
        digest = hashlib.sha256(self.source.artifact.read_bytes()).hexdigest()
        def premise(**kwargs):
            self.source.artifact.write_bytes(b"inert later archive replacement")
            (self.source.repo / "code/packages/rust/wasm-leb128/src/lib.rs").write_bytes(b"inert later checkout replacement")
            return copy.deepcopy(self.fixed)
        fake = InstalledDocker()
        with patch.object(capture.probe, "probe_typed_mir", side_effect=premise), patch.object(compiler, "run_trusted_tool", fake), patch.object(
            compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))
        ):
            result = capture.capture_installed_mir_projection(**self.arguments, docker="/trusted/docker")
        self.assertEqual(result["artifact"]["sha256"], digest)
        self.assertEqual(fake.staged["input/codec/src/lib.rs"], self.source.members["src/lib.rs"])

    def test_failed_fixture_native_identity_context_or_cleanup_cannot_pass(self):
        with patch.object(capture.probe, "probe_typed_mir", side_effect=capture.probe.MirDriverError("fixed refusal")), self.assertRaises(capture.MirCaptureError):
            capture.capture_installed_mir_projection(**self.arguments)
        for field in ("driver", "inventory_fixtures"):
            changed = copy.deepcopy(self.fixed)
            changed[field] = {}
            with self.assertRaises(capture.MirCaptureError):
                self.run_capture(fixed=changed)
        changed = copy.deepcopy(self.fixed)
        changed["inventory_fixtures"]["driver"] = {}
        with self.assertRaises(capture.MirCaptureError):
            self.run_capture(fixed=changed)
        changed = copy.deepcopy(self.fixed)
        changed["runtime"]["valid"]["tools"] = {}
        with self.assertRaises(capture.MirCaptureError):
            self.run_capture(fixed=changed)
        for failure in ("context", "run", "export-status", "framing", "remaining", "identity", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(capture.MirCaptureError):
                self.run_capture(failure)

    def test_closed_installed_profile_and_fixed_cli_privacy(self):
        self.assertNotIn("RUSTC_BOOTSTRAP", compiler._script("typed-mir-installed"))
        with self.assertRaises(compiler.CompilerError):
            compiler._rustc_argv("typed-mir-installed")
        args = [part for key, value in self.arguments.items() for part in ("--" + key.replace("_", "-"), str(value))]
        output = io.StringIO()
        with patch.object(capture, "capture_installed_mir_projection", side_effect=capture.MirCaptureError("fixed refusal")), contextlib.redirect_stdout(output):
            self.assertEqual(capture.main(args), 1)
        self.assertNotIn(str(self.source.repo), output.getvalue())
        with patch.object(capture, "capture_installed_mir_projection", return_value={"eligibility": "not-evaluated"}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(capture.main(args), 0)
        with patch.object(sys, "argv", [capture.__file__, *args[:-1], "invalid"]), contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as error:
            runpy.run_path(capture.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
