"""No readable special-file open precedes regular-inode admission."""

from __future__ import annotations

import contextlib
import hashlib
import os
import stat
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_candidate as candidate


class PinnedInputsTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.path = self.root/"input"
        self.raw = b"original pinned bytes\n"
        self.path.write_bytes(self.raw)

    @contextlib.contextmanager
    def opening(self, action=None):
        real, opened = os.open, []

        def guarded(path, flags, *args, **kwargs):
            if action is not None:
                action(path, flags, kwargs)
            descriptor = real(path, flags, *args, **kwargs)
            opened.append((descriptor, path, flags, kwargs))
            return descriptor

        with patch.object(candidate.os, "open", side_effect=guarded) as mocked, patch.object(
            candidate.os, "supports_dir_fd", os.supports_dir_fd | {mocked}
        ):
            yield opened
        # Every FD created by this adapter must be closed even on refusal.
        for descriptor in {row[0] for row in opened}:
            with self.assertRaises(OSError):
                os.fstat(descriptor)

    def test_regular_bytes_empty_limits_hash_collection_and_partial_reads_are_unchanged(self):
        identity, payload = candidate._read_identity(self.path, len(self.raw), collect=True)
        self.assertEqual(payload, self.raw)
        self.assertEqual(identity, {"length": len(self.raw), "sha256": hashlib.sha256(self.raw).hexdigest()})
        with self.opening() as opened:
            self.assertEqual(candidate._read_identity(self.path, 1024), (identity, None))
        pins = [row for row in opened if row[2] & os.O_PATH]
        readable = [row for row in opened if not row[2] & (os.O_PATH | os.O_DIRECTORY)]
        self.assertEqual(len(pins), 1)
        self.assertEqual(len(readable), 1)
        self.assertEqual(readable[0][1], str(pins[0][0]))
        self.assertTrue(readable[0][2] & os.O_CLOEXEC)
        real = os.read
        with patch.object(candidate.os, "read", side_effect=lambda descriptor, size: real(descriptor, min(size, 3))):
            self.assertEqual(candidate._read_identity(self.path, 1024, collect=True), (identity, self.raw))
        self.path.write_bytes(b"")
        self.assertEqual(candidate._read_identity(self.path, 0, collect=True), ({"length": 0, "sha256": hashlib.sha256(b"").hexdigest()}, b""))

    def test_fifo_directory_symlink_hardlink_and_harmless_device_never_get_readable_leaf_opens(self):
        fifo, link, hard = self.root/"fifo", self.root/"link", self.root/"hard"
        os.mkfifo(fifo)
        link.symlink_to(self.path)
        os.link(self.path, hard)

        def no_readable_leaf(_path, flags, _kwargs):
            if not flags & (os.O_PATH | os.O_DIRECTORY):
                raise AssertionError("special inode must refuse BEFORE readable open")

        for path in (fifo, self.root, link, hard, Path("/dev/null")):
            with self.subTest(path=path), self.opening(no_readable_leaf), self.assertRaises(candidate.CandidateError):
                candidate._read_identity(path, 1024, collect=True)
        self.assertEqual(self.path.read_bytes(), self.raw)

    def test_symlink_ancestors_parent_traversal_root_and_unsupported_platform_refuse(self):
        link = self.root/"parent"
        link.symlink_to(self.root, target_is_directory=True)
        for path in (link/"input", self.root/".."/self.root.name/"input", Path("/"), self.root/"missing"):
            with self.opening(), self.assertRaises(candidate.CandidateError):
                candidate._read_identity(path, 1024)

        def no_open(*_args):
            raise AssertionError("before opening")

        for platform in ("darwin", "win32"):
            with patch.object(candidate.sys, "platform", platform), self.opening(no_open), self.assertRaises(candidate.CandidateError):
                candidate._read_identity(self.path, 1024)
        with patch.object(candidate.os, "supports_dir_fd", set()), self.assertRaises(candidate.CandidateError):
            candidate._read_identity(self.path, 1024)
        with patch.object(candidate, "hasattr", create=True, side_effect=lambda obj, name: False if name == "O_PATH" else hasattr(obj, name)), self.assertRaises(candidate.CandidateError):
            candidate._read_identity(self.path, 1024)

    def test_exact_pin_to_read_identity_is_required_even_for_a_wrong_regular_proc_target(self):
        with candidate._open_directory(self.root) as root, candidate._pin_regular(root, "input") as (pin, expected):
            # This deliberately untrusted synthetic proc-directory holds only a
            # wrong regular file; no special device/read operation is invoked.
            (self.root/str(pin)).write_bytes(b"wrong regular inode")
            with self.assertRaisesRegex(candidate.CandidateError, "differs from its pinned"), candidate._read_pinned(root, pin, expected):
                self.fail("wrong inode cannot reach reader")

    def test_path_replacement_after_pin_cannot_redirect_to_new_bytes(self):
        replacement = self.root/"replacement"
        replacement.write_bytes(b"replacement bytes")
        with candidate._open_directory(self.root) as root, self.assertRaises(candidate.CandidateError), candidate._pin_regular(root, "input") as (pin, expected):
            os.replace(replacement, self.path)
            with candidate._open_proc_fds() as proc, candidate._read_pinned(proc, pin, expected):
                self.fail("changed pinned metadata cannot reach reader")
        self.assertEqual(self.path.read_bytes(), b"replacement bytes")

    def test_pin_stamp_after_reader_remains_checked_and_descriptors_close(self):
        with self.opening(), self.assertRaisesRegex(candidate.CandidateError, "pinned input changed"), candidate._open_regular(self.path):
            self.path.write_bytes(b"changed after admitted read")

    def test_read_and_open_failures_close_every_owned_descriptor(self):
        with self.opening(), patch.object(candidate.os, "read", side_effect=OSError("private_marker")), self.assertRaises(candidate.CandidateError) as error:
            candidate._read_identity(self.path, 1024)
        self.assertNotIn("private_marker", str(error.exception))
        for phase in ("pin", "proc", "self", "fd", "read"):
            def fail(path, flags, _kwargs, phase=phase):
                if (phase == "pin" and flags & os.O_PATH or phase == "proc" and str(path) == "proc"
                        or phase in ("self", "fd") and str(path) == phase
                        or phase == "read" and not flags & (os.O_PATH | os.O_DIRECTORY)):
                    raise OSError("private_marker")
            with self.subTest(phase=phase), self.opening(fail), self.assertRaises(candidate.CandidateError):
                candidate._read_identity(self.path, 1024)

    def test_private_held_descriptor_reader_keeps_caller_ownership_and_its_guards(self):
        with candidate._open_regular(self.path) as descriptor:
            expected = candidate._read_descriptor(descriptor, 1024, collect=True)
            self.assertEqual(expected[1], self.raw)
            self.assertTrue(stat.S_ISREG(os.fstat(descriptor).st_mode))
        with candidate._open_regular(self.path) as descriptor, self.assertRaisesRegex(candidate.CandidateError, "byte limit"):
            candidate._read_descriptor(descriptor, 1)
        directory = os.open(self.root, os.O_RDONLY | os.O_DIRECTORY)
        try:
            with self.assertRaisesRegex(candidate.CandidateError, "regular file"):
                candidate._read_descriptor(directory, 1024)
        finally:
            os.close(directory)
        with candidate._open_regular(self.path) as descriptor, patch.object(candidate.os, "read", return_value=b"x"*1025), self.assertRaisesRegex(candidate.CandidateError, "byte limit"):
            candidate._read_descriptor(descriptor, 1024)

    def test_fixed_proc_self_never_uses_numeric_pid_or_an_ordinary_path_fallback(self):
        with self.opening() as opened, patch.object(candidate.os, "getpid", side_effect=AssertionError("no numeric PID assumption")):
            self.assertEqual(candidate._read_identity(self.path, 1024, collect=True)[1], self.raw)
        self_opens = [row for row in opened if row[1] == "self"]
        fd_opens = [row for row in opened if row[1] == "fd"]
        self.assertEqual(len(self_opens), 1)
        self.assertEqual(len(fd_opens), 1)
        self.assertTrue(self_opens[0][2] & os.O_DIRECTORY)
        self.assertFalse(self_opens[0][2] & os.O_NOFOLLOW)
        self.assertTrue(fd_opens[0][2] & os.O_NOFOLLOW)

    def test_private_leaf_pin_rejects_scope_widening_names_before_open(self):
        with candidate._open_directory(self.root) as root:
            for name in (None, "", ".", "..", "../input", "a/input", "private_marker\x00"):
                with patch.object(candidate.os, "open", side_effect=AssertionError("before pin")), self.assertRaises(candidate.CandidateError), candidate._pin_regular(root, name):
                    self.fail("unreachable")

    def test_reusable_directory_guard_and_initial_open_failure_close_without_fallback(self):
        def no_open(*_args):
            raise AssertionError("before opening")

        with self.opening(no_open), self.assertRaises(candidate.CandidateError), candidate._open_directory(self.root/".."):
            self.fail("unreachable")
        with self.opening(lambda *_args: (_ for _ in ()).throw(OSError("private_marker"))), self.assertRaises(candidate.CandidateError), candidate._open_directory(self.root):
            self.fail("unreachable")

    def test_held_reader_detects_post_stream_stamp_changes_independently_of_pin_check(self):
        real, changed = os.read, False

        def mutate(descriptor, size):
            nonlocal changed
            chunk = real(descriptor, size)
            if chunk and not changed:
                changed = True
                self.path.write_bytes(b"x"*len(self.raw))
            return chunk

        with self.opening(), self.assertRaisesRegex(candidate.CandidateError, "input changed while being read"), candidate._open_regular(self.path) as descriptor, patch.object(
            candidate.os, "read", side_effect=mutate
        ):
            candidate._read_descriptor(descriptor, 1024)


if __name__ == "__main__":
    unittest.main()
