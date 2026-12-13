"""Deterministic protocol transcripts; no real network or producer execution."""
import copy
import json
import unittest
from unittest.mock import patch

from test_release_state import state_fixture, compact
from scalar_affine_vm_experiment.release_read import read_release_state_capsule, validate_relative_path
from scalar_affine_vm_experiment.release_read_http import anonymous_github_get

BASE = "/repos/adhithyan15/coding-adventures/"
SHA = "a" * 40
TAG = "nn59-affine-v1-" + SHA + "-fixture"
RELEASE = BASE + "releases/tags/" + TAG
REF = BASE + "git/ref/tags/" + TAG
ASSETS = BASE + "releases/7/assets?per_page=100&page="


def fixture():
    _, _, state = state_fixture()
    release = {"id": 7, **state["release"]}
    release["assets"] = []  # Embedded list is deliberately not authoritative.
    return {RELEASE: (200, compact(release)), REF: (200, compact({"object": {"type": "commit", "sha": SHA}})), ASSETS+"1": (200, compact(state["release"]["assets"])), ASSETS+"2": (200, b"[]")}


class Transcript:
    def __init__(self, responses):
        self.responses = responses
        self.calls = []
    def get(self, path, *, max_bytes, timeout_seconds):
        assert max_bytes == 65536 and 0 < timeout_seconds <= 3
        self.calls.append(path)
        response = self.responses[path]
        return response() if callable(response) else response


class ReleaseReadTests(unittest.TestCase):
    def test_existing_transcript_is_complete_and_caller_state_unchanged(self):
        responses = fixture(); before = copy.deepcopy(responses); transport = Transcript(responses)
        raw = read_release_state_capsule(TAG, get=transport.get, now=lambda: 0.0)
        _, _, expected = state_fixture()
        expected["release"]["assets"].sort(key=lambda row: row["name"])
        self.assertEqual(raw, compact(expected))
        self.assertEqual(transport.calls, [RELEASE,REF,ASSETS+"1",ASSETS+"2"]*2)
        self.assertEqual(responses,before)
