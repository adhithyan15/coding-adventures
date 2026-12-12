"""Inert journals cannot replace actual fixed native loader fixture runs."""

import contextlib
import copy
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
import ver35_loader_probe as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from ver35_process import ToolResult


def journal(staged, case):
    sources = {path: staged[path.lstrip("/")] for path in probe.loader.PROFILES["fixed-fixture"][1]}
    _, value = data.fixture()
    value["sources"] = [{"path": path, **data.identity(raw)} for path, raw in sources.items()]
    for row in value["requests"]:
        if row["operation"] == "text":
            row.update(data.identity(sources[probe.loader.ROLE_PATHS["fixed-fixture"][row["target"]]]))
    if case in probe.DENIALS:
        operation, target = probe.DENIALS[case]
        value["requests"].append({"index": 3, "operation": operation, "target": target, "result": "denied",
                                  "length": None, "sha256": None})
    if case == "budget":
        value["requests"] += [{"index": index, "operation": "exists", "target": "other", "result": "absent",
                               "length": None, "sha256": None} for index in range(3, probe.loader.MAX_REQUESTS)]
        value["budget_exceeded"] = True
    return value


class LoaderDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            case = argv[argv.index("--name") + 1].removeprefix(self.name + "-loader-")
            if case == "source-budget":
                output = frame(11, stderr=probe.REFUSAL, artifact=b"")
            else:
                value = journal(self.staged, case)
                if self.failure == "bytes":
                    value["sources"][0]["sha256"] = "0" * 64
                elif self.failure == "denial" and case == "text-denied":
                    value["requests"][-1]["operation"] = "binary"
                elif self.failure == "false-budget" and case == "budget":
                    value["budget_exceeded"] = False
                elif self.failure == "unexpected-denial" and case == "valid":
                    value["requests"].append({"index": 3, "operation": "binary", "target": "other", "result": "denied",
                                              "length": None, "sha256": None})
                status = 0 if case == "valid" else 1
                output = frame(status, stderr=b"" if status == 0 else b"inert compiler error", artifact=data.encode(value))
            return ToolResult(0, output, b"")
        result = super().__call__(argv, **kwargs)
        if argv[2] == "import":
            self.snapshots.append(dict(self.staged))
        return result


class LoaderProbeTests(unittest.TestCase):
    def setUp(self):
        self.views = views.InstalledViewsTests("test_one_image_two_owned_views_preserve_original_members_without_joining_ids")
        self.views.setUp()
        self.addCleanup(self.views.doCleanups)
        self.fixed = self.views.fixed
        self.arguments = {key: self.views.arguments[key] for key in ("toolchain", "metadata_pins", "support_pins", "source_sha256")}

    def capture(self, failure=None, fixed=None, premise=None):
        fake = LoaderDocker(failure)
        with patch.object(probe.prior, "probe_extern_driver", side_effect=premise,
                          return_value=self.fixed if fixed is None else fixed) as passed, patch.object(
            probe.compiler, "run_trusted_tool", fake
        ), patch.object(probe.compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(RUNTIME), copy.deepcopy(TOOLS))):
            result = probe.probe_source_loader(**self.arguments, docker="/trusted/docker")
        return result, fake, passed

    def test_all_seven_fixed_sources_and_passed_driver_reach_isolated_roots(self):
        result, fake, passed = self.capture()
        self.assertEqual(len(fake.snapshots), 7)
        self.assertEqual(result["capability_verdict"], "not-evaluated")
        self.assertEqual(list(result["runtime"]), list(probe.FIXTURES))
        self.assertTrue(result["journals"]["budget"]["budget_exceeded"])
        for (case, source), snapshot in zip(probe.FIXTURES.items(), fake.snapshots, strict=True):
            self.assertEqual(snapshot["input/source-fixture.rs"], source)
            self.assertEqual(snapshot["input/source_module.rs"], probe.MODULE)
            self.assertEqual(snapshot["input/ver35-denied.rs"], probe.DENIED)
            self.assertEqual(probe.compiler._profile_argv("loader-" + case),
                             ("/opt/rust/bin/ver35-definition-driver", "loader-fixture"))
            self.assertNotIn("RUSTC_BOOTSTRAP", probe.compiler._script("loader-" + case))
        passed.assert_called_once_with(**self.arguments, docker="/trusted/docker")
        with self.assertRaises(TypeError):
            probe.probe_source_loader(**self.arguments, source_override=b"other")

    def test_wrong_observations_runtime_faults_and_scoped_cleanup_refuse(self):
        for failure in ("bytes", "denial", "false-budget", "unexpected-denial", "run", "framing",
                        "export-status", "remaining", "identity", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.LoaderProbeError):
                self.capture(failure)
        with self.assertRaises(probe.LoaderProbeError):
            self.capture(premise=probe.prior.ExternProbeError("fixed refusal"))
        changed = copy.deepcopy(self.fixed)
        changed["driver"]["sha256"] = "0" * 64
        with self.assertRaises(probe.LoaderProbeError):
            self.capture(fixed=changed)

    def test_frame_status_and_diagnostics_cannot_stand_in_for_a_denied_request(self):
        for case in probe.FIXTURES:
            profile = "loader-" + case
            for wrong in ((139, b"", b"error", b"{}\n"), (0, b"extra", b"", b"{}\n"),
                          (1, b"", b"", b"{}\n"), (11, b"", probe.REFUSAL, b"extra")):
                with self.assertRaises(probe.compiler.CompilerError):
                    probe.compiler._case(profile, wrong)
        with self.assertRaises(probe.compiler.CompilerError):
            probe.compiler._rustc_argv("loader-valid")

    def test_stream_and_complete_tool_context_drift_are_refused(self):
        session = probe.compiler._compiler_session
        for part in ("stream", "tools"):
            def drifted(*args, part=part, **kwargs):
                result = session(*args, **kwargs)
                if part == "stream":
                    result["cases"][args[2][0]]["streams"]["artifact"]["sha256"] = "0" * 64
                else:
                    result["tools"]["unexpected"] = True
                return result
            with patch.object(probe.compiler, "_compiler_session", side_effect=drifted), self.assertRaises(probe.LoaderProbeError):
                self.capture()

    def test_cli_returns_fixed_partial_states_without_local_data(self):
        args = [part for key, value in self.arguments.items() for part in ("--" + key.replace("_", "-"), str(value))]
        output = io.StringIO()
        with patch.object(probe, "probe_source_loader", side_effect=probe.LoaderProbeError("fixed refusal")), contextlib.redirect_stdout(output):
            self.assertEqual(probe.main(args), 1)
        self.assertEqual(json.loads(output.getvalue())["eligibility"], "not-evaluated")
        with patch.object(probe, "probe_source_loader", return_value={}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(probe.main(args), 0)
        with patch.object(sys, "argv", [probe.__file__, *args]), contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as error:
            runpy.run_path(probe.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
