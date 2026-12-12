"""Harmless real Git/archive admission plus fake isolated compiler lifecycle."""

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
import test_ver35_export_judge as fixtures
import ver35_installed_compile as installed
from test_ver35_compiler_probe import ARTIFACT, FakeDocker

compiler = installed.compiler


class InstalledTests(unittest.TestCase):
    def setUp(self):
        self.fixture = fixtures.JudgeTests("test_real_git_and_archive_correspondence_is_not_eligibility")
        self.fixture.setUp()
        self.addCleanup(self.fixture.doCleanups)
        self.arguments = self.fixture.arguments | {"toolchain": "/trusted/toolchain"}

    def capture(self, failure=None):
        fake = FakeDocker(failure)
        with patch.object(compiler, "run_trusted_tool", fake), patch.object(
            compiler, "_toolchain_bundle", return_value=({"usr/bin/env": b"inert trusted tool"}, {})
        ):
            return installed.compile_installed_codec(**self.arguments, docker="/trusted/docker"), fake

    def test_actual_git_export_is_staged_and_only_fixed_compilation_runs(self):
        # Dirty checkout text is not selected source. Nothing here is executed.
        (self.fixture.repo / "code/packages/rust/wasm-leb128/src/lib.rs").write_bytes(b"inert checkout drift")
        result, fake = self.capture()
        self.assertEqual(result["source_revision"], self.fixture.revision)
        self.assertEqual(result["source_export_correspondence"], "matched")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(result["build_receipt"], "not-authenticated")
        self.assertEqual(set(result["cases"]), {"installed-codec"})
        self.assertEqual(set(result["installed_members"]), set(self.fixture.members))
        for name, payload in self.fixture.members.items():
            self.assertEqual(fake.staged["input/codec/" + name], payload)
            self.assertEqual(result["installed_members"][name]["sha256"], hashlib.sha256(payload).hexdigest())
        self.assertNotIn("input/valid.rs", fake.staged)
        self.assertEqual(result["declaration"], result["installed_members"]["required_capabilities.json"])
        invocation = result["invocations"]["installed-codec"]
        self.assertEqual(invocation[invocation.index("--crate-name")+1], "wasm_leb128")
        self.assertEqual(invocation[-3:], ["/input/codec/src/lib.rs", "-o", "/out/codec.rlib"])
        self.assertEqual([args[2:] for args, _ in fake.calls][-1], ["image", "rm", fake.name])

    def test_unknown_or_drifting_admission_never_reaches_compiler_tools(self):
        with patch.object(compiler, "_compiler_session", side_effect=AssertionError("must not build")):
            for change in [{"package": "code/packages/rust/other"}, {"version": "001.2.0"}, {"version": "0.3.0"},
                           {"source_revision": "bad"}, {"source_revision": "b"*40}, {"artifact": None}, {"git_dir": "relative"}]:
                with self.subTest(change=change), self.assertRaises(installed.InstalledCompileError):
                    installed.compile_installed_codec(**(self.arguments | change))
            self.fixture.members["src/lib.rs"] += b"inert drift"
            self.fixture.write_artifact()
            with self.assertRaises(installed.InstalledCompileError):
                installed.compile_installed_codec(**self.arguments)
            self.fixture.artifact.write_bytes(b"not an archive")
            with self.assertRaises(installed.InstalledCompileError):
                installed.compile_installed_codec(**self.arguments)

    def test_core_alloc_admission_is_explicit_and_has_no_legacy_fallback(self):
        core = fixtures.JudgeTests("test_real_git_and_archive_correspondence_is_not_eligibility")
        core.core_alloc = True
        core.setUp()
        self.addCleanup(core.doCleanups)
        inspected, members = installed._admit_codec(**core.arguments, core_alloc=True)
        self.assertEqual(len(inspected.members), 17)
        self.assertEqual(members, core.members)
        with self.assertRaises(installed.InstalledCompileError):
            installed._admit_codec(**core.arguments)
        with self.assertRaises(installed.InstalledCompileError):
            installed._admit_codec(**self.fixture.arguments, core_alloc=True)
        for selector in [None, 0, 1, "true", [], {}]:
            with self.subTest(selector=selector), patch.object(
                installed, "inspect_artifact", side_effect=AssertionError("must not read")
            ), patch.object(installed, "GitObjects", side_effect=AssertionError("must not launch")), self.assertRaisesRegex(
                installed.InstalledCompileError, "selector"
            ):
                installed._admit_codec(**core.arguments, core_alloc=selector)
        core.members["src/capabilities.rs"] += b"drift"
        core.write_artifact()
        with self.assertRaises(installed.InstalledCompileError):
            installed._admit_codec(**core.arguments, core_alloc=True)

    def test_one_inspected_snapshot_survives_later_path_changes(self):
        original_digest = hashlib.sha256(self.fixture.artifact.read_bytes()).hexdigest()

        def session(root, bundle, profiles, *, docker=None):
            self.fixture.artifact.write_bytes(b"inert replacement after inspection")
            with patch.object(compiler, "_toolchain_bundle", return_value=({}, {})) as tools:
                payloads, _ = bundle(root, lambda *args: self.fail("no real host tools"))
            self.assertEqual(profiles, ("installed-codec",))
            self.assertEqual(payloads["input/codec/src/lib.rs"], self.fixture.members["src/lib.rs"])
            tools.assert_called_once()
            self.assertEqual(tools.call_args.kwargs["input_files"], len(self.fixture.members))
            self.assertEqual(tools.call_args.kwargs["input_bytes"], sum(map(len, self.fixture.members.values())))
            return {"image": "fixture", "tools": {}, "cases": {
                "installed-codec": compiler._case("installed-codec", (0, b"", b"", ARTIFACT))
            }, "invocations": {"installed-codec": list(compiler._rustc_argv("installed-codec"))}}

        with patch.object(compiler, "_compiler_session", side_effect=session):
            result = installed.compile_installed_codec(**self.arguments)
        self.assertEqual(result["artifact"]["sha256"], original_digest)
        self.assertNotEqual(result["artifact"]["sha256"], hashlib.sha256(self.fixture.artifact.read_bytes()).hexdigest())

    def test_staging_budgets_paths_and_collisions_refuse(self):
        for payloads, members, count, size in [
            ({"input/codec/src/lib.rs": b"collision"}, {"src/lib.rs": b"x"}, 256, compiler.MAX_BUNDLE),
            ({"tool": b"x"}, {"src/lib.rs": b"x"}, 1, compiler.MAX_BUNDLE),
            ({}, {"src/lib.rs": b"too big"}, 256, 1),
        ]:
            with self.subTest(payloads=payloads), patch.object(compiler, "_toolchain_bundle", return_value=(payloads, {})), patch.object(
                compiler, "MAX_FILES", count
            ), patch.object(compiler, "MAX_BUNDLE", size), self.assertRaises(compiler.CompilerError):
                installed._stage("/trusted", lambda *args: None, members)
        with patch.object(compiler, "_toolchain_bundle", return_value=({}, {})), self.assertRaises(compiler.outer.ProbeError):
            installed._stage("/trusted", lambda *args: None, {"../escape": b"inert"})

    def test_shared_session_never_accepts_unknown_profiles_or_receipts(self):
        for profiles in [None, (), ["valid"], ("outside",), ("valid", "valid"), (None,)]:
            with self.subTest(profiles=profiles), self.assertRaises(compiler.CompilerError):
                compiler._compiler_session("/trusted", lambda *args: self.fail("must not assemble"), profiles)
        for reservation in [{"input_bytes": -1}, {"input_bytes": True}, {"input_files": -1}, {"input_files": True},
                            {"input_files": compiler.MAX_FILES}, {"input_bytes": compiler.MAX_BUNDLE}]:
            with self.subTest(reservation=reservation), self.assertRaises(compiler.CompilerError):
                compiler._toolchain_bundle("/not-read", lambda *args: self.fail("must not run"), **reservation)
        for failure in ["run", "framing", "remaining", "image-rm-status"]:
            with self.subTest(failure=failure), self.assertRaises(installed.InstalledCompileError):
                self.capture(failure)

    def test_cli_refusals_do_not_publish_raw_data_or_paths(self):
        args = []
        for name, value in self.arguments.items():
            args.extend(["--"+name.replace("_", "-"), value])
        output = io.StringIO()
        with patch.object(installed, "compile_installed_codec", side_effect=installed.InstalledCompileError("fixed refusal")), contextlib.redirect_stdout(output):
            self.assertEqual(installed.main(args), 1)
        self.assertNotIn(str(self.fixture.repo), output.getvalue())
        self.assertEqual(json.loads(output.getvalue())["eligibility"], "not-evaluated")
        with patch.object(installed, "compile_installed_codec", return_value={"diagnostic_only": True}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(installed.main(args), 0)
        with patch.object(sys, "argv", [installed.__file__, *args[:1], "unsupported", *args[2:]]), contextlib.redirect_stdout(
            io.StringIO()
        ), self.assertRaises(SystemExit) as error:
            runpy.run_path(installed.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
