"""Inert metadata/ELF fixtures; no candidate objects or produced native code runs."""

from __future__ import annotations

import contextlib
import hashlib
import io
import json
import os
import runpy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_linker_probe as linker
from test_ver35_compiler_probe import FakeDocker as CompilerDocker
from test_ver35_compiler_probe import frame
from test_ver35_elf import fixture
from ver35_process import ToolResult

compiler = linker.compiler
ELF = fixture(names=(b"libgcc_s.so.1", b"libc.so.6", b"ld-linux-x86-64.so.2"))
MISSING = b"error: linking with fixed driver failed; cannot find /input/missing.o: No such file"


class NativeDocker(CompilerDocker):
    def __call__(self, argv, **kwargs):
        args = argv[2:]
        if args[0] == "run" and self.failure not in {"run", "export-status", "framing"}:
            self.calls.append((argv, kwargs))
            case = args[args.index("--name")+1].removeprefix(self.name+"-")
            output = frame(artifact=ELF) if case == "native-positive" else frame(1, stderr=MISSING, artifact=b"")
            if self.failure == "wrong-control" and case == "native-missing":
                output = frame(1, stderr=b"unrelated failure", artifact=b"")
            return ToolResult(0, output, b"")
        return super().__call__(argv, **kwargs)


class LinkerTests(unittest.TestCase):
    def bundle(self, override=None, runtime=None, initial=None):
        queries = {"-dumpfullversion": "14.2.0", "-print-file-name=specs": "specs",
                   "-print-prog-name=collect2": linker.LIBEXEC+"/collect2",
                   "-print-prog-name=lto-wrapper": linker.LIBEXEC+"/lto-wrapper", "-print-prog-name=ld.bfd": "ld.bfd"}
        queries.update({"-print-file-name="+name: path for name, path in linker.RESOURCES.items()})
        if override:
            queries.update(override)
        calls = []

        def run(argv, cap):
            calls.append(argv)
            if argv[0] == "/usr/bin/cc":
                value = queries[argv[1]]
                return value if isinstance(value, ToolResult) else ToolResult(0, (value+"\n").encode(), b"")
            self.assertEqual(argv[0], "/usr/bin/ldd")
            return runtime if runtime is not None else ToolResult(0, b"linux-vdso.so.1 (0x1)\n"
                b"libc.so.6 => /lib/x86_64-linux-gnu/libc.so.6 (0x2)\n/lib64/ld-linux-x86-64.so.2 (0x3)\n", b"")

        def snapshot(path, limit, *, collect):
            payload = ("inert trusted file:"+str(path)).encode()
            return {"length": len(payload), "sha256": hashlib.sha256(payload).hexdigest()}, payload

        with patch.object(compiler, "_toolchain_bundle", return_value=({} if initial is None else dict(initial), {})), patch.object(
            linker.Path, "resolve", return_value=Path("/inert/trusted-source")
        ), patch.object(linker, "_read_identity", side_effect=snapshot):
            result = linker._linker_bundle("/trusted/rust", run)
        return result, calls

    def probe(self, failure=None):
        fake = NativeDocker(failure)
        with patch.object(compiler, "run_trusted_tool", fake), patch.object(
            linker, "_linker_bundle", return_value=({"input/native.rs": linker.SOURCE}, {})
        ):
            return linker.probe_native_linker("/trusted/rust", docker="/trusted/docker"), fake

    def test_closed_metadata_selects_explicit_tools_and_fixed_input(self):
        (payloads, identities), calls = self.bundle()
        self.assertEqual(payloads["input/native.rs"], linker.SOURCE)
        self.assertIn("usr/bin/ld.bfd", payloads)
        self.assertIn(linker.LIBEXEC.lstrip("/")+"/collect2", payloads)
        self.assertIn(linker.SYSTEM.lstrip("/")+"/Scrt1.o", payloads)
        self.assertEqual(len(identities), len(payloads)-1)
        self.assertTrue(all(call[0] in ("/usr/bin/cc", "/usr/bin/ldd") for call in calls))
        self.bundle(override={"-print-prog-name=ld.bfd": "/usr/bin/ld.bfd"})

    def test_unknown_tool_metadata_paths_and_runtime_refuse(self):
        for override in [{"-dumpfullversion": "other"}, {"-print-file-name=specs": "/unselected/specs"},
                         {"-print-prog-name=collect2": "/outside/collect2"}, {"-print-prog-name=lto-wrapper": "relative"},
                         {"-print-prog-name=ld.bfd": "other"}, {"-print-file-name=Scrt1.o": "/outside/Scrt1.o"},
                         {"-dumpfullversion": ToolResult(1, b"", b"")}]:
            with self.subTest(override=override), self.assertRaises(compiler.CompilerError):
                self.bundle(override=override)
        for runtime in [ToolResult(1, b"", b""), ToolResult(0, b"", b""), ToolResult(0, b"not found", b""),
                        ToolResult(0, b"lib => /outside/runtime.so (0x1)", b"")]:
            with self.subTest(runtime=runtime), self.assertRaises(compiler.CompilerError):
                self.bundle(runtime=runtime)

    def test_selection_budget_and_collision_fail_before_import(self):
        for name, value in [("MAX_FILES", 1), ("MAX_BUNDLE", 1)]:
            with self.subTest(name=name), patch.object(compiler, name, value), self.assertRaises(compiler.CompilerError):
                self.bundle()
        with self.assertRaises(compiler.CompilerError):
            self.bundle(initial={"usr/bin/cc": b"collision"})
        identical = b"inert trusted file:/inert/trusted-source"
        self.bundle(initial={"usr/bin/cc": identical})

    def test_native_profiles_are_fixed_and_outputs_passive(self):
        for case in ("native-positive", "native-missing"):
            argv = compiler._rustc_argv(case)
            self.assertIn("--crate-type=bin", argv)
            self.assertIn("linker-features=-lld", argv)
            self.assertIn("link-arg=-fuse-ld=bfd", argv)
            self.assertIn("strip=symbols", argv)
            self.assertEqual(argv[-3:], ("/input/native.rs", "-o", "/out/native-fixture"))
        positive = compiler._case("native-positive", (0, b"", b"", ELF))
        self.assertEqual(positive["native_projection"]["sha256"], hashlib.sha256(ELF).hexdigest())
        compiler._case("native-missing", (1, b"", MISSING, b""))
        for case, output in [("native-positive", (1, b"", b"error", b"")),
                             ("native-positive", (0, b"", b"", b"not ELF")),
                             ("native-missing", (1, b"", b"unrelated failure", b"")),
                             ("native-missing", (0, b"", b"", ELF))]:
            with self.subTest(case=case), self.assertRaises(compiler.CompilerError):
                compiler._case(case, output)

    def test_native_session_is_diagnostic_and_requires_scoped_teardown(self):
        result, fake = self.probe()
        self.assertEqual(set(result["cases"]), {"native-positive", "native-missing"})
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(result["build_receipt"], "not-authenticated")
        self.assertEqual(result["linker_profile"], "gcc-14.2.0-linux-x86_64-gnu-bfd")
        self.assertEqual([argv[2:] for argv, _ in fake.calls][-1], ["image", "rm", fake.name])
        for failure in ("run", "export-status", "framing", "remaining", "image-rm-status", "wrong-control"):
            with self.subTest(failure=failure), self.assertRaises(compiler.CompilerError):
                self.probe(failure)

    def test_cli_keeps_fixed_refusal_and_unqualified_success(self):
        with patch.object(linker, "probe_native_linker", side_effect=compiler.CompilerError("fixed refusal")), contextlib.redirect_stdout(
            io.StringIO()
        ) as output:
            self.assertEqual(linker.main(["--toolchain", "/trusted/rust"]), 1)
        self.assertNotIn("/trusted/rust", output.getvalue())
        self.assertEqual(json.loads(output.getvalue())["eligibility"], "not-evaluated")
        with patch.object(linker, "probe_native_linker", return_value={"diagnostic_only": True}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(linker.main(["--toolchain", "/trusted/rust"]), 0)
        with patch.object(sys, "argv", [linker.__file__, "--toolchain", "/not-present"]), contextlib.redirect_stdout(
            io.StringIO()
        ), self.assertRaises(SystemExit) as error:
            runpy.run_path(linker.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)

    @unittest.skipUnless(os.environ.get("VER35_LIVE_LINKER"), "explicit trusted native linker profile required")
    def test_live_fixed_linker(self):
        result = linker.probe_native_linker(os.environ["VER35_LIVE_LINKER"])
        self.assertEqual(set(result["cases"]), {"native-positive", "native-missing"})


if __name__ == "__main__":
    unittest.main()
