"""Real data admission, inert support bytes and fake isolated guest tools."""

from __future__ import annotations

import contextlib
import hashlib
import io
import json
import runpy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_export_judge as archive_fixtures
import test_ver35_validator_support as support_fixtures
import ver35_installed_validator as validator
from test_ver35_compiler_probe import ARTIFACT, FakeDocker, frame
from test_ver35_linker_probe import ELF
from ver35_process import ToolResult

compiler = validator.compiler


class ValidatorDocker(FakeDocker):
    def __init__(self, failure=None):
        super().__init__(failure)
        self.snapshots = []

    def __call__(self, argv, **kwargs):
        args = argv[2:]
        if args[0] == "run" and args[args.index("--name")+1].endswith("-installed-validator"):
            self.calls.append((argv, kwargs))
            if self.failure == "native-status":
                return ToolResult(0, frame(1, stderr=b"deliberate missing extern", artifact=b""), b"")
            output = b"not ELF" if self.failure == "native-format" else ELF
            return ToolResult(0, frame(artifact=output), b"")
        result = super().__call__(argv, **kwargs)
        if args[0] == "import":
            self.snapshots.append(dict(self.staged))
        return result


class ValidatorTests(unittest.TestCase):
    def setUp(self):
        self.archive = archive_fixtures.JudgeTests("test_real_git_and_archive_correspondence_is_not_eligibility")
        self.archive.setUp()
        self.addCleanup(self.archive.doCleanups)
        self.support = support_fixtures.SupportTests()
        self.support.setUp()
        self.addCleanup(self.support.doCleanups)
        self.arguments = self.archive.arguments | {"toolchain": "/trusted/rust", "support_pins": self.support.pins}

    def capture(self, failure=None):
        fake = ValidatorDocker(failure)
        with patch.object(compiler, "run_trusted_tool", fake), patch.object(
            compiler, "_toolchain_bundle", return_value=({"usr/bin/env": b"inert trusted tool"}, {})
        ), patch.object(validator.linker, "_linker_tools_bundle", return_value=({"usr/bin/cc": b"inert trusted driver"}, {})):
            return validator.link_installed_validator(**self.arguments, docker="/trusted/docker"), fake

    def test_exact_installed_output_and_support_roles_cross_separate_guests(self):
        result, fake = self.capture()
        self.assertEqual(len(fake.snapshots), 2)
        first, second = fake.snapshots
        self.assertEqual(first["input/codec/src/lib.rs"], self.archive.members["src/lib.rs"])
        self.assertEqual(second["input/installed/libwasm_leb128.rlib"], ARTIFACT)
        self.assertEqual(second["input/validator/required_capabilities.json"], self.archive.members["required_capabilities.json"])
        self.assertEqual(second["input/validator/tests/runtime_capability.rs"], self.support.harness.read_bytes())
        self.assertNotIn("input/native.rs", second)
        self.assertFalse(any(name.startswith("input/codec/") for name in second))
        for asset in self.support.capture().libraries:
            destination = ("input/validator/libcapability_runtime_conformance.rlib" if asset.role == "capability_runtime_conformance"
                           else "input/validator-libs/"+asset.filename)
            self.assertEqual(second[destination], asset.payload)
            self.assertEqual(result["link_inputs"][destination]["sha256"], hashlib.sha256(asset.payload).hexdigest())
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(result["build_receipt"], "not-authenticated")
        self.assertEqual(result["support"]["source_binding"], "not-established")
        self.assertEqual(result["link"]["cases"]["installed-validator"]["native_projection"]["sha256"], hashlib.sha256(ELF).hexdigest())
        runs = [(argv, options) for argv, options in fake.calls if argv[2] == "run"]
        self.assertEqual([options["max_output"] for _, options in runs], [compiler.MAX_FRAME, 12*1024*1024])

    def test_admission_and_support_drift_refuse_before_any_guest_tool(self):
        with patch.object(compiler, "_compiler_session", side_effect=AssertionError("no guest tools")):
            for change in ({"package": "outside"}, {"version": "9.0.0"}, {"artifact": None}):
                with self.subTest(change=change), self.assertRaises(validator.ValidatorError):
                    validator.link_installed_validator(**(self.arguments | change))
            self.support.harness.write_bytes(b"inert drift")
            with self.assertRaises(validator.ValidatorError):
                validator.link_installed_validator(**self.arguments)

    def test_captured_archive_and_support_survive_path_replacement(self):
        snapshot = self.support.capture()
        original = validator.installed._admit_codec

        def admit(**arguments):
            admitted = original(**arguments)
            self.archive.artifact.write_bytes(b"inert replacement")
            return admitted

        with patch.object(validator.installed, "_admit_codec", side_effect=admit), patch.object(
            validator, "snapshot_validator_support", return_value=snapshot
        ):
            result, fake = self.capture()
        self.assertEqual(fake.snapshots[1]["input/validator/tests/runtime_capability.rs"], snapshot.harness)
        self.assertEqual(result["source_export_correspondence"], "matched")

    def test_fixed_link_profile_and_larger_frame_never_widen_old_profiles(self):
        argv = compiler._rustc_argv("installed-validator")
        for item in ("--crate-type=bin", "linker-features=-lld", "link-arg=-fuse-ld=bfd", "strip=symbols",
                     "wasm_leb128=/input/installed/libwasm_leb128.rlib",
                     "capability_runtime_conformance=/input/validator/libcapability_runtime_conformance.rlib",
                     "dependency=/input/validator-libs"):
            self.assertIn(item, argv)
        self.assertEqual(argv[-3:], ("/input/validator/tests/runtime_capability.rs", "-o", "/out/codec-validator"))
        large = frame(artifact=b"inert"*150000)
        with self.assertRaises(compiler.CompilerError):
            compiler.decode_compiler_frame(large)
        self.assertEqual(compiler.decode_compiler_frame(large, profile="installed-validator")[-1], b"inert"*150000)
        for profile in ("unknown", None, []):
            with self.subTest(profile=profile), self.assertRaises(compiler.CompilerError):
                compiler.decode_compiler_frame(b"", profile=profile)
        for payload in (b"x"*(12*1024*1024+1), frame(artifact=b"x"*(8*1024*1024+1))):
            with self.assertRaises(compiler.CompilerError):
                compiler.decode_compiler_frame(payload, profile="installed-validator")

    def test_stage_collision_and_reserved_budgets_refuse(self):
        snapshot = self.support.capture()
        for initial, count, size in [({"input/installed/libwasm_leb128.rlib": b"collision"},256,compiler.MAX_BUNDLE),
                                     ({},1,compiler.MAX_BUNDLE), ({},256,1)]:
            with self.subTest(initial=initial), patch.object(validator.linker, "_linker_tools_bundle", return_value=(initial, {})), patch.object(
                compiler, "MAX_FILES", count
            ), patch.object(compiler, "MAX_BUNDLE", size), self.assertRaises(compiler.CompilerError):
                validator._stage("/trusted", lambda *args: None, ARTIFACT, b"{}", snapshot)

    def test_guest_failure_or_invalid_output_never_yields_link_success(self):
        for failure in ("run", "framing", "remaining", "image-rm-status", "native-status", "native-format"):
            with self.subTest(failure=failure), self.assertRaises(validator.ValidatorError):
                self.capture(failure)

    def test_cli_is_unqualified_and_refusals_do_not_expose_paths(self):
        args = [word for name, value in self.arguments.items() for word in ("--"+name.replace("_","-"),str(value))]
        with patch.object(validator, "link_installed_validator", side_effect=validator.ValidatorError("fixed refusal")), contextlib.redirect_stdout(
            io.StringIO()
        ) as output:
            self.assertEqual(validator.main(args), 1)
        self.assertEqual(json.loads(output.getvalue())["eligibility"], "not-evaluated")
        self.assertNotIn(str(self.archive.repo), output.getvalue())
        with patch.object(validator, "link_installed_validator", return_value={"diagnostic_only":True}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(validator.main(args),0)
        args[1] = "unsupported"
        with patch.object(sys,"argv",[validator.__file__,*args]), contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as error:
            runpy.run_path(validator.__file__,run_name="__main__")
        self.assertEqual(error.exception.code,1)


if __name__ == "__main__":
    unittest.main()
