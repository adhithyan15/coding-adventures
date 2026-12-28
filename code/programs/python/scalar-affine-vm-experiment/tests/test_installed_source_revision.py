"""Ordinary installed-profile revision controls with an inert recorder."""

import unittest
from pathlib import Path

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
