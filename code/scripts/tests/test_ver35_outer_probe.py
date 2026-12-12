"""Fixed fixture controls only; never untrusted candidate execution."""

from __future__ import annotations

import base64
import contextlib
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
import ver35_outer_probe as outer
from ver35_process import ToolError, ToolResult

IMAGE = "sha256:" + "a" * 64
STATUS = b"Uid:\t65534 65534 65534 65534\nGid:\t65534 65534 65534 65534\nGroups:\nNoNewPrivs:\t1\n" + b"".join(
    name + b":\t0000000000000000\n" for name in [b"CapInh", b"CapPrm", b"CapEff", b"CapAmb"]
)


def frame(status=0, stdout=b"", stderr=b"", trace=b"trace"):
    return b"ver35-observer-fixture-v1\n" + str(status).encode() + b"\n" + b"\n".join(
        base64.b64encode(value) for value in [stdout, stderr, trace]
    ) + b"\n"


def observation(kind):
    status = 1 if kind.endswith("denial") else 0
    stdout = b"65534\n" if kind == "uid" else STATUS if kind == "status" else b""
    if kind == "descriptors":
        stdout = b"0\n1\n2\n3\n"
    trace = b'12 execve("' + outer.FIXTURES[kind][0].encode() + b'", [], 0 vars) = 0\n'
    if kind == "trace-denial":
        trace += b'12 openat(AT_FDCWD, "/trace/attempts", O_RDONLY) = -1 EACCES (Permission denied)\n'
    if kind == "signal-denial":
        trace += b"12 kill(1, 0) = -1 EPERM (Operation not permitted)\n"
    trace += f"12 +++ exited with {status} +++\n".encode()
    return status, stdout, b"", trace


class FakeDocker:
    def __init__(self, failure=None):
        self.calls = []
        self.failure = failure
        self.name = None

    def __call__(self, argv, **kwargs):
        self.calls.append((argv, kwargs))
        args = argv[2:]
        command = args[0]
        if self.failure == command:
            raise ToolError("synthetic timeout")
        if command == "version":
            return ToolResult(0, b"fixture-version", b"")
        if command == "import":
            self.name = args[-1]
            if self.failure == "import-status":
                return ToolResult(1, b"", b"")
            if self.failure == "import-identity":
                return ToolResult(0, b"invalid", b"")
            return ToolResult(0, (IMAGE + "\n").encode(), b"")
        if args[:2] == ["image", "inspect"]:
            metadata = {"Id": IMAGE, "Config": {"Labels": {outer.LABEL: self.name}}}
            if self.failure == "identity":
                metadata["Id"] = "sha256:" + "b" * 64
            if self.failure == "malformed-metadata":
                return ToolResult(0, b"not-json", b"")
            if self.failure == "inspect-status":
                return ToolResult(1, b"", b"")
            return ToolResult(0, json.dumps(metadata).encode(), b"")
        if command == "run":
            if self.failure == "export-status":
                return ToolResult(1, b"", b"")
            marker = args.index("observer")
            fixture = tuple(args[marker + 1:])
            kind = next(key for key, value in outer.FIXTURES.items() if value == fixture)
            if self.failure == "observation":
                return ToolResult(0, frame(trace=b"missing exec or exit"), b"")
            if self.failure == "framing":
                return ToolResult(0, b"invalid export", b"")
            return ToolResult(0, frame(*observation(kind)), b"")
        if args[:2] == ["image", "rm"] and self.failure == "image-rm-status":
            return ToolResult(1, b"", b"")
        if command in ("rm", "ps") or args[:2] == ["image", "rm"]:
            return ToolResult(0, b"", b"")
        raise AssertionError("unexpected host operation")


class OuterTests(unittest.TestCase):
    def test_frame_is_canonical_complete_and_bounded(self):
        self.assertEqual(outer.decode_frame(frame(7, b"out", b"err", b"trace")), (7, b"out", b"err", b"trace"))
        for payload in [b"", frame()[:-1], frame() + b"extra\n", frame(256), frame(-1),
                        frame().replace(b"\n0\n", b"\n00\n"), frame(trace=b""),
                        frame(stdout=b"f").replace(b"Zg==", b"Zh=="), frame().replace(b"dHJhY2U=", b"!!!")]:
            with self.subTest(payload=payload), self.assertRaises(outer.ProbeError):
                outer.decode_frame(payload)
        with patch.object(outer, "MAX_FRAME", 1), self.assertRaises(outer.ProbeError):
            outer.decode_frame(frame())
        with patch.object(outer, "MAX_SPOOL", 1), self.assertRaises(outer.ProbeError):
            outer.decode_frame(frame())

    def test_status_and_fixed_denial_observations(self):
        self.assertTrue(outer._status_facts(STATUS))
        self.assertTrue(outer._status_facts(b"ignored line\n" + STATUS))
        for status in [STATUS.replace(b"NoNewPrivs:\t1", b"NoNewPrivs:\t0"), STATUS.replace(b"Groups:\n", b"Groups:\t0\n")]:
            self.assertFalse(outer._status_facts(status))
        for status in [b"", b"\xff", STATUS + b"Uid: 0\n"]:
            with self.assertRaises(outer.ProbeError):
                outer._status_facts(status)
        for kind in outer.FIXTURES:
            self.assertIn("trace", outer._observe(kind, observation(kind)))
            status, stdout, stderr, trace = observation(kind)
            with self.subTest(kind=kind), self.assertRaises(outer.ProbeError):
                outer._observe(kind, (status, stdout, stderr, trace.replace(b"execve", b"absent")))
        status, stdout, stderr, trace = observation("descriptors")
        with self.assertRaises(outer.ProbeError):
            outer._observe("descriptors", (status, stdout + b"10\n", stderr, trace))

    def test_container_invocation_never_delegates_observer_authority(self):
        args = outer._arguments("fixture", IMAGE, outer.FIXTURES["uid"])
        self.assertEqual(args.count("--cap-add"), 3)
        self.assertIn("--read-only", args)
        self.assertIn("no-new-privileges", args)
        self.assertEqual(args[args.index("--pull") + 1], "never")
        for forbidden in ["--privileged", "--mount", "-v", "--device", "--pid", "SYS_ADMIN"]:
            self.assertNotIn(forbidden, args)
        self.assertEqual([args[index + 1] for index, value in enumerate(args) if value == "--env"], list(outer.PROXIES))
        self.assertIn('"$@"', outer.SUPERVISOR)

    def test_runtime_paths_and_tar_types_modes_are_closed(self):
        for value in [None, "relative", "/", "/a//b", "/a/../b", "/a\nb", "/" + "a/" * 33 + "b"]:
            with self.assertRaises(outer.ProbeError):
                outer._image_path(value)
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "root.tar"
            outer._write_tar(path, {"usr/bin/id": b"inert fixture"})
            with tarfile.open(path) as archive:
                for member in archive:
                    self.assertIn(member.type, [tarfile.DIRTYPE, tarfile.REGTYPE])
                    self.assertEqual(member.uid, 0)
                    self.assertEqual(member.mode, 0o555 if member.isfile() else 0o700 if member.name == "trace" else 0o755)

    def probe_fake(self, failure=None):
        fake = FakeDocker(failure)
        with patch.object(outer, "run_trusted_tool", fake), patch.object(outer, "_bundle", return_value=({"usr/bin/id": b"fixture"}, {})):
            return outer.probe_outer_observer(docker="/trusted/docker"), fake

    def test_success_requires_cleanup_and_preserves_diagnostic_scope(self):
        result, fake = self.probe_fake()
        self.assertTrue(result["diagnostic_only"])
        self.assertEqual(set(result["fixtures"]), set(outer.FIXTURES))
        commands = [args[2:] for args, _ in fake.calls]
        self.assertEqual(sum(command[0] == "ps" for command in commands), len(outer.FIXTURES))
        self.assertEqual(commands[-1], ["image", "rm", fake.name])
        for _, kwargs in fake.calls:
            self.assertEqual(kwargs["cwd"], "/")
            self.assertEqual(kwargs["environment"], {"PATH": "/usr/bin:/bin", "LC_ALL": "C"})

    def test_failures_never_create_a_success_receipt(self):
        for failure in ["version", "run", "ps", "identity", "image", "import-status", "import-identity",
                        "malformed-metadata", "inspect-status", "export-status", "image-rm-status", "observation", "framing"]:
            with self.subTest(failure=failure), self.assertRaises(outer.ProbeError):
                self.probe_fake(failure)

    def test_unavailable_host_or_exhausted_session_never_launches(self):
        with patch.object(outer.os, "name", "unsupported"), self.assertRaises(outer.ProbeError):
            outer.probe_outer_observer()
        with patch.object(outer.Path, "is_file", return_value=False), self.assertRaises(outer.ProbeError):
            outer.probe_outer_observer()
        with patch.object(outer.time, "monotonic", side_effect=[0, 121]), self.assertRaisesRegex(outer.ProbeError, "deadline"):
            outer.probe_outer_observer()

    def test_runtime_discovery_and_capture_failures_are_bounded(self):
        for result in [ToolResult(1, b"", b""), ToolResult(0, b"\xff", b""), ToolResult(0, b"lib => not found", b"")]:
            with self.subTest(result=result), self.assertRaises(outer.ProbeError):
                outer._bundle(lambda *args, result=result: result)
        response = b"".join(f"lib => /lib/synthetic{i}.so (0)\n".encode() for i in range(65))
        with self.assertRaisesRegex(outer.ProbeError, "closure"):
            outer._bundle(lambda *args: ToolResult(0, response, b""))
        with patch.object(outer.Path, "resolve", return_value=Path("/trusted/fixture")), patch.object(
            outer, "_read_identity", side_effect=outer.CandidateError("synthetic refusal")
        ), self.assertRaisesRegex(outer.ProbeError, "bytes"):
            outer._bundle(lambda *args: ToolResult(0, b"", b""))
        with patch.object(outer.Path, "resolve", return_value=Path("/trusted/fixture")), patch.object(
            outer, "_read_identity", return_value=({"length": 1, "sha256": "fixture"}, b"x")
        ), patch.object(outer, "MAX_BUNDLE", 0), self.assertRaisesRegex(outer.ProbeError, "bundle"):
            outer._bundle(lambda *args: ToolResult(0, b"", b""))

    def test_cleanup_must_confirm_absence(self):
        for result in [ToolResult(1, b"", b""), ToolResult(0, b"remaining-container\n", b"")]:
            with self.assertRaises(outer.ProbeError):
                outer.cleanup_container("ver35-observer-" + "a" * 32 + "-uid", lambda *args, result=result, **kwargs: result)
        with self.assertRaises(outer.ProbeError):
            outer.cleanup_container("unrelated-container", lambda *args, **kwargs: self.fail("must not delete"))

    def test_cli_failure_is_explicitly_diagnostic(self):
        output = io.StringIO()
        with patch("ver35_process.run_trusted_tool", side_effect=ToolError("synthetic refusal")), contextlib.redirect_stdout(output), self.assertRaises(SystemExit) as error:
            runpy.run_path(outer.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)
        record = json.loads(output.getvalue())
        self.assertTrue(record["diagnostic_only"])
        self.assertEqual(record["status"], "unavailable-or-failed")

    @unittest.skipUnless(os.environ.get("VER35_LIVE_DOCKER") == "1", "explicit live fixture profile required")
    def test_live_fixed_trusted_tools(self):
        self.assertEqual(set(outer.probe_outer_observer()["fixtures"]), set(outer.FIXTURES))


if __name__ == "__main__":
    unittest.main()
