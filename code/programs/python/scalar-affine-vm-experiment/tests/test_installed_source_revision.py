"""Ordinary installed-profile revision controls with an inert recorder."""

import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
import hashlib

import test_producer_output_binding as controller_tests
from test_producer_output_binding import actual_controller
from test_public_cli import InstalledCliProfile

SELECTED = "a" * 40
OTHER = "b" * 40


class RecorderReached(Exception):
    """Stop before runtime metadata is accepted or setup can run."""


class InstalledSourceRevisionTests(unittest.TestCase):
    def _profile(self, revision):
        root = Path(__file__).parent
        return InstalledCliProfile(
            root / "owned-interpreter",
            root,
            (root / "owned-rows", root / "owned-config", root / "owned-graph"),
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
        calls = []

        def record(executable, cwd):
            calls.append((executable, cwd))
            raise RecorderReached

        with self.assertRaisesRegex(ValueError, "installed profile source revision"):
            actual_controller(profile, {}, source_revision=SELECTED, probe_observer=record)
        self.assertEqual(calls, [])

    def test_selected_input_snapshot_uses_one_bounded_read_per_path(self):
        with TemporaryDirectory(dir="/dev/shm") as temporary:
            root = Path(temporary)
            inputs = (root / "input-a", root / "input-b", root / "input-c")
            inputs[0].write_bytes(b"\xa1\x02")
            inputs[1].write_bytes(b"\xb3" * 4096)
            inputs[2].write_bytes(b"\xc7\x04\x05")
            profile = InstalledCliProfile(
                root / "owned-interpreter",
                root,
                inputs,
                SELECTED,
                "Python 3.13.17",
                root / "owned-captures",
            )
            snapshot = getattr(controller_tests, "installed_input_snapshot", None)
            self.assertTrue(callable(snapshot), "installed input snapshot boundary is missing")
            self.assertEqual(
                snapshot(profile),
                [
                    {"name": "dataset.jsonl", "bytes": 2, "sha256": hashlib.sha256(b"\xa1\x02").hexdigest()},
                    {"name": "graph.json", "bytes": 4096, "sha256": hashlib.sha256(b"\xb3" * 4096).hexdigest()},
                    {"name": "run-config.json", "bytes": 3, "sha256": hashlib.sha256(b"\xc7\x04\x05").hexdigest()},
                ],
            )

            inputs[2].write_bytes(b"\xc7" * 4097)
            calls = []

            def record(executable, cwd):
                calls.append((executable, cwd))
                raise RecorderReached

            with self.assertRaisesRegex(ValueError, "selected file"):
                actual_controller(
                    profile, {}, source_revision=SELECTED, probe_observer=record
                )
        self.assertEqual(calls, [])
