"""One admitted image supports two independent compiler data views, not one proof."""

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
import test_ver35_core_import_policy as policy_data
import test_ver35_export_judge as fixtures
import test_ver35_extern_projection as imports
import test_ver35_source_map as sources
import ver35_installed_extern_views as capture
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from test_ver35_linker_probe import ELF
from ver35_process import ToolResult

compiler = capture.compiler


class ViewDocker(FakeDocker):
    def __init__(self, source, imports, failure=None):
        super().__init__(failure)
        self.source, self.imports = source, imports

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            case = argv[argv.index("--name") + 1].removeprefix(self.name + "-")
            value = json.loads(self.source if case == "source-map-installed" else self.imports)
            if self.failure == "source-bytes" and case == "source-map-installed":
                value["files"][0]["raw_sha256"] = "a" * 64
            elif self.failure == "import-profile" and case == "extern-installed":
                value["profile"] = "fixed-fixture"
            elif self.failure == "import-binding" and case == "extern-installed":
                value["bindings"][0]["crate"] = 99
            return ToolResult(0, frame(artifact=imports.encode(value)), b"")
        return super().__call__(argv, **kwargs)


class InstalledViewsTests(unittest.TestCase):
    def setUp(self):
        self.source = fixtures.JudgeTests("test_real_git_and_archive_correspondence_is_not_eligibility")
        self.source.core_alloc = True
        self.source.setUp()
        self.addCleanup(self.source.doCleanups)
        self.arguments = self.source.arguments | {"toolchain": "/trusted", "metadata_pins": "/pins",
                                                "support_pins": "/support", "source_sha256": "a" * 64}
        _, value = sources.fixture("core-alloc-v1", values=(self.source.members["src/capabilities.rs"], self.source.members["src/lib.rs"]))
        self.source_packet = sources.encode(value)
        self.import_packet = imports.encode(policy_data.fixture())
        identity = {"sha256": hashlib.sha256(ELF).hexdigest(), "length": len(ELF)}
        native = compiler._case("trusted-definition-driver-build", (0, b"", b"", ELF))
        built = {"tools": copy.deepcopy(TOOLS), "cases": {"trusted-definition-driver-build": native}}
        inventory = {"driver": dict(identity), "build": built}
        mir = {"driver": dict(identity), "inventory_fixtures": inventory}
        source = {"driver": dict(identity), "mir_fixtures": mir}
        self.fixed = {"driver": dict(identity), "source_fixtures": source,
                      "runtime": {"valid": {"tools": copy.deepcopy(TOOLS)}}}

    def run_capture(self, failure=None, fixed=None, premise=None):
        fake = ViewDocker(self.source_packet, self.import_packet, failure)
        with patch.object(capture.probe, "probe_extern_driver", side_effect=premise,
                          return_value=self.fixed if fixed is None else fixed) as passed, patch.object(
            compiler, "run_trusted_tool", fake
        ), patch.object(compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))) as tools:
            result = capture.capture_installed_extern_views(**self.arguments, docker="/trusted/docker")
        return result, fake, passed, tools

    def test_one_image_two_owned_views_preserve_original_members_without_joining_ids(self):
        result, fake, passed, tools = self.run_capture()
        self.assertEqual(result["view_relation"], "same-immutable-input-image")
        self.assertEqual(result["compiler_local_ids"], "not-joined")
        self.assertEqual(result["source_map"]["profile"], "core-alloc-v1")
        self.assertEqual(result["extern_projection"]["profile"], "core-alloc-v1")
        self.assertEqual(result["schema"], "ver35-installed-extern-views-diagnostic-v2")
        self.assertEqual(result["extern_projection"]["resolved_std_binding_count"], 0)
        self.assertEqual(result["import_policy"]["projection"], result["extern_projection"]["identity"])
        self.assertEqual(result["import_policy"]["producer_origin"], "not-authenticated")
        self.assertEqual(result["import_policy"]["capability_verdict"], "not-evaluated")
        self.assertEqual(result["capability_verdict"], "not-evaluated")
        self.assertEqual(result["build_receipt"], "not-authenticated")
        commands = [argv[2] for argv, _ in fake.calls]
        self.assertEqual(commands.count("import"), 1)
        self.assertEqual(commands.count("run"), 2)
        self.assertEqual(tools.call_count, 1)
        self.assertEqual(set(result["runtime"]["cases"]), {"source-map-installed", "extern-installed"})
        self.assertEqual(fake.staged["opt/rust/bin/ver35-definition-driver"], ELF)
        for name, raw in self.source.members.items():
            self.assertEqual(fake.staged["input/codec/" + name], raw)
        self.assertEqual(tools.call_args.kwargs, {"input_files": len(self.source.members) + 1,
                         "input_bytes": len(ELF) + sum(map(len, self.source.members.values()))})
        passed.assert_called_once_with(**{key: self.arguments[key] for key in
                                       ("toolchain", "metadata_pins", "support_pins", "source_sha256")}, docker="/trusted/docker")

    def test_source_and_module_refusals_precede_all_native_work(self):
        with patch.object(capture.probe, "probe_extern_driver", side_effect=AssertionError("must not build")):
            for change in ({"package": "other"}, {"version": "0.3.0"}, {"source_revision": "bad"}, {"artifact": None}, {"git_dir": "relative"}):
                with self.assertRaises(capture.ExternCaptureError):
                    capture.capture_installed_extern_views(**(self.arguments | change))
            self.source.members.pop("src/capabilities.rs")
            self.source.write_artifact()
            with self.assertRaises(capture.ExternCaptureError):
                capture.capture_installed_extern_views(**self.arguments)

    def test_later_archive_and_checkout_replacement_does_not_change_either_view_input(self):
        digest = hashlib.sha256(self.source.artifact.read_bytes()).hexdigest()
        def premise(**_kwargs):
            self.source.artifact.write_bytes(b"inert replacement")
            (self.source.repo / "code/packages/rust/wasm-leb128/src/lib.rs").write_bytes(b"inert checkout replacement")
            return copy.deepcopy(self.fixed)
        result, fake, _, _ = self.run_capture(premise=premise)
        self.assertEqual(result["artifact"]["sha256"], digest)
        self.assertEqual(fake.staged["input/codec/src/lib.rs"], self.source.members["src/lib.rs"])

    def test_nested_identity_projection_tools_packets_and_teardown_fail_closed(self):
        with patch.object(capture.probe, "probe_extern_driver", side_effect=capture.probe.ExternProbeError("fixed refusal")), self.assertRaises(capture.ExternCaptureError):
            capture.capture_installed_extern_views(**self.arguments)
        for path in (("driver",), ("source_fixtures", "driver"), ("source_fixtures", "mir_fixtures", "driver"),
                     ("source_fixtures", "mir_fixtures", "inventory_fixtures", "driver"),
                     ("source_fixtures", "mir_fixtures", "inventory_fixtures", "build"), ("runtime", "valid", "tools"),
                     ("source_fixtures", "mir_fixtures", "inventory_fixtures", "build", "cases", "trusted-definition-driver-build", "native_projection")):
            changed = copy.deepcopy(self.fixed)
            node = changed
            for component in path[:-1]:
                node = node[component]
            node[path[-1]] = {}
            with self.assertRaises(capture.ExternCaptureError):
                self.run_capture(fixed=changed)
        for failure in ("source-bytes", "import-profile", "import-binding", "run", "framing", "export-status", "remaining", "identity", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(capture.ExternCaptureError):
                self.run_capture(failure)

    def test_closed_modes_and_cli_privacy(self):
        self.assertEqual(compiler._profile_argv("extern-installed"), ("/opt/rust/bin/ver35-definition-driver", "extern-installed"))
        self.assertNotIn("RUSTC_BOOTSTRAP", compiler._script("extern-installed"))
        with self.assertRaises(compiler.CompilerError):
            compiler._rustc_argv("extern-installed")
        with self.assertRaises(TypeError):
            capture.capture_installed_extern_views(**self.arguments, profile="other")
        args = [part for key, value in self.arguments.items() for part in ("--" + key.replace("_", "-"), str(value))]
        output = io.StringIO()
        with patch.object(capture, "capture_installed_extern_views", side_effect=capture.ExternCaptureError("fixed refusal")), contextlib.redirect_stdout(output):
            self.assertEqual(capture.main(args), 1)
        self.assertNotIn(str(self.source.repo), output.getvalue())
        self.assertEqual(json.loads(output.getvalue())["eligibility"], "not-evaluated")
        with patch.object(capture, "capture_installed_extern_views", return_value={"diagnostic_only": True}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(capture.main(args), 0)
        with patch.object(sys, "argv", [capture.__file__, *args[:-1], "invalid"]), contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as error:
            runpy.run_path(capture.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)

    def test_valid_source_and_compiler_data_cannot_hide_import_policy_violations(self):
        for name in ("std", "unreviewed", "core"):
            value = policy_data.fixture()
            value["external_crates"][1]["name"] = name
            self.import_packet = imports.encode(value)
            with self.assertRaises(capture.ExternCaptureError):
                self.run_capture()
        value = policy_data.fixture()
        value["bindings"][0].update(declared_name="core", alias="benign", crate=2)
        value["external_crates"][1]["name"] = "std"
        self.import_packet = imports.encode(value)
        with self.assertRaises(capture.ExternCaptureError):
            self.run_capture()
        for mutation in ({"kind": "unresolved", "crate": None}, {"declared_name": "std", "crate": 1}):
            value = policy_data.fixture()
            value["bindings"][0].update(mutation)
            self.import_packet = imports.encode(value)
            with self.assertRaises(capture.ExternCaptureError):
                self.run_capture()

    def test_retained_packet_identity_is_readmitted_before_assigning_policy_role(self):
        session = compiler._compiler_session
        def drifted(*args, **kwargs):
            result = session(*args, **kwargs)
            result["cases"]["extern-installed"]["streams"]["artifact"]["sha256"] = "0" * 64
            return result
        with patch.object(compiler, "_compiler_session", side_effect=drifted), self.assertRaises(capture.ExternCaptureError):
            self.run_capture()


if __name__ == "__main__":
    unittest.main()
