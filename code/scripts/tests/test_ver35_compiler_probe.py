"""Fixed inert tool trees/fake lifecycle; optional live uses trusted toolchain only."""

from __future__ import annotations

import base64
import contextlib
import hashlib
import io
import json
import os
import runpy
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_compiler_probe as compiler
from ver35_process import ToolError, ToolResult

IMAGE = "sha256:" + "a" * 64
VERSION = b"rustc 1.100.0 (inert fixture)\nhost: x86_64-unknown-linux-gnu\nrelease: 1.100.0\n"
ARTIFACT = b"!<arch>\n" + b"inert archive fixture".ljust(256, b" ")


def frame(status=0, stdout=b"", stderr=b"", artifact=ARTIFACT):
    return b"ver35-compiler-fixture-v1\n" + str(status).encode() + b"\n" + b"\n".join(
        base64.b64encode(value) for value in (stdout, stderr, artifact)
    ) + b"\n"


class FakeDocker:
    def __init__(self, failure=None):
        self.calls, self.failure, self.name = [], failure, None

    def __call__(self, argv, **kwargs):
        self.calls.append((argv, kwargs))
        args = argv[2:]
        if self.failure == args[0]:
            raise ToolError("synthetic timeout")
        if args[0] == "version":
            return ToolResult(0, b"fixture-version", b"")
        if args[0] == "import":
            self.name = args[-1]
            with tarfile.open(args[-2]) as archive:
                sealed = archive.getmember("sealed-output")
                if (sealed.uid, sealed.gid, sealed.mode) != (65534, 65534, 0o700):
                    raise AssertionError("control's DAC premise is missing")
                self.staged = {}
                for member in archive:
                    if member.isfile():
                        with archive.extractfile(member) as payload:
                            self.staged[member.name] = payload.read()
            if self.failure == "import-status":
                return ToolResult(1, b"", b"")
            return ToolResult(0, b"invalid" if self.failure == "import-identity" else (IMAGE + "\n").encode(), b"")
        if args[:2] == ["image", "inspect"]:
            if self.failure == "inspect-status":
                return ToolResult(1, b"", b"")
            if self.failure == "metadata":
                return ToolResult(0, b"not-json", b"")
            identity = "sha256:" + "b" * 64 if self.failure == "identity" else IMAGE
            label = "other" if self.failure == "label" else self.name
            return ToolResult(0, json.dumps({"Id": identity, "Config": {"Labels": {compiler.LABEL: label}}}).encode(), b"")
        if args[0] == "run":
            if self.failure == "export-status":
                return ToolResult(1, b"", b"")
            if self.failure == "framing":
                return ToolResult(0, b"broken frame", b"")
            case = args[args.index("--name") + 1].removeprefix(self.name + "-")
            stderr = b"error[E0308]: harmless type mismatch" if case == "type-error" else b"Read-only file system"
            output = frame() if case in ("valid", "installed-codec") else frame(1, stderr=stderr, artifact=b"")
            if self.failure == "wrong-control" and case != "valid":
                output = frame(1, stderr=b"unrelated failure", artifact=b"")
            return ToolResult(0, output, b"")
        if args[:2] == ["image", "rm"]:
            return ToolResult(1 if self.failure == "image-rm-status" else 0, b"", b"")
        if args[0] == "ps":
            return ToolResult(0, b"remaining-container" if self.failure == "remaining" else b"", b"")
        if args[0] == "rm":
            return ToolResult(0, b"", b"")
        raise AssertionError("unexpected host operation")


class CompilerTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name) / "toolchain"
        (self.root / "bin").mkdir(parents=True)
        (self.root / "bin/rustc").write_bytes(b"inert compiler")
        self.stdlib = self.root / "lib/rustlib" / compiler.TARGET / "lib"
        self.stdlib.mkdir(parents=True)
        (self.root / "lib/driver.so").write_bytes(b"inert driver")
        (self.stdlib / "libstd-fixture.rlib").write_bytes(b"inert stdlib")
        (self.stdlib / "self-contained").mkdir()
        for name in compiler.UNUSED_SANITIZERS:
            (self.stdlib / name).write_bytes(b"unused trusted archive")

    def bundle(self, *, version=None, libraries=None, initial=None):
        def run(argv, cap):
            if argv[0] == "/usr/bin/ldd":
                return libraries if libraries is not None else ToolResult(
                    0, b"\tlinux-vdso.so.1 (0x1)\n" + f"\tdriver.so => {self.root}/lib/driver.so (0x2)\n".encode(), b""
                )
            self.assertEqual(argv, [str(self.root / "bin/rustc"), "--version", "--verbose"])
            return version if version is not None else ToolResult(0, VERSION, b"")
        with patch.object(compiler.outer, "_bundle", side_effect=lambda run: ({}, {}) if initial is None else (dict(initial), {})):
            return compiler._compiler_bundle(self.root, run)

    def probe(self, failure=None):
        fake = FakeDocker(failure)
        with patch.object(compiler, "run_trusted_tool", fake), patch.object(
            compiler, "_compiler_bundle", return_value=({"input/valid.rs": compiler.FIXTURES["valid"]}, {})
        ):
            return compiler.probe_rust_compiler(self.root, docker="/trusted/docker"), fake

    def test_only_fixed_trusted_tool_subset_is_snapshotted(self):
        payloads, identities = self.bundle()
        self.assertEqual(payloads["opt/rust/bin/rustc"], b"inert compiler")
        self.assertEqual(payloads["opt/rust/lib/driver.so"], b"inert driver")
        self.assertEqual(payloads["input/valid.rs"], compiler.FIXTURES["valid"])
        self.assertFalse(any(name.endswith(".a") for name in payloads))
        self.assertEqual(identities["/opt/rust/bin/rustc"]["sha256"], hashlib.sha256(b"inert compiler").hexdigest())
        self.assertEqual(self.bundle(initial={"opt/rust/bin/rustc": b"inert compiler"})[0], payloads)
        with self.assertRaises(compiler.CompilerError):
            self.bundle(initial={"opt/rust/bin/rustc": b"collision"})

    def test_version_runtime_and_layout_are_closed(self):
        for result in [ToolResult(1, VERSION, b""), ToolResult(0, b"wrong", b""),
                       ToolResult(0, VERSION.replace(b"host: x86_64", b"host: aarch64"), b""),
                       ToolResult(0, VERSION.replace(b"release: 1.100.0", b"release: other"), b"")]:
            with self.subTest(version=result), self.assertRaises(compiler.CompilerError):
                self.bundle(version=result)
        for result in [ToolResult(1, b"", b""), ToolResult(0, b"", b""), ToolResult(0, b"not found\n", b"")]:
            with self.subTest(libraries=result), self.assertRaises(compiler.CompilerError):
                self.bundle(libraries=result)
        with self.assertRaises(UnicodeError):
            self.bundle(libraries=ToolResult(0, b"\xff", b""))
        extra = self.stdlib / "unexpected.txt"
        extra.write_bytes(b"inert data")
        with self.assertRaises(compiler.CompilerError):
            self.bundle()
        extra.unlink()
        (self.stdlib / "libstd-fixture.rlib").unlink()
        with self.assertRaises(compiler.CompilerError):
            self.bundle()

    def test_resolution_is_checked_before_host_execution(self):
        compiler_path = self.root / "bin/rustc"
        compiler_path.unlink()
        outside = self.root.parent / "outside"
        outside.write_bytes(b"inert outside file")
        compiler_path.symlink_to(outside)
        with self.assertRaises(ValueError):
            compiler._compiler_bundle(self.root, lambda *args: self.fail("outside tool must not run"))

    def test_selection_and_payload_budgets_refuse(self):
        for setting in ["MAX_FILES", "MAX_BUNDLE"]:
            with self.subTest(setting=setting), patch.object(compiler, setting, 1), self.assertRaises(compiler.CompilerError):
                self.bundle()
        with patch.object(compiler, "MAX_FILE", 1), self.assertRaises(compiler.CandidateError):
            self.bundle()
        for index in range(4):
            (self.stdlib / f"libextra-{index}.rlib").write_bytes(b"x")
        with patch.object(compiler, "MAX_FILES", 3), self.assertRaises(compiler.CompilerError):
            self.bundle()

    def test_frame_and_control_specificity_are_bounded(self):
        self.assertEqual(compiler.decode_compiler_frame(frame()), (0, b"", b"", ARTIFACT))
        for value in [None, b"", frame()[:-1], frame()+b"extra\n", frame(256), frame(-1),
                      frame().replace(b"\n0\n", b"\n00\n"), frame(stdout=b"f").replace(b"Zg==", b"Zh=="),
                      frame(stdout=b"f").replace(b"Zg==", b"!!!")]:
            with self.subTest(frame=repr(value)[:50]), self.assertRaises(compiler.CompilerError):
                compiler.decode_compiler_frame(value)
        for setting in ["MAX_FRAME", "MAX_CAPTURE"]:
            with patch.object(compiler, setting, 1), self.assertRaises(compiler.CompilerError):
                compiler.decode_compiler_frame(frame())
        for case, valid in [("valid", (0, b"", b"", ARTIFACT)),
                            ("type-error", (1, b"", b"error[E0308]", b"")),
                            ("read-only", (1, b"", b"Read-only file system", b""))]:
            compiler._case(case, valid)
            with self.subTest(case=case), self.assertRaises(compiler.CompilerError):
                compiler._case(case, (1, b"", b"unrelated failure", b""))
        with self.assertRaises(compiler.CompilerError):
            compiler._case("valid", (0, b"", b"", b"not an archive"))

    def test_compiler_authority_and_invocation_are_fixed(self):
        for case in compiler.CASES:
            arguments = compiler._arguments("fixture", IMAGE, case)
            self.assertEqual(arguments[arguments.index("--user")+1], "65534:65534")
            self.assertIn("--read-only", arguments)
            self.assertIn("no-new-privileges", arguments)
            self.assertEqual(arguments[arguments.index("--pull")+1], "never")
            self.assertIn("/usr/bin/env", arguments)
            self.assertIn("-i", arguments)
            for forbidden in ["--privileged", "--mount", "-v", "--device", "--cap-add", "SYS_ADMIN"]:
                self.assertNotIn(forbidden, arguments)
            self.assertNotIn("cargo", compiler._script(case))
            self.assertIn("--crate-type=rlib", compiler._script(case))
            self.assertEqual([arguments[i+1] for i, arg in enumerate(arguments) if arg == "--env"], list(compiler.outer.PROXIES))

    def test_success_requires_specific_controls_and_teardown(self):
        result, fake = self.probe()
        self.assertEqual(set(result["cases"]), set(compiler.CASES))
        self.assertTrue(result["diagnostic_only"])
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(result["image"], IMAGE)
        commands = [args[2:] for args, _ in fake.calls]
        self.assertEqual(commands[-1], ["image", "rm", fake.name])
        self.assertEqual(sum(command[0] == "ps" for command in commands), 3)
        for _, kwargs in fake.calls:
            self.assertEqual(kwargs["cwd"], "/")
            self.assertEqual(kwargs["environment"], {"PATH": "/usr/bin:/bin", "LC_ALL": "C"})

    def test_failures_cannot_create_a_success_record(self):
        for failure in ["version", "run", "ps", "identity", "label", "metadata", "inspect-status",
                        "import-status", "import-identity", "export-status", "framing",
                        "image-rm-status", "remaining", "wrong-control"]:
            with self.subTest(failure=failure), self.assertRaises(compiler.CompilerError):
                self.probe(failure)
        with patch.object(compiler.os, "name", "unsupported"), self.assertRaises(compiler.CompilerError):
            compiler.probe_rust_compiler(self.root)
        with patch.object(compiler.Path, "is_file", return_value=False), self.assertRaises(compiler.CompilerError):
            compiler.probe_rust_compiler(self.root)
        with patch.object(compiler.time, "monotonic", side_effect=[0, 181]), self.assertRaises(compiler.CompilerError):
            compiler.probe_rust_compiler(self.root, docker="/trusted/docker")
        with self.assertRaises(compiler.CompilerError):
            compiler._cleanup("unrelated", lambda *args, **kwargs: self.fail("must not delete"))

    def test_cli_failure_is_unqualified_and_has_fixed_text(self):
        args = ["--toolchain", str(self.root)]
        output = io.StringIO()
        with patch.object(compiler, "probe_rust_compiler", side_effect=compiler.CompilerError("fixed refusal")), contextlib.redirect_stdout(output):
            self.assertEqual(compiler.main(args), 1)
        self.assertNotIn(str(self.root), output.getvalue())
        self.assertEqual(json.loads(output.getvalue())["eligibility"], "not-evaluated")
        with patch.object(compiler, "probe_rust_compiler", return_value={"diagnostic_only": True}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(compiler.main(args), 0)
        with patch.object(sys, "argv", [compiler.__file__, "--toolchain", "/not-present"]), contextlib.redirect_stdout(
            io.StringIO()
        ), self.assertRaises(SystemExit) as error:
            runpy.run_path(compiler.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)

    @unittest.skipUnless(os.environ.get("VER35_LIVE_COMPILER"), "explicit trusted compiler profile required")
    def test_live_fixed_compiler(self):
        result = compiler.probe_rust_compiler(os.environ["VER35_LIVE_COMPILER"])
        self.assertEqual(set(result["cases"]), set(compiler.CASES))


if __name__ == "__main__":
    unittest.main()
