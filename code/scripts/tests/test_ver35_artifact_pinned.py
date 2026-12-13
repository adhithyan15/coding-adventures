"""Archive input type is admitted before any readable special-file open."""

from __future__ import annotations

import contextlib
import hashlib
import os
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import release_gate as gate
import test_release_artifact_inspection as archives
import test_ver35_pinned_inputs as pins


class ArtifactPinnedTests(unittest.TestCase):
    def setUp(self):
        self.inputs = pins.PinnedInputsTests()
        self.inputs.setUp()
        self.addCleanup(self.inputs.doCleanups)
        self.root = self.inputs.root
        self.path = self.root/"demo-0.1.0.crate"
        self.raw = archives.archive([archives.regular("demo-0.1.0/src/lib.rs", b"pub fn demo() {}\n")])
        self.path.write_bytes(self.raw)

    def test_original_default_archive_and_member_interfaces_use_the_borrowed_pinned_descriptor(self):
        real = os.fdopen
        with self.inputs.opening() as opened, patch.object(gate.os, "fdopen", wraps=real) as wrapper:
            result = gate.inspect_artifact(self.path)
        self.assertEqual(result.members, {"src/lib.rs": b"pub fn demo() {}\n"})
        self.assertEqual(result.sha256, hashlib.sha256(self.raw).hexdigest())
        self.assertEqual(result.length, len(self.raw))
        self.assertEqual(wrapper.call_args.kwargs, {"buffering": 0, "closefd": False})
        leaf_pins = [row for row in opened if row[2] & os.O_PATH]
        readable = [row for row in opened if not row[2] & (os.O_PATH | os.O_DIRECTORY)]
        self.assertEqual(len(leaf_pins), 1)
        self.assertEqual(len(readable), 1)
        self.assertEqual(readable[0][1], str(leaf_pins[0][0]))
        self.assertEqual(gate.artifact_members(self.path), result.members)

    def test_harmless_device_fifo_directory_symlink_and_hardlink_never_get_a_readable_leaf_open(self):
        fifo, link, hard = self.root/"fifo", self.root/"link", self.root/"hard"
        os.mkfifo(fifo)
        link.symlink_to(self.path)
        os.link(self.path, hard)

        def forbid_readable_leaf(_path, flags, _kwargs):
            if not flags & (os.O_PATH | os.O_DIRECTORY):
                raise AssertionError("nonregular input must refuse before readable open")

        for path in (fifo, self.root, link, hard, Path("/dev/null")):
            with self.subTest(path=path), self.inputs.opening(forbid_readable_leaf), self.assertRaises(gate.GateError) as error:
                gate.inspect_artifact(path, expected_root="demo-0.1.0")
            self.assertEqual(error.exception.code, "ARTIFACT")
        self.assertEqual(self.path.read_bytes(), self.raw)

    def test_unsupported_hosts_facilities_symlink_ancestors_and_traversal_refuse(self):
        def no_open(*_args):
            raise AssertionError("unsupported host must refuse before opens")

        for platform in ("darwin", "win32"):
            with patch.object(gate.pinned_input.sys, "platform", platform), self.inputs.opening(no_open), self.assertRaises(gate.GateError):
                gate.inspect_artifact(self.path)
        with patch.object(gate.pinned_input.os, "supports_dir_fd", set()), self.assertRaises(gate.GateError):
            gate.inspect_artifact(self.path)
        real = hasattr
        with patch.object(gate.pinned_input, "hasattr", create=True, side_effect=lambda obj, name: name != "O_PATH" and real(obj, name)), self.assertRaises(gate.GateError):
            gate.inspect_artifact(self.path)
        link = self.root/"ancestor"
        link.symlink_to(self.root, target_is_directory=True)
        for path in (link/self.path.name, self.root/".."/self.root.name/self.path.name, self.root/"missing"):
            with self.inputs.opening(), self.assertRaises(gate.GateError):
                gate.inspect_artifact(path, expected_root="demo-0.1.0")

    def test_python_view_close_does_not_close_owner_fd_and_owner_closes_exactly_once(self):
        closed = []
        real = os.close

        def close(descriptor):
            closed.append(descriptor)
            return real(descriptor)

        with self.inputs.opening(), patch.object(gate.os, "close", side_effect=close), gate._artifact_file(self.path) as handle:
            descriptor = handle.fileno()
            position = len(closed)
            self.assertFalse(os.get_inheritable(descriptor))
            handle.close()
            self.assertTrue(handle.closed)
            self.assertEqual(os.fstat(descriptor).st_size, len(self.raw))
        self.assertEqual(closed[position:].count(descriptor), 1)
        with self.assertRaises(OSError):
            os.fstat(descriptor)

    def test_same_byte_wrong_regular_proc_inode_cannot_be_accepted_by_the_parser(self):
        fake_proc = self.root/"fake-proc"
        fake_proc.mkdir()
        real_pin = gate.pinned_input._pin_regular

        @contextlib.contextmanager
        def pin(directory, name):
            with real_pin(directory, name) as pair:
                # Valid identical gzip bytes prevent a parser failure from
                # substituting for the intended held-inode mismatch refusal.
                (fake_proc/str(pair[0])).write_bytes(self.raw)
                yield pair

        @contextlib.contextmanager
        def proc():
            with gate.pinned_input._open_directory(fake_proc) as descriptor:
                yield descriptor

        with self.inputs.opening(), patch.object(gate.pinned_input, "_pin_regular", pin), patch.object(gate.pinned_input, "_open_proc_fds", proc), self.assertRaises(gate.GateError):
            gate.inspect_artifact(self.path)

    def test_path_replacement_and_final_pin_change_refuse_without_reopening_a_new_input(self):
        real = gate.pinned_input._read_pinned
        saved = self.root/"retained"

        @contextlib.contextmanager
        def changed(proc, pin, expected):
            self.path.rename(saved)
            self.path.write_bytes(archives.archive([archives.regular("demo-0.1.0/other", b"later replacement")]))
            with real(proc, pin, expected) as descriptor:
                yield descriptor

        with self.inputs.opening(), patch.object(gate.pinned_input, "_read_pinned", changed), self.assertRaises(gate.GateError):
            gate.inspect_artifact(self.path)
        self.assertEqual(saved.read_bytes(), self.raw)
        # This context has no parser stamp check: final pin stability alone
        # must still refuse a consumer-time metadata change.
        with self.inputs.opening(), self.assertRaises(gate.GateError), gate._artifact_file(self.path):
            stamp = self.path.stat()
            os.utime(self.path, ns=(stamp.st_atime_ns, stamp.st_mtime_ns+1))

    def test_consumer_exceptions_keep_identity_while_final_pin_cleanup_still_runs(self):
        for error in (OSError("synthetic consumer"), ValueError("synthetic consumer")):
            with self.subTest(error=type(error)), self.inputs.opening(), self.assertRaises(type(error)) as raised, gate._artifact_file(self.path):
                raise error
            self.assertIs(raised.exception, error)

    def test_fdopen_proc_read_and_parser_failures_close_every_descriptor_and_hide_details(self):
        failed = []

        def fail(descriptor, *_args, **kwargs):
            self.assertFalse(kwargs["closefd"])
            failed.append(descriptor)
            raise OSError("private_marker")

        with self.inputs.opening(), patch.object(gate.os, "fdopen", side_effect=fail), self.assertRaises(gate.GateError) as error:
            gate.inspect_artifact(self.path)
        self.assertEqual(len(failed), 1)
        self.assertNotIn("private_marker", str(error.exception))
        with self.assertRaises(OSError):
            os.fstat(failed[0])
        for phase in ("proc", "self", "fd", "read"):
            def action(path, flags, _kwargs, phase=phase):
                if str(path) == phase or phase == "read" and not flags & (os.O_PATH | os.O_DIRECTORY):
                    raise OSError("private_marker")
            with self.subTest(phase=phase), self.inputs.opening(action), self.assertRaises(gate.GateError) as error:
                gate.inspect_artifact(self.path)
            self.assertNotIn("private_marker", str(error.exception))
        self.path.write_bytes(b"not gzip")
        with self.inputs.opening(), self.assertRaises(gate.GateError):
            gate.inspect_artifact(self.path)


if __name__ == "__main__":
    unittest.main()
