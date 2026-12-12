"""Three byte-bound views remain independent and unqualified, never one receipt."""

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
import test_ver35_installed_extern_views as views
import test_ver35_loader_journal as data
import ver35_installed_loader_views as capture
from test_ver35_compiler_probe import frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from ver35_process import ToolResult


def journal(members):
    _, value = data.fixture("core-alloc-v1")
    sources = {"/input/codec/" + name: members[name] for name in ("src/capabilities.rs", "src/lib.rs")}
    value["sources"] = [{"path": path, **data.identity(raw)} for path, raw in sources.items()]
    for row in value["requests"]:
        if row["operation"] == "text":
            row.update(data.identity(sources[capture.loader.ROLE_PATHS["core-alloc-v1"][row["target"]]]))
    return value


class ThreeViewDocker(views.ViewDocker):
    def __init__(self, source, imports, loader, failure=None):
        super().__init__(source, imports, failure)
        self.loader = loader

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            case = argv[argv.index("--name") + 1].removeprefix(self.name + "-")
            if case == "loader-installed":
                self.calls.append((argv, kwargs))
                value = copy.deepcopy(self.loader)
                if self.failure == "loader-bytes":
                    value["sources"][0]["sha256"] = "0" * 64
                elif self.failure == "loader-denied":
                    value["requests"].append({"index": 3, "operation": "binary", "target": "module", "result": "denied",
                                              "length": None, "sha256": None})
                elif self.failure == "loader-cwd":
                    value["requests"] = value["requests"][1:]
                    for index, row in enumerate(value["requests"]):
                        row["index"] = index
                elif self.failure == "loader-budget":
                    value["requests"] += [{"index": index, "operation": "exists", "target": "other", "result": "absent",
                                           "length": None, "sha256": None} for index in range(3, capture.loader.MAX_REQUESTS)]
                    value["budget_exceeded"] = True
                return ToolResult(0, frame(artifact=data.encode(value)), b"")
        return super().__call__(argv, **kwargs)


class InstalledLoaderTests(unittest.TestCase):
    def setUp(self):
        self.views = views.InstalledViewsTests("test_one_image_two_owned_views_preserve_original_members_without_joining_ids")
        self.views.setUp()
        self.addCleanup(self.views.doCleanups)
        self.arguments = self.views.arguments
        self.fixed = {"premises": self.views.fixed, "driver": copy.deepcopy(self.views.fixed["driver"]),
                      "runtime": {"valid": {"tools": copy.deepcopy(TOOLS)}}}

    def run_capture(self, failure=None, fixed=None, premise=None):
        fake = ThreeViewDocker(self.views.source_packet, self.views.import_packet, journal(self.views.source.members), failure)
        with patch.object(capture.probe, "probe_source_loader", side_effect=premise,
                          return_value=self.fixed if fixed is None else fixed) as passed, patch.object(
            capture.compiler, "run_trusted_tool", fake
        ), patch.object(capture.compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))):
            result = capture.capture_installed_loader_views(**self.arguments, docker="/trusted/docker")
        return result, fake, passed

    def test_three_owned_views_share_exact_original_image_and_no_compiler_local_ids(self):
        result, fake, passed = self.run_capture()
        self.assertEqual(result["view_relation"], "same-immutable-input-image")
        self.assertEqual(result["compiler_local_ids"], "not-joined")
        self.assertEqual(result["loader_journal"]["profile"], "core-alloc-v1")
        self.assertEqual(result["loader_journal"]["denied_read_count"], 0)
        self.assertEqual(result["import_policy"]["projection"], result["extern_projection"]["identity"])
        self.assertEqual(result["capability_verdict"], "not-evaluated")
        commands = [argv[2] for argv, _ in fake.calls]
        self.assertEqual(commands.count("import"), 1)
        self.assertEqual(commands.count("run"), 3)
        self.assertEqual(set(result["runtime"]["cases"]), set(capture.CASES))
        for name, raw in self.views.source.members.items():
            self.assertEqual(fake.staged["input/codec/" + name], raw)
        passed.assert_called_once_with(**{key: self.arguments[key] for key in
                                        ("toolchain", "metadata_pins", "support_pins", "source_sha256")}, docker="/trusted/docker")

    def test_source_admission_before_tools_and_later_path_replacement_do_not_change_original_bytes(self):
        with patch.object(capture.probe, "probe_source_loader", side_effect=AssertionError("must not run")), self.assertRaises(capture.LoaderCaptureError):
            capture.capture_installed_loader_views(**(self.arguments | {"version": "other"}))
        digest = hashlib.sha256(self.views.source.artifact.read_bytes()).hexdigest()
        def replaced(**_kwargs):
            self.views.source.artifact.write_bytes(b"inert replacement")
            (self.views.source.repo / "code/packages/rust/wasm-leb128/src/lib.rs").write_bytes(b"inert replacement")
            return self.fixed
        result, fake, _ = self.run_capture(premise=replaced)
        self.assertEqual(result["artifact"]["sha256"], digest)
        self.assertEqual(fake.staged["input/codec/src/lib.rs"], self.views.source.members["src/lib.rs"])

    def test_no_other_view_can_repair_loader_policy_source_native_tool_or_cleanup_faults(self):
        for failure in ("loader-bytes", "loader-denied", "loader-cwd", "loader-budget", "source-bytes", "import-profile",
                        "import-binding", "run", "framing", "export-status", "remaining", "identity", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(capture.LoaderCaptureError):
                self.run_capture(failure)
        value = json.loads(self.views.import_packet)
        value["external_crates"][1]["name"] = "std"
        self.views.import_packet = data.encode(value)
        with self.assertRaises(capture.LoaderCaptureError):
            self.run_capture()

    def test_passed_premise_extra_native_identity_and_retained_streams_are_readmitted(self):
        with self.assertRaises(capture.LoaderCaptureError):
            self.run_capture(premise=capture.probe.LoaderProbeError("fixed refusal"))
        for path in (("driver",), ("premises", "driver"), ("runtime", "valid", "tools")):
            value = copy.deepcopy(self.fixed)
            node = value
            for key in path[:-1]:
                node = node[key]
            node[path[-1]] = {}
            with self.assertRaises(capture.LoaderCaptureError):
                self.run_capture(fixed=value)
        session = capture.compiler._compiler_session
        def drifted(*args, **kwargs):
            result = session(*args, **kwargs)
            result["cases"]["loader-installed"]["streams"]["artifact"]["sha256"] = "0" * 64
            return result
        with patch.object(capture.compiler, "_compiler_session", side_effect=drifted), self.assertRaises(capture.LoaderCaptureError):
            self.run_capture()

    def test_cli_privacy_and_closed_positive_loader_mode(self):
        self.assertEqual(capture.compiler._profile_argv("loader-installed"),
                         ("/opt/rust/bin/ver35-definition-driver", "loader-installed"))
        with self.assertRaises(capture.compiler.CompilerError):
            capture.compiler._rustc_argv("loader-installed")
        with self.assertRaises(TypeError):
            capture.capture_installed_loader_views(**self.arguments, profile="other")
        args = [part for key, value in self.arguments.items() for part in ("--" + key.replace("_", "-"), str(value))]
        output = io.StringIO()
        with patch.object(capture, "capture_installed_loader_views", side_effect=capture.LoaderCaptureError("fixed refusal")), contextlib.redirect_stdout(output):
            self.assertEqual(capture.main(args), 1)
        self.assertNotIn(str(self.views.source.repo), output.getvalue())
        with patch.object(capture, "capture_installed_loader_views", return_value={}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(capture.main(args), 0)
        with patch.object(sys, "argv", [capture.__file__, *args[:-1], "invalid"]), contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as error:
            runpy.run_path(capture.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
