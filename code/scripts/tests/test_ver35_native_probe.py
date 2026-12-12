"""Inert ELF metadata and fake lifecycle only; no unknown native code runs."""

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
import ver35_native_probe as native
from test_ver35_elf import fixture
from test_ver35_outer_probe import IMAGE, FakeDocker, frame
from ver35_process import ToolResult


def runtime_bundle():
    payloads = {path.lstrip("/"): b"inert trusted runtime" for path in native.RUNTIME}
    return payloads, {path: {"sha256": hashlib.sha256(payloads[path.lstrip('/')]).hexdigest(),
                             "length": len(payloads[path.lstrip('/')])} for path in native.RUNTIME}


class NativeDocker(FakeDocker):
    def __call__(self, argv, **kwargs):
        args = argv[2:]
        if args[0] == "import":
            with tarfile.open(args[-2]) as archive:
                member = archive.getmember(native.SUBJECT.lstrip("/"))
                self.subject = archive.extractfile(member).read()
                if not member.isfile() or member.mode != 0o555 or member.uid != 0:
                    raise AssertionError("subject staging metadata drifted")
        if args[0] == "run" and self.failure not in {"run", "export-status"}:
            self.calls.append((argv, kwargs))
            self.fixture = args[args.index("observer") + 1:]
            if self.failure == "framing":
                return ToolResult(0, b"invalid export", b"")
            status = 7 if self.failure == "subject-status" else 0
            return ToolResult(0, frame(status, b"untrusted candidate marker", b"untrusted stderr", b"raw trace"), b"")
        return super().__call__(argv, **kwargs)


class NativeTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.path = Path(self.temp.name) / "subject"
        self.payload = fixture(names=tuple(name.encode() for name in native.NEEDED))
        self.path.write_bytes(self.payload)
        self.digest = hashlib.sha256(self.payload).hexdigest()
        machine = patch.object(native.platform, "machine", return_value="x86_64")
        machine.start()
        self.addCleanup(machine.stop)

    def capture(self, failure=None):
        fake = NativeDocker(failure)
        with patch.object(native.outer, "_bundle", side_effect=lambda run: runtime_bundle()), patch.object(
            native.outer, "run_trusted_tool", fake
        ):
            return native.capture_native_pilot(self.path, self.digest, docker="/trusted/docker"), fake

    def test_exact_snapshot_and_passive_projection_precede_host_tools(self):
        with patch.object(native.outer, "_capture_outer", side_effect=AssertionError("must not launch")):
            payload, projection = native._snapshot(self.path, self.digest)
            self.assertEqual(payload, self.payload)
            self.assertEqual(projection.needed, native.NEEDED)
            for digest in [None, "", "A" * 64, "a" * 63, "a" * 64]:
                with self.subTest(digest=digest), self.assertRaises(native.NativeProbeError):
                    native.capture_native_pilot(self.path, digest)
            self.path.write_bytes(fixture())
            digest = hashlib.sha256(self.path.read_bytes()).hexdigest()
            with self.assertRaisesRegex(native.NativeProbeError, "dependency"):
                native.capture_native_pilot(self.path, digest)
            self.path.write_bytes(b"not an executable")
            with self.assertRaises(native.NativeProbeError):
                native.capture_native_pilot(self.path, hashlib.sha256(self.path.read_bytes()).hexdigest())

    def test_unsupported_host_and_linked_snapshots_refuse(self):
        with patch.object(native.platform, "machine", return_value="aarch64"), self.assertRaises(native.NativeProbeError):
            native._snapshot(self.path, self.digest)
        for kind in ["symlink", "hardlink"]:
            link = self.path.parent / kind
            if kind == "symlink":
                link.symlink_to(self.path)
            else:
                os.link(self.path, link)
            with self.subTest(kind=kind), self.assertRaises(native.NativeProbeError):
                native._snapshot(link, self.digest)
            link.unlink()
        with self.assertRaises(native.NativeProbeError):
            native._snapshot(None, self.digest)

    def test_staging_requires_fixed_runtime_layout_and_total_budget(self):
        payloads, identities = runtime_bundle()
        with patch.object(native.outer, "_bundle", return_value=(payloads, identities)):
            staged, actual_identities = native._stage(lambda *args: self.fail("no extra command"), self.payload)
        self.assertEqual(staged[native.SUBJECT.lstrip("/")], self.payload)
        self.assertEqual(actual_identities, identities)
        for change in ["missing", "collision", "oversize"]:
            payloads, identities = runtime_bundle()
            if change == "missing":
                del payloads[native.RUNTIME[1].lstrip("/")]
            if change == "collision":
                payloads[native.SUBJECT.lstrip("/")] = b"collision"
            with self.subTest(change=change), patch.object(native.outer, "_bundle", return_value=(payloads, identities)), patch.object(
                native, "MAX_STAGED", 1 if change == "oversize" else native.MAX_STAGED
            ), self.assertRaises(native.NativeProbeError):
                native._stage(lambda *args: None, self.payload)

    def test_only_fixed_trusted_libgcc_is_resolved_when_missing(self):
        payloads, identities = runtime_bundle()
        del payloads[native.RUNTIME[0].lstrip("/")]
        with patch.object(native.outer, "_bundle", return_value=(payloads, identities)), patch.object(
            native.Path, "resolve", return_value=Path("/trusted/libgcc")
        ), patch.object(native, "_read_identity", return_value=({"length": 1, "sha256": "fixture"}, b"x")) as reader:
            staged, _ = native._stage(lambda *args: None, self.payload)
            reader.assert_called_once_with(Path("/trusted/libgcc"), 16 * 1024 * 1024, collect=True)
            self.assertEqual(staged[native.RUNTIME[0].lstrip("/")], b"x")
        payloads, identities = runtime_bundle()
        del payloads[native.RUNTIME[0].lstrip("/")]
        with patch.object(native.outer, "_bundle", return_value=(payloads, identities)), patch.object(
            native.Path, "resolve", side_effect=OSError("inert unavailable marker")
        ), self.assertRaises(native.NativeProbeError):
            native._stage(lambda *args: None, self.payload)

    def test_capture_is_data_only_not_a_candidate_marker_verdict(self):
        result, fake = self.capture()
        self.assertEqual(fake.subject, self.payload)
        self.assertEqual(result["image"], IMAGE)
        self.assertTrue(result["diagnostic_only"])
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(result["subject"]["sha256"], self.digest)
        self.assertEqual(result["argv"], fake.fixture)
        self.assertEqual(fake.fixture[0], native.SUBJECT)
        self.assertEqual(fake.fixture[1], "--rcg-child")
        self.assertRegex(fake.fixture[2], r"^ver35-native-[0-9a-f]{32}$")
        self.assertEqual(fake.fixture[3:], ["enforce", "--rcg-container"])
        self.assertEqual(base64.b64decode(result["streams"]["stdout"]["base64"]), b"untrusted candidate marker")
        for stream in result["streams"].values():
            raw = base64.b64decode(stream["base64"], validate=True)
            self.assertEqual(stream["length"], len(raw))
            self.assertEqual(stream["sha256"], hashlib.sha256(raw).hexdigest())
        commands = [argv[2:] for argv, _ in fake.calls]
        self.assertEqual(commands[-1], ["image", "rm", fake.name])
        self.assertTrue(any(command[0] == "ps" for command in commands))
        for argv, _ in fake.calls:
            self.assertNotIn(str(self.path), argv)
            self.assertNotIn("/usr/bin/ldd", argv)
        self.assertNotIn("verdict", result)

    def test_failed_subject_export_or_teardown_never_returns_capture(self):
        for failure in ["version", "run", "ps", "identity", "import-status", "import-identity", "framing",
                        "malformed-metadata", "export-status", "image-rm-status", "subject-status"]:
            with self.subTest(failure=failure), self.assertRaises(native.NativeProbeError):
                self.capture(failure)
        with self.assertRaises(native.outer.ProbeError):
            native.outer._capture_outer(lambda run: self.fail("no bundle"), {"outside": ()})

    def test_cli_fixed_errors_and_unqualified_capture(self):
        args = ["--subject", str(self.path), "--expected-sha256", self.digest]
        output = io.StringIO()
        with patch.object(native, "capture_native_pilot", side_effect=native.NativeProbeError("fixed refusal")), contextlib.redirect_stdout(output):
            self.assertEqual(native.main(args), 1)
        result = json.loads(output.getvalue())
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertNotIn(str(self.path), output.getvalue())
        output = io.StringIO()
        with patch.object(native, "capture_native_pilot", return_value={"diagnostic_only": True}), contextlib.redirect_stdout(output):
            self.assertEqual(native.main(args), 0)
        output = io.StringIO()
        with patch.object(sys, "argv", [native.__file__, *args[:-1], "bad"]), contextlib.redirect_stdout(output), self.assertRaises(SystemExit) as error:
            runpy.run_path(native.__file__, run_name="__main__")
        self.assertEqual(error.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
