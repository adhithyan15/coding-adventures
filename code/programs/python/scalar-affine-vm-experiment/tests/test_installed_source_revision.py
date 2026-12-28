"""Ordinary installed-profile revision controls with an inert recorder."""

import hashlib
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

import test_producer_output_binding as controller_tests
from test_producer_output_binding import actual_controller
from test_public_cli import InstalledCliProfile

SELECTED = "a" * 40
OTHER = "b" * 40


class RecorderReached(Exception):
    """Stop before runtime metadata is accepted or setup can run."""


class InstalledSourceRevisionTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls._temporary = TemporaryDirectory(dir="/dev/shm")
        cls._root = Path(cls._temporary.name)
        cls._inputs = (cls._root / "input-a", cls._root / "input-b", cls._root / "input-c")
        cls._inputs[0].write_bytes(b"\xa1\x02")
        cls._inputs[1].write_bytes(b"\xb3" * 4096)
        cls._inputs[2].write_bytes(b"\xc7\x04\x05")

    @classmethod
    def tearDownClass(cls):
        cls._temporary.cleanup()

    def _profile(self, revision):
        root = self._root
        return InstalledCliProfile(
            root / "owned-interpreter",
            root,
            self._inputs,
            revision,
            "Python 3.13.17",
            root / "owned-captures",
        )

    def test_explicit_matching_revision_reaches_inert_recorder_once(self):
        profile = self._profile(SELECTED)
        calls = []

        def record(executable, cwd):
            calls.append((executable, cwd))
            raise RecorderReached

        with self.assertRaises(RecorderReached):
            actual_controller(profile, {}, source_revision=SELECTED, probe_observer=record)
        self.assertEqual(calls, [(profile.executable, profile.cwd)])

    def test_explicit_mismatched_revision_stops_before_inert_recorder(self):
        profile = self._profile(OTHER)
        profile = InstalledCliProfile(
            profile.executable,
            profile.cwd,
            (self._root / "absent-a", self._root / "absent-b", self._root / "absent-c"),
            profile.source_revision,
            profile.runtime,
            profile.captures,
        )
        calls = []

        def record(executable, cwd):
            calls.append((executable, cwd))
            raise RecorderReached

        with self.assertRaisesRegex(ValueError, "installed profile source revision"):
            actual_controller(profile, {}, source_revision=SELECTED, probe_observer=record)
        self.assertEqual(calls, [])

    def test_selected_input_snapshot_uses_one_bounded_read_per_path(self):
        profile = self._profile(SELECTED)
        snapshot = getattr(controller_tests, "installed_input_snapshot", None)
        self.assertTrue(callable(snapshot), "installed input snapshot boundary is missing")
        self.assertEqual(
            snapshot(profile),
            [
                {"name": "dataset.jsonl", "bytes": 2, "sha256": hashlib.sha256(b"\xa1\x02").hexdigest()},
                {"name": "graph.json", "bytes": 3, "sha256": hashlib.sha256(b"\xc7\x04\x05").hexdigest()},
                {"name": "run-config.json", "bytes": 4096, "sha256": hashlib.sha256(b"\xb3" * 4096).hexdigest()},
            ],
        )

        calls = []

        def record(executable, cwd):
            calls.append((executable, cwd))
            raise RecorderReached

        self._inputs[2].write_bytes(b"\xc7" * 4097)
        try:
            with self.assertRaisesRegex(ValueError, "selected file"):
                actual_controller(
                    profile, {}, source_revision=SELECTED, probe_observer=record
                )
        finally:
            self._inputs[2].write_bytes(b"\xc7\x04\x05")
        self.assertEqual(calls, [])
