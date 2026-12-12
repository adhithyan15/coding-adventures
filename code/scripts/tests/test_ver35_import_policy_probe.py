"""Actual source admission and inert compiler packets for fixed alias roots."""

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
import test_ver35_core_import_policy as policy_data
import test_ver35_extern_projection as packets
import test_ver35_installed_extern_views as views
import ver35_import_policy_probe as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from ver35_process import ToolResult


def packet(control):
    value = policy_data.fixture()
    value["bindings"][1]["alias"] = "original_self"
    index = len(value["inventory"]["definitions"])
    value["inventory"]["definitions"].append({"index": index, "kind": "extern_crate", "parent": 0, "payload": {}})
    name = {"known-std": "std", "core-as-std": "core", "self-as-std": "self"}[control]
    crate = 4 if control == "known-std" else 1 if control == "core-as-std" else 0
    if control == "known-std":
        value["external_crates"].append({"index": 4, "name": "std", "stable_crate_id": "4" * 16})
    value["bindings"].append({"definition": index, "kind": "local-self" if name == "self" else "external",
                              "declared_name": name, "alias": "ver35_policy_std" if name == "std" else "std", "crate": crate})
    return value


class ControlDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            source = self.staged["input/codec/src/lib.rs"]
            control = next(name for name, suffix in probe.SUFFIXES.items() if source.endswith(suffix))
            value = packet(control)
            if self.failure == "alias":
                value["bindings"][-1]["alias"] = "other"
            elif self.failure == "unresolved":
                value["bindings"][-1].update(kind="unresolved", crate=None)
            elif self.failure == "wrong-crate":
                value["bindings"][-1]["crate"] = 1
            elif self.failure == "count":
                value["bindings"].pop()
                value["inventory"]["definitions"].pop()
            elif self.failure == "permitted-policy" and control == "core-as-std":
                value["external_crates"][1]["name"] = "std"
            return ToolResult(0, frame(artifact=packets.encode(value)), b"")
        result = super().__call__(argv, **kwargs)
        if argv[2] == "import":
            self.snapshots.append(dict(self.staged))
        return result


class PolicyProbeTests(unittest.TestCase):
    def setUp(self):
        self.views = views.InstalledViewsTests("test_one_image_two_owned_views_preserve_original_members_without_joining_ids")
        self.views.setUp()
        self.addCleanup(self.views.doCleanups)
        original_packet = policy_data.fixture()
        original_packet["bindings"][1]["alias"] = "original_self"
        self.views.import_packet = packets.encode(original_packet)
        self.arguments = self.views.arguments
        self.base, _, _, _ = self.views.run_capture()

    def capture(self, failure=None, base=None, premise=None, tools=None):
        fake = ControlDocker(failure)
        with patch.object(probe.views, "_capture_admitted_views", side_effect=premise,
                          return_value=self.base if base is None else base) as passed, patch.object(
            probe.compiler, "run_trusted_tool", fake
        ), patch.object(probe.compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k:
                        (dict(RUNTIME), copy.deepcopy(TOOLS if tools is None else tools))):
            result = probe.probe_core_import_policy(**self.arguments, docker="/trusted/docker")
        return result, fake, passed

    def test_three_fixed_roots_preserve_snapshot_and_expected_alias_outcomes(self):
        before = copy.deepcopy(self.views.source.members)
        result, fake, passed = self.capture()
        self.assertEqual(result["capability_verdict"], "not-evaluated")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(list(result["controls"]), list(probe.SUFFIXES))
        self.assertEqual(result["controls"]["known-std"]["policy_outcome"], "expected-known-std-refusal")
        self.assertEqual(result["controls"]["core-as-std"]["policy_outcome"], "baseline-satisfied-data-only")
        self.assertEqual(result["controls"]["self-as-std"]["policy_outcome"], "baseline-satisfied-data-only")
        self.assertEqual(len(fake.snapshots), 3)
        for (name, suffix), snapshot in zip(probe.SUFFIXES.items(), fake.snapshots, strict=True):
            for member, raw in before.items():
                self.assertEqual(snapshot["input/codec/" + member], raw + suffix if member == "src/lib.rs" else raw)
            self.assertEqual(result["controls"][name]["source"]["length"], len(before["src/lib.rs"]) + len(suffix))
            self.assertEqual(result["controls"][name]["original_source"]["length"], len(before["src/lib.rs"]))
        self.assertEqual(self.views.source.members, before)
        self.assertEqual(passed.call_count, 1)

    def test_source_admission_precedes_all_premises_and_later_replacement_cannot_select_bytes(self):
        with patch.object(probe.views, "_capture_admitted_views", side_effect=AssertionError("must not build")), self.assertRaises(probe.PolicyProbeError):
            probe.probe_core_import_policy(**(self.arguments | {"version": "other"}))
        def replaced(*_args, **_kwargs):
            self.views.source.artifact.write_bytes(b"inert replacement")
            (self.views.source.repo / "code/packages/rust/wasm-leb128/src/lib.rs").write_bytes(b"inert replacement")
            return self.base
        _, fake, _ = self.capture(premise=replaced)
        self.assertTrue(fake.snapshots[0]["input/codec/src/lib.rs"].startswith(self.views.source.members["src/lib.rs"]))

    def test_wrong_control_bindings_frames_tools_and_teardown_refuse_whole_probe(self):
        for failure in ("alias", "unresolved", "wrong-crate", "count", "permitted-policy", "run", "framing",
                        "export-status", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.PolicyProbeError):
                self.capture(failure)
        with self.assertRaises(probe.PolicyProbeError):
            self.capture(tools=TOOLS | {"unexpected": True})
        with self.assertRaises(probe.PolicyProbeError):
            self.capture(premise=probe.views.ExternCaptureError("fixed refusal"))

    def test_native_or_stream_drift_and_accidental_policy_acceptance_are_not_expected_refusals(self):
        changed = copy.deepcopy(self.base)
        changed["fixtures"]["driver"]["sha256"] = "0" * 64
        with self.assertRaises(probe.PolicyProbeError):
            self.capture(base=changed)
        with patch.object(probe, "check_core_imports", return_value=None), self.assertRaises(probe.PolicyProbeError):
            self.capture()
        session = probe.compiler._compiler_session
        def drifted(*args, **kwargs):
            result = session(*args, **kwargs)
            result["cases"]["extern-installed"]["streams"]["artifact"]["sha256"] = "0" * 64
            return result
        with patch.object(probe.compiler, "_compiler_session", side_effect=drifted), self.assertRaises(probe.PolicyProbeError):
            self.capture()
        def tool_drifted(*args, **kwargs):
            result = session(*args, **kwargs)
            result["tools"]["unexpected"] = True
            return result
        with patch.object(probe.compiler, "_compiler_session", side_effect=tool_drifted), self.assertRaises(probe.PolicyProbeError):
            self.capture()

    def test_cli_fixed_refusal_and_no_source_or_profile_override(self):
        with self.assertRaises(TypeError):
            probe.probe_core_import_policy(**self.arguments, profile="other")
        args = [part for key, value in self.arguments.items() for part in ("--" + key.replace("_", "-"), str(value))]
        output = io.StringIO()
        with patch.object(probe, "probe_core_import_policy", side_effect=probe.PolicyProbeError("fixed refusal")), contextlib.redirect_stdout(output):
            self.assertEqual(probe.main(args), 1)
        self.assertNotIn(str(self.views.source.repo), output.getvalue())
        self.assertEqual(json.loads(output.getvalue())["eligibility"], "not-evaluated")
        with patch.object(probe, "probe_core_import_policy", return_value={}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(probe.main(args), 0)
        with patch.object(sys, "argv", [probe.__file__, *args[:-1], "invalid"]), contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as error:
            runpy.run_path(probe.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
