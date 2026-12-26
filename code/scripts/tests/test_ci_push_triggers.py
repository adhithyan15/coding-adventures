"""Tests for `ci_push_triggers.py` (spec CI-S21).

The refusals are the negative controls: each is a workflow that would make a
branch push start CI. Workflows are in-memory text; nothing is patched.
"""

from __future__ import annotations

import sys
import unittest
from pathlib import Path
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import ci_push_triggers as triggers

REFUSED = {
    "on: push": "no branch filter",
    "on: [pull_request, push]": "no branch filter",
    "on:\n  push:\n": "no branch filter",
    "on:\n  push:\n    paths: [a]\n": "no branch filter",
    "on:\n  push:\n    branches: [main, 'claude/**']\n": "matches claude/**",
    "on:\n  push:\n    branches: ['**']\n": "matches **",
    "on:\n  push:\n    branches: dev\n": "matches dev",
    "on:\n  push:\n    branches: []\n": "non-empty",
    "on:\n  push:\n    branches-ignore: [main]\n": "branches-ignore",
    "on:\n  push:\n    tags: [v*]\n    branches: [release]\n": "matches release",
    "on:\n  push: yes\n": "not a mapping",
    "on: create": "first pushed",
    "'on': push": "no branch filter",
    "name: nothing": "no readable",
    "- a\n- b\n": "not a workflow",
    "on: [push": "cannot parse",
    # Not a YAMLError: safe_load raises ValueError for this date.
    "on: workflow_dispatch\nwhen: 2030-13-45\n": "cannot parse: ValueError",
    "on: [[push]]": "no readable",
    "on: [pull_request, {push: null}]": "no readable",
    "on: []": "no readable",
    "on:\n  1: null\n": "trigger name",
    "on:\n  push:\n    branches: [[main]]\n": "list of strings",
    "on:\n  push:\n    branches: [main, 5]\n": "list of strings",
    "on:\n  push:\n    tags:\n": "tag filter",
    "on:\n  push:\n    tags: []\n": "tag filter",
    "on:\n  push:\n    tags: ''\n": "tag filter",
    "on:\n  push:\n    tags: {a: b}\n": "tag filter",
    "on:\n  push:\n    tags-ignore: [[v]]\n": "tag filter",
    "on:\n  push:\n    branches: [main]\n    tags: []\n": "tag filter",
    "'on': workflow_dispatch\non: push\n": "both",
}

ALLOWED = (
    "on:\n  push:\n    branches: [main]\n  pull_request:\n",
    "on:\n  push:\n    branches: main\n",
    "on:\n  push:\n    branches: [main, '!wip']\n",
    "on:\n  push:\n    tags: ['v*']\n",
    "on:\n  push:\n    tags: v1\n",
    "on:\n  push:\n    tags-ignore: ['v*']\n",
    "on: [pull_request, workflow_dispatch]",
    "on: workflow_dispatch",
)


def invoke(read):
    lines: list[str] = []
    return triggers.main(read_workflows=read, out=lines.append), "\n".join(lines)


class PushTriggerTest(unittest.TestCase):
    def test_negative_controls_are_refused(self):
        for text, reason in REFUSED.items():
            with self.subTest(text=text):
                status, output = invoke(lambda text=text: {"x.yml": text})
                self.assertEqual(status, 1)
                self.assertIn("x.yml: ", output)
                self.assertIn(reason, output)

    def test_main_only_and_tag_only_pass(self):
        for text in ALLOWED:
            with self.subTest(text=text):
                self.assertEqual(triggers.check({"x.yml": text}), [])
        status, output = invoke(lambda: {"a.yml": ALLOWED[0]})
        self.assertEqual(status, 0)
        self.assertIn("1 workflows", output)

    def test_one_bad_file_fails_the_set(self):
        found = triggers.check({"a.yml": ALLOWED[0], "b.yml": "on: push"})
        self.assertEqual(found, ["b.yml: push has no branch filter"])

    def test_only_workflow_files_are_read(self):
        def entry(name):
            path = Path(name)
            return SimpleNamespace(
                name=name, suffix=path.suffix, read_text=lambda encoding: name
            )

        names = ["a.yml", "b.yaml", "README.md"]
        directory = SimpleNamespace(iterdir=lambda: [entry(n) for n in names])
        self.assertEqual(
            triggers.read_workflow_files(directory),
            {"a.yml": "a.yml", "b.yaml": "b.yaml"},
        )

    def test_no_workflows_or_unreadable_fails_closed(self):
        self.assertEqual(invoke(dict)[0], 1)

        def broken():
            raise FileNotFoundError("gone")

        status, output = invoke(broken)
        self.assertEqual(status, 1)
        self.assertIn("cannot read", output)


if __name__ == "__main__":
    unittest.main()
