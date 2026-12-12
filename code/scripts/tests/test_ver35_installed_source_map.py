"""Admitted immutable installed bytes precede native source-map composition."""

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
import test_ver35_export_judge as fixtures
import test_ver35_source_map as data
import ver35_installed_source_map as capture
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_linker_probe import ELF
from ver35_process import ToolResult

compiler = capture.compiler


class InstalledDocker(FakeDocker):
    def __init__(self, packet, failure=None):
        super().__init__(failure)
        self.packet = packet

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "export-status", "framing"):
            self.calls.append((argv, kwargs))
            value = json.loads(self.packet)
            if self.failure == "profile":
                value["profile"] = "fixed-fixture"
            elif self.failure == "bytes":
                value["files"][0]["raw_sha256"] = "a" * 64
            return ToolResult(0, frame(artifact=data.encode(value)), b"")
        return super().__call__(argv, **kwargs)


class InstalledSourceMapTests(unittest.TestCase):
    def setUp(self):
        self.source = fixtures.JudgeTests("test_real_git_and_archive_correspondence_is_not_eligibility")
        self.source.core_alloc = True
        self.source.setUp()
        self.addCleanup(self.source.doCleanups)
        self.arguments = self.source.arguments | {"toolchain": "/trusted", "metadata_pins": "/pins",
                                                "support_pins": "/support", "source_sha256": "a" * 64}
        _, value = data.fixture("core-alloc-v1", values=(self.source.members["src/capabilities.rs"], self.source.members["src/lib.rs"]))
        self.packet = data.encode(value)
        identity = {"sha256": hashlib.sha256(ELF).hexdigest(), "length": len(ELF)}
        self.fixed = {"driver": dict(identity), "mir_fixtures": {"driver": dict(identity), "inventory_fixtures": {
                      "driver": dict(identity), "build": {"tools": copy.deepcopy(TOOLS), "cases": {"trusted-definition-driver-build":
                          compiler._case("trusted-definition-driver-build", (0, b"", b"", ELF))}}}},
                      "runtime": {"valid": {"tools": copy.deepcopy(TOOLS)}}}

    def run_capture(self, failure=None, fixed=None, premise=None):
        fake = InstalledDocker(self.packet, failure)
        with patch.object(capture.probe, "probe_source_map", side_effect=premise,
                          return_value=self.fixed if fixed is None else fixed) as passed, patch.object(
            compiler, "run_trusted_tool", fake
        ), patch.object(compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))) as tools:
            result = capture.capture_installed_source_map(**self.arguments, docker="/trusted/docker")
        return result, fake, passed, tools

    def test_exact_admitted_core_members_and_passed_native_reach_one_installed_root(self):
        result, fake, passed, tools = self.run_capture()
        self.assertEqual(result["source_map"]["profile"], "core-alloc-v1")
        self.assertEqual(result["source_map"]["local_source_correspondence"], "matched-data-only")
        self.assertEqual(result["capability_verdict"], "not-evaluated")
        self.assertEqual(result["build_receipt"], "not-authenticated")
        self.assertEqual(fake.staged["opt/rust/bin/ver35-definition-driver"], ELF)
        for name, raw in self.source.members.items():
            self.assertEqual(fake.staged["input/codec/" + name], raw)
            self.assertEqual(result["installed_members"][name]["sha256"], hashlib.sha256(raw).hexdigest())
        self.assertEqual(result["declaration"], result["installed_members"]["required_capabilities.json"])
        self.assertEqual(result["runtime"]["invocations"]["source-map-installed"],
                         ["/opt/rust/bin/ver35-definition-driver", "source-installed"])
        self.assertEqual(tools.call_args.kwargs, {"input_files": len(self.source.members) + 1,
                         "input_bytes": len(ELF) + sum(map(len, self.source.members.values()))})
        passed.assert_called_once_with(**{key: self.arguments[key] for key in
                                       ("toolchain", "metadata_pins", "support_pins", "source_sha256")}, docker="/trusted/docker")

    def test_profile_source_and_module_refusals_precede_all_fixture_tools(self):
        with patch.object(capture.probe, "probe_source_map", side_effect=AssertionError("must not build")):
            for change in ({"package": "other"}, {"version": "0.3.0"}, {"source_revision": "bad"}, {"artifact": None}, {"git_dir": "relative"}):
                with self.assertRaises(capture.SourceMapCaptureError):
                    capture.capture_installed_source_map(**(self.arguments | change))
            self.source.members.pop("src/capabilities.rs")
            self.source.write_artifact()
            with self.assertRaises(capture.SourceMapCaptureError):
                capture.capture_installed_source_map(**self.arguments)

    def test_later_archive_and_checkout_replacement_do_not_replace_checked_bytes(self):
        digest = hashlib.sha256(self.source.artifact.read_bytes()).hexdigest()
        def premise(**_kwargs):
            self.source.artifact.write_bytes(b"inert replacement")
            (self.source.repo / "code/packages/rust/wasm-leb128/src/lib.rs").write_bytes(b"inert checkout replacement")
            return copy.deepcopy(self.fixed)
        result, fake, _, _ = self.run_capture(premise=premise)
        self.assertEqual(result["artifact"]["sha256"], digest)
        self.assertEqual(fake.staged["input/codec/src/lib.rs"], self.source.members["src/lib.rs"])

    def test_native_report_identity_projection_context_and_cleanup_fail_closed(self):
        with patch.object(capture.probe, "probe_source_map", side_effect=capture.probe.SourceProbeError("fixed refusal")), self.assertRaises(capture.SourceMapCaptureError):
            capture.capture_installed_source_map(**self.arguments)
        for path in (("driver",), ("mir_fixtures", "driver"), ("mir_fixtures", "inventory_fixtures", "driver"),
                     ("mir_fixtures", "inventory_fixtures", "build"), ("runtime", "valid", "tools"),
                     ("mir_fixtures", "inventory_fixtures", "build", "cases", "trusted-definition-driver-build", "native_projection")):
            changed = copy.deepcopy(self.fixed)
            node = changed
            for component in path[:-1]:
                node = node[component]
            node[path[-1]] = {}
            with self.assertRaises(capture.SourceMapCaptureError):
                self.run_capture(fixed=changed)
        for failure in ("profile", "bytes", "run", "export-status", "framing", "remaining", "identity", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(capture.SourceMapCaptureError):
                self.run_capture(failure)

    def test_fixed_installed_mode_and_cli_never_expose_source_overrides_or_raw_paths(self):
        self.assertNotIn("RUSTC_BOOTSTRAP", compiler._script("source-map-installed"))
        with self.assertRaises(compiler.CompilerError):
            compiler._rustc_argv("source-map-installed")
        with self.assertRaises(TypeError):
            capture.capture_installed_source_map(**self.arguments, core_alloc=False)
        args = [part for key, value in self.arguments.items() for part in ("--" + key.replace("_", "-"), str(value))]
        output = io.StringIO()
        with patch.object(capture, "capture_installed_source_map", side_effect=capture.SourceMapCaptureError("fixed refusal")), contextlib.redirect_stdout(output):
            self.assertEqual(capture.main(args), 1)
        self.assertNotIn(str(self.source.repo), output.getvalue())
        self.assertEqual(json.loads(output.getvalue())["eligibility"], "not-evaluated")
        with patch.object(capture, "capture_installed_source_map", return_value={"diagnostic_only": True}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(capture.main(args), 0)
        with patch.object(sys, "argv", [capture.__file__, *args[:-1], "invalid"]), contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as error:
            runpy.run_path(capture.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
