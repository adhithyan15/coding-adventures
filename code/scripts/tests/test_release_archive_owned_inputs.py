"""Owned archive faults over harmless bytes, without host/import replacement."""

from __future__ import annotations

import gzip
import hashlib
import io
import os
import sys
import tarfile
import tempfile
import unittest
from contextlib import contextmanager
from pathlib import Path
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import release_gate as gate
from release_gate import (
    _ArtifactInput,
    _borrow_artifact_file,
    _inspect_archive_input,
    _inspect_artifact_with,
)


def original():
    info = tarfile.TarInfo("demo-0.1.0/fixture")
    info.size, info.mode = 3, 0o644
    return gzip.compress(info.tobuf(format=tarfile.USTAR_FORMAT) + b"abc" + bytes(509 + 1024), mtime=0)


def snapshot(view):
    return os.fstat(view.fileno())


class OwnedArchiveInputsTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.path = Path(temp.name) / "demo-0.1.0.crate"
        self.raw = original()
        self.path.write_bytes(self.raw)
        self.events, self.descriptors = [], []

    @contextmanager
    def lease(self, path):
        self.events.append("lease-enter")
        try:
            with gate.pinned_input._open_regular(path) as descriptor:
                self.descriptors.append(descriptor)
                yield descriptor
        finally:
            self.events.append("lease-exit")

    def inspect(self, *, lease=None, wrap=None, metadata=snapshot):
        return _inspect_artifact_with(self.path, expected_root="demo-0.1.0",
                                      open_regular=self.lease if lease is None else lease,
                                      wrap_view=os.fdopen if wrap is None else wrap, snapshot=metadata)

    def closed(self):
        self.assertEqual(len(self.descriptors), 1)
        with self.assertRaises(OSError):
            os.fstat(self.descriptors[0])
        self.assertEqual(self.events.count("lease-enter"), 1)
        self.assertEqual(self.events.count("lease-exit"), 1)

    def test_real_composition_matches_public_original_members_length_hash(self):
        result = self.inspect()
        self.closed()
        direct = gate.inspect_artifact(self.path)
        self.assertEqual(result, direct)
        self.assertEqual((result.members, result.sha256, result.length),
                         ({"fixture": b"abc"}, hashlib.sha256(self.raw).hexdigest(), len(self.raw)))
        self.assertEqual(gate.artifact_members(self.path), result.members)

    def test_legacy_view_retains_native_borrowing_and_owner_cleanup(self):
        with gate._artifact_file(self.path) as view:
            descriptor = view.fileno()
            self.assertFalse(os.get_inheritable(descriptor))
            view.close()
            self.assertEqual(os.fstat(descriptor).st_size, len(self.raw))
        with self.assertRaises(OSError):
            os.fstat(descriptor)

    def test_unsupported_owner_refuses_before_any_wrapper_or_snapshot(self):
        calls = []
        @contextmanager
        def unsupported(path):
            calls.append("unsupported")
            raise gate.pinned_input.CandidateError("unsupported owned fixture")
            yield  # pragma: no cover — gives the refusing factory its context protocol
        def forbidden(*args, **kwargs):
            self.fail("unavailable owner must not create a view or query metadata")
        with self.assertRaisesRegex(gate.GateError, "pinned regular artifact input admission refused"):
            self.inspect(lease=unsupported, wrap=forbidden, metadata=forbidden)
        self.assertEqual(calls, ["unsupported"])
        self.assertEqual(self.descriptors, [])

    def test_bad_root_precedes_owner_acquisition(self):
        def forbidden(*args, **kwargs):
            self.fail("bad root must precede owner acquisition")
        with self.assertRaisesRegex(gate.GateError, "invalid expected artifact root"):
            _inspect_artifact_with(self.path, expected_root="../private", open_regular=forbidden,
                                   wrap_view=forbidden, snapshot=forbidden)

    def test_wrapper_failure_closes_real_descriptor_and_omits_private_text(self):
        seen = []
        def fail(descriptor, mode, *, buffering, closefd):
            seen.append((descriptor, mode, buffering, closefd))
            raise OSError("private input detail")
        with self.assertRaises(gate.GateError) as error:
            self.inspect(wrap=fail)
        self.closed()
        self.assertEqual(seen, [(self.descriptors[0], "rb", 0, False)])
        self.assertNotIn("private input detail", str(error.exception))
        self.assertEqual(error.exception.code, "ARTIFACT")

    def test_borrowed_close_does_not_close_owner_and_consumer_error_identity_survives(self):
        class Consumer(Exception):
            pass
        problem = Consumer("owned consumer")
        with self.assertRaises(Consumer) as error, _borrow_artifact_file(self.path, self.lease, os.fdopen) as view:
            descriptor = view.fileno()
            self.assertFalse(os.get_inheritable(descriptor))
            view.close()
            self.assertEqual(os.fstat(descriptor).st_size, len(self.raw))
            raise problem
        self.assertIs(error.exception, problem)
        self.closed()

    def test_actual_wrapper_cleanup_order_and_enter_failure(self):
        events = self.events
        class View:
            def __init__(self, handle, fail=False):
                self.handle, self.fail = handle, fail
            def __enter__(self):
                events.append("view-enter")
                if self.fail:
                    self.handle.close()
                    raise OSError("private enter")
                return self.handle
            def __exit__(self, *exc):
                events.append("view-exit")
                return self.handle.__exit__(*exc)
        def normal(descriptor, mode, **options):
            return View(os.fdopen(descriptor, mode, **options))
        self.inspect(wrap=normal)
        self.closed()
        self.assertEqual(events, ["lease-enter", "view-enter", "view-exit", "lease-exit"])
        self.events.clear(); self.descriptors.clear()
        def failing(descriptor, mode, **options):
            return View(os.fdopen(descriptor, mode, **options), fail=True)
        with self.assertRaises(gate.GateError):
            self.inspect(wrap=failing)
        self.closed()
        self.assertEqual(events, ["lease-enter", "view-enter", "lease-exit"])

    def test_complete_owned_metadata_pair_drifts_without_becoming_kernel_evidence(self):
        calls = []
        def changed(view):
            actual = snapshot(view)
            fields = {name: getattr(actual, name) for name in
                      ("st_dev", "st_ino", "st_size", "st_mode", "st_uid", "st_gid", "st_nlink", "st_mtime_ns", "st_ctime_ns")}
            calls.append(fields)
            if len(calls) == 2:
                fields["st_ctime_ns"] += 1
            return SimpleNamespace(**fields)
        with self.assertRaisesRegex(gate.GateError, "artifact input changed while being inspected"):
            self.inspect(metadata=changed)
        self.assertEqual(len(calls), 2)
        self.closed()

    def test_actual_owned_fixture_mutation_is_refused_at_stability_handoff(self):
        calls = []
        def changed(view):
            calls.append("snapshot")
            if len(calls) == 2:
                self.path.write_bytes(self.raw + b"changed")
            return snapshot(view)
        with self.assertRaises(gate.GateError):
            self.inspect(metadata=changed)
        self.assertEqual(calls, ["snapshot", "snapshot"])
        self.closed()

    def test_core_uses_only_owned_read_and_snapshot_without_native_descriptor(self):
        reads, stats = [], []
        stream = io.BytesIO(self.raw)
        class ReadOnly:
            def read(self, count):
                reads.append(count)
                return stream.read(count)
        def metadata():
            stats.append("snapshot")
            return SimpleNamespace(st_dev=1, st_ino=2, st_size=len(self.raw), st_mode=0o100600,
                                   st_uid=0, st_gid=0, st_nlink=1, st_mtime_ns=3, st_ctime_ns=4)
        result = _inspect_archive_input("demo-0.1.0", _ArtifactInput(ReadOnly(), metadata))
        self.assertEqual(result.members, {"fixture": b"abc"})
        self.assertEqual(stats, ["snapshot", "snapshot"])
        self.assertTrue(reads)
        self.assertTrue(all(type(count) is int and count >= 0 for count in reads))

    def test_owned_read_failure_and_baseexception_cleanup_are_not_success(self):
        class Interrupted(BaseException):
            pass
        for problem in (OSError("private metadata"), Interrupted("owned interrupt")):
            self.events.clear(); self.descriptors.clear()
            def fail(view, problem=problem):
                raise problem
            with self.assertRaises(gate.GateError if isinstance(problem, OSError) else Interrupted) as error:
                self.inspect(metadata=fail)
            self.closed()
            if isinstance(problem, OSError):
                self.assertNotIn("private metadata", str(error.exception))
            else:
                self.assertIs(error.exception, problem)

    def test_owner_cleanup_failure_refuses_result_after_view_cleanup(self):
        @contextmanager
        def owner(path):
            with self.lease(path) as descriptor:
                yield descriptor
            raise gate.pinned_input.CandidateError("private cleanup")
        with self.assertRaisesRegex(gate.GateError, "pinned regular artifact input admission refused"):
            self.inspect(lease=owner)
        self.closed()


    def test_owned_read_and_view_exit_failures_still_release_actual_owner(self):
        events = self.events
        class View:
            def __init__(self, handle, stage):
                self.handle, self.stage = handle, stage
            def __enter__(self):
                return self
            def fileno(self):
                return self.handle.fileno()
            def read(self, count):
                if self.stage == "read":
                    raise OSError("private read detail")
                return self.handle.read(count)
            def __exit__(self, *exc):
                events.append("view-exit")
                self.handle.close()
                if self.stage == "exit":
                    raise OSError("private close detail")
        for stage in ("read", "exit"):
            self.events.clear(); self.descriptors.clear()
            def wrap(descriptor, mode, stage=stage, **options):
                return View(os.fdopen(descriptor, mode, **options), stage)
            with self.assertRaises(gate.GateError) as error:
                self.inspect(wrap=wrap)
            self.assertNotIn("private", str(error.exception))
            self.closed()
            self.assertEqual(events, ["lease-enter", "view-exit", "lease-exit"])

    def test_real_malformed_archive_refuses_and_releases_actual_owner(self):
        self.path.write_bytes(b"not a gzip archive")
        with self.assertRaisesRegex(gate.GateError, "invalid or unreadable artifact archive"):
            self.inspect()
        self.closed()

    def test_owned_metadata_guards_precede_any_stream_reads(self):
        for field, value, reason in (("st_mode", 0o040700, "regular single-link"),
                                     ("st_nlink", 2, "regular single-link"),
                                     ("st_size", 67108865, "compressed artifact exceeds")):
            reads = []
            class Reader:
                def __init__(self, collector):
                    self.reads = collector
                def read(self, count):
                    self.reads.append(count)
                    raise AssertionError("metadata refusal must precede stream reads")
            data = {"st_dev": 1, "st_ino": 2, "st_size": len(self.raw), "st_mode": 0o100600,
                    "st_uid": 0, "st_gid": 0, "st_nlink": 1, "st_mtime_ns": 3, "st_ctime_ns": 4}
            data[field] = value
            with self.assertRaisesRegex(gate.GateError, reason):
                _inspect_archive_input("demo-0.1.0", _ArtifactInput(Reader(reads), lambda data=data: SimpleNamespace(**data)))
            self.assertEqual(reads, [])


if __name__ == "__main__":
    unittest.main()
