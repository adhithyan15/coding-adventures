"""Four separately admitted views cannot repair another view's refusal."""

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
import test_ver35_installed_loader_views as prior
import test_ver35_use_projection as data
import ver35_installed_use_views as capture
from test_ver35_compiler_probe import frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from ver35_process import ToolResult


class FourViewDocker(prior.ThreeViewDocker):
    def __init__(self, source, imports, loader, use, failure=None):
        super().__init__(source, imports, loader, failure)
        self.use = use

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            case = argv[argv.index("--name") + 1].removeprefix(self.name + "-")
            if case == "use-installed":
                self.calls.append((argv, kwargs))
                value = copy.deepcopy(self.use)
                if self.failure == "use-context":
                    value["profile"] = "fixed-fixture"
                elif self.failure == "use-std":
                    value["extern_projection"]["external_crates"][1]["name"] = "std"
                elif self.failure == "use-reference":
                    value["uses"][0]["namespaces"]["type"]["crate"] = 999
                return ToolResult(0, frame(artifact=data.data.encode(value)), b"")
        return super().__call__(argv, **kwargs)


class InstalledUseTests(unittest.TestCase):
    def setUp(self):
        self.loader = prior.InstalledLoaderTests("test_three_owned_views_share_exact_original_image_and_no_compiler_local_ids")
        self.loader.setUp()
        self.addCleanup(self.loader.doCleanups)
        self.views = self.loader.views
        self.arguments = self.loader.arguments
        self.fixed = {"premises": self.loader.fixed, "driver": dict(self.loader.fixed["driver"]),
                      "runtime": {"valid": {"tools": copy.deepcopy(TOOLS)}}}
        self.use_packet = data.fixture("core-alloc-v1")
        self.use_packet["extern_projection"] = json.loads(self.views.import_packet)

    def run_capture(self, failure=None, fixed=None, premise=None):
        fake = FourViewDocker(self.views.source_packet, self.views.import_packet,
                              prior.journal(self.views.source.members), self.use_packet, failure)
        with patch.object(capture.probe, "probe_use_driver", side_effect=premise,
                          return_value=self.fixed if fixed is None else fixed) as passed, patch.object(
            capture.compiler, "run_trusted_tool", fake
        ), patch.object(capture.compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))):
            result = capture.capture_installed_use_views(**self.arguments, docker="/trusted/docker")
        return result, fake, passed

    def test_four_independent_views_share_original_image_without_joining_ids(self):
        result, fake, passed = self.run_capture()
        self.assertEqual(result["view_relation"], "same-immutable-input-image")
        self.assertEqual(result["compiler_local_ids"], "not-joined")
        self.assertEqual(result["capability_verdict"], "not-evaluated")
        self.assertEqual(result["use_projection"]["unknown_namespace_count"], 1)
        self.assertEqual(result["use_projection"]["profile"], "core-alloc-v1")
        self.assertEqual(result["use_import_policy"]["projection"],
                         capture.uses.decode_use_projection(data.data.encode(self.use_packet),
                                                           profile="core-alloc-v1").extern_projection.describe()["identity"])
        commands = [argv[2] for argv, _ in fake.calls]
        self.assertEqual(commands.count("import"), 1)
        self.assertEqual(commands.count("run"), 4)
        self.assertEqual(set(result["runtime"]["cases"]), set(capture.CASES))
        for name, raw in self.views.source.members.items():
            self.assertEqual(fake.staged["input/codec/" + name], raw)
        passed.assert_called_once_with(**{key: self.arguments[key] for key in
                                        ("toolchain", "metadata_pins", "support_pins", "source_sha256")}, docker="/trusted/docker")

    def test_source_admission_precedes_tools_and_retains_original_bytes(self):
        with patch.object(capture.probe, "probe_use_driver", side_effect=AssertionError("must not run")), self.assertRaises(capture.UseCaptureError):
            capture.capture_installed_use_views(**(self.arguments | {"version": "other"}))
        digest = hashlib.sha256(self.views.source.artifact.read_bytes()).hexdigest()
        def replaced(**_kwargs):
            self.views.source.artifact.write_bytes(b"inert replacement")
            (self.views.source.repo / "code/packages/rust/wasm-leb128/src/lib.rs").write_bytes(b"inert replacement")
            return self.fixed
        result, fake, _ = self.run_capture(premise=replaced)
        self.assertEqual(result["artifact"]["sha256"], digest)
        self.assertEqual(fake.staged["input/codec/src/lib.rs"], self.views.source.members["src/lib.rs"])

    def test_each_data_view_and_its_own_nested_import_policy_must_pass(self):
        for failure in ("use-context", "use-std", "use-reference", "loader-bytes", "loader-denied", "loader-cwd",
                        "loader-budget", "source-bytes", "import-profile", "import-binding", "run", "framing",
                        "export-status", "remaining", "identity", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(capture.UseCaptureError):
                self.run_capture(failure)

    def test_all_native_coordinator_identities_tools_and_streams_are_readmitted(self):
        for path in (("driver",), ("premises", "driver"), ("premises", "premises", "driver")):
            changed = copy.deepcopy(self.fixed)
            target = changed
            for key in path:
                target = target[key]
            target["sha256"] = "0" * 64
            with self.subTest(path=path), self.assertRaises(capture.UseCaptureError):
                self.run_capture(fixed=changed)
        with self.assertRaises(capture.UseCaptureError):
            self.run_capture(premise=capture.probe.UseProbeError("fixed refusal"))
        session = capture.compiler._compiler_session
        for part in ("stream", "tools"):
            def drifted(*args, part=part, **kwargs):
                result = session(*args, **kwargs)
                if part == "stream":
                    result["cases"]["use-installed"]["streams"]["artifact"]["sha256"] = "0" * 64
                else:
                    result["tools"]["unexpected"] = True
                return result
            with patch.object(capture.compiler, "_compiler_session", side_effect=drifted), self.assertRaises(capture.UseCaptureError):
                self.run_capture()

    def test_cli_closed_mode_and_fixed_partial_refusal(self):
        self.assertEqual(capture.compiler._profile_argv("use-installed"),
                         ("/opt/rust/bin/ver35-definition-driver", "use-installed"))
        with self.assertRaises(capture.compiler.CompilerError):
            capture.compiler._rustc_argv("use-installed")
        with self.assertRaises(TypeError):
            capture.capture_installed_use_views(**self.arguments, profile="other")
        args = [part for key, value in self.arguments.items() for part in ("--" + key.replace("_", "-"), str(value))]
        output = io.StringIO()
        with patch.object(capture, "capture_installed_use_views", side_effect=capture.UseCaptureError("fixed refusal")), contextlib.redirect_stdout(output):
            self.assertEqual(capture.main(args), 1)
        self.assertNotIn(str(self.views.source.repo), output.getvalue())
        with patch.object(capture, "capture_installed_use_views", return_value={}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(capture.main(args), 0)
        with patch.object(sys, "argv", [capture.__file__, *args[:-1], "invalid"]), contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as error:
            runpy.run_path(capture.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
