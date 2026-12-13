"""Two inert version frames do not measure coverage or authenticate tools."""

from __future__ import annotations

import copy
import hashlib
import json
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_llvm_probe as probe
from test_ver35_compiler_probe import FakeDocker, frame
from test_ver35_driver_probe import RUNTIME, TOOLS
from ver35_llvm_tools import CONTEXT, LLVMToolAsset, LLVMToolsError, LLVMToolsSnapshot
from ver35_process import ToolResult

compiler = probe.compiler
LIBRARY = b"inert matching LLVM library"
ASSETS = {"cov": b"inert llvm-cov", "profdata": b"inert llvm-profdata", "llvm-library": LIBRARY}
CATALOG = json.dumps(CONTEXT | {"schema": "ver35-llvm-tool-snapshot-v1", "assets": {
    role: {"length": len(raw), "sha256": hashlib.sha256(raw).hexdigest()} for role, raw in ASSETS.items()
}}, sort_keys=True, separators=(",", ":")).encode()
SNAPSHOT = LLVMToolsSnapshot(tuple(LLVMToolAsset(role, raw) for role, raw in sorted(ASSETS.items())), CATALOG)


class LLVMDocker(FakeDocker):
    def __call__(self, argv, **kwargs):
        if argv[2] == "run" and self.failure not in ("run", "framing", "export-status"):
            self.calls.append((argv, kwargs))
            output = frame(stdout=compiler.LLVM_VERSION, artifact=b"")
            if self.failure == "wrong-version":
                output = frame(stdout=compiler.LLVM_VERSION.replace(b"23.1.5", b"23.1.4"), artifact=b"")
            return ToolResult(0, output, b"")
        return super().__call__(argv, **kwargs)


class LLVMProbeTests(unittest.TestCase):
    def setUp(self):
        self.arguments = {"toolchain": "/trusted", "llvm_pins": "/pins", "llvm_root": "/auxiliary"}
        self.payloads = dict(RUNTIME) | {probe.LIBRARY: LIBRARY}
        self.tools = copy.deepcopy(TOOLS) | {"/" + probe.LIBRARY: probe._identity(LIBRARY)}

    def capture(self, failure=None):
        fake = LLVMDocker(failure)
        with patch.object(probe, "snapshot_llvm_tools", return_value=SNAPSHOT) as admission, patch.object(
            compiler, "_toolchain_bundle", side_effect=lambda *_a, **_k: (dict(self.payloads), copy.deepcopy(self.tools))
        ) as bundle, patch.object(compiler, "run_trusted_tool", fake):
            result = probe.probe_llvm_versions(**self.arguments, docker="/trusted/docker")
        return result, fake, admission, bundle

    def test_owned_roles_match_single_library_copy_and_two_fixed_isolated_cases(self):
        result, fake, admission, bundle = self.capture()
        admission.assert_called_once_with("/pins", artifact_root="/auxiliary")
        self.assertEqual(bundle.call_args.kwargs, {"input_files": 2, "input_bytes": len(ASSETS["cov"])+len(ASSETS["profdata"]),
                                                 "profile": "trusted-driver-build"})
        self.assertEqual(set(result["cases"]), set(probe.CASES))
        self.assertEqual(result["compiler_library_correspondence"], "exact-admitted-bytes")
        self.assertEqual(result["version_banner"], "expected-observed")
        self.assertEqual(result["measurement_status"], "not-measured")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(fake.staged[probe.LIBRARY], LIBRARY)
        for role in ("cov", "profdata"):
            self.assertEqual(fake.staged[probe.EXECUTABLES[role]], ASSETS[role])
        self.assertEqual(sum(raw == LIBRARY for raw in fake.staged.values()), 1)
        self.assertFalse(any(name.startswith("input/") for name in fake.staged))
        runs = [(argv, kwargs) for argv, kwargs in fake.calls if argv[2] == "run"]
        self.assertEqual(len(runs), 2)
        for argv, kwargs in runs:
            self.assertIn("--read-only", argv)
            self.assertIn("none", argv)
            self.assertIn("65534:65534", argv)
            self.assertNotIn("--mount", argv)
            self.assertEqual(kwargs["max_output"], compiler.MAX_FRAME)
            self.assertNotIn("LLVM_PROFILE_FILE", argv[-1])
        self.assertEqual(fake.calls[-1][0][2:], ["image", "rm", fake.name])

    def test_runtime_version_commands_never_become_compiler_or_profile_capture(self):
        for case, tool in compiler.LLVM_VERSION_RUNS.items():
            self.assertEqual(compiler._profile_argv(case), ("/opt/coverage/bin/" + tool, "--version"))
            script = compiler._script(case)
            self.assertIn("/usr/bin/env LD_LIBRARY_PATH=/opt/rust/lib:", script)
            self.assertNotIn("RUSTC_BOOTSTRAP", script)
            self.assertNotIn("LLVM_PROFILE_FILE", script)
            with self.assertRaises(compiler.CompilerError):
                compiler._rustc_argv(case)
            with self.assertRaises(compiler.CompilerError):
                compiler._script(case, capture="definition-coverage")
        with self.assertRaises(TypeError):
            probe.probe_llvm_versions(**self.arguments, command_override=("other",))

    def test_fixed_banner_status_stderr_and_artifact_are_all_independent_obligations(self):
        for case in probe.CASES:
            valid = (0, compiler.LLVM_VERSION, b"", b"")
            compiler._case(case, valid)
            for changed in ((1, *valid[1:]), (0, valid[1], b"warning", b""), (0, valid[1], b"", b"extra"),
                            (0, valid[1][:-1], b"", b""), (0, b"prefix"+valid[1], b"", b""),
                            (0, valid[1].replace(b"23.1.5", b"23.1.4"), b"", b"")):
                with self.subTest(case=case), self.assertRaises(compiler.CompilerError):
                    compiler._case(case, changed)

    def test_library_payload_and_identity_must_both_match_before_guest(self):
        for mode in ("missing", "bytes", "identity"):
            payloads, tools = copy.deepcopy(self.payloads), copy.deepcopy(self.tools)
            if mode == "missing":
                del self.payloads[probe.LIBRARY]
            elif mode == "bytes":
                self.payloads[probe.LIBRARY] = b"different library"
            else:
                self.tools["/" + probe.LIBRARY]["sha256"] = "b"*64
            with self.subTest(mode=mode), self.assertRaises(probe.LLVMProbeError):
                self.capture()
            self.payloads, self.tools = payloads, tools

    def test_image_reservation_collisions_and_final_stricter_limits_refuse(self):
        self.payloads[probe.EXECUTABLES["cov"]] = b"preexisting role"
        with self.assertRaises(probe.LLVMProbeError):
            self.capture()
        del self.payloads[probe.EXECUTABLES["cov"]]
        for setting, value in (("MAX_FILES", len(self.payloads)), ("MAX_BUNDLE", sum(map(len, self.payloads.values())))):
            with self.subTest(setting=setting), patch.object(compiler, setting, value), self.assertRaises(probe.LLVMProbeError):
                self.capture()

    def test_admission_precedes_any_tool_and_lifecycle_failures_never_measure(self):
        with patch.object(probe, "snapshot_llvm_tools", side_effect=LLVMToolsError("fixed")), patch.object(
            compiler, "_compiler_session", side_effect=AssertionError("admission before tools")
        ), self.assertRaises(probe.LLVMProbeError):
            probe.probe_llvm_versions(**self.arguments)
        for failure in ("wrong-version", "run", "framing", "export-status", "identity", "remaining", "image-rm-status"):
            with self.subTest(failure=failure), self.assertRaises(probe.LLVMProbeError):
                self.capture(failure)


if __name__ == "__main__":
    unittest.main()
