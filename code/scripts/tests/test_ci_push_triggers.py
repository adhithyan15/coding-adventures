"""Tests for `ci_push_triggers.py` (CI-S19, "Why a PR-less branch is free").

The refusals are the negative controls: each is a workflow that would make a
branch push start CI. Workflows are in-memory text; nothing is patched.
"""

from __future__ import annotations

import io
import os
import stat
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace

import yaml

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


# Each of these would load "successfully" with `safe_load`, dropping one value.
DUPLICATES = {
    "`on` then `true`": "on: push\ntrue: {pull_request: null}\n",
    "`on` then `True`": "on: push\nTrue: {pull_request: null}\n",
    "`on` then `yes`": "on: push\nyes: {pull_request: null}\n",
    "repeated `on`": "on: push\non: workflow_dispatch\n",
    "repeated quoted `on`": "'on': push\n\"on\": workflow_dispatch\n",
    "repeated `push`": "on:\n  push:\n  push:\n    branches: [main]\n",
    "repeated `branches`": (
        "on:\n  push:\n    branches: ['**']\n    branches: [main]\n"
    ),
    "deep, far from `on`": (
        "on: workflow_dispatch\njobs:\n  a:\n    steps:\n      - {run: x, run: y}\n"
    ),
    "inside an inline merge source": (
        "on: workflow_dispatch\nenv:\n  <<: {a: 1, a: 2}\n"
    ),
    "repeated merge key": (
        "on: workflow_dispatch\nx: &x {a: 1}\nenv:\n  <<: *x\n  <<: *x\n"
    ),
    "equal numbers": "on: workflow_dispatch\nenv: {1: a, 1.0: b}\n",
    "`!!value` spelling of `push`": (
        "on:\n  push:\n  !!value push: {branches: [main]}\n"
    ),
    "`=` then the string": 'on: workflow_dispatch\nenv: {=: a, "=": b}\n',
    "two spellings of merge": (
        "on:\n  <<: {push: null}\n  !!merge z: {push: {branches: [main]}}\n"
    ),
    "merge key that is a list": (
        "on:\n  <<: {push: null}\n  !!merge [z]: {push: {branches: [main]}}\n"
    ),
}

# Normal workflows that the duplicate-key rule must not catch.
NOT_DUPLICATES = {
    "same key in sibling mappings": (
        "on:\n  push:\n    branches: [main]\n  pull_request:\n"
        "    branches: [main]\n"
        "jobs:\n  a: {runs-on: x}\n  b: {runs-on: x}\n"
    ),
    "anchor and alias": (
        "on: workflow_dispatch\nenv: &e {a: 1}\njobs:\n  a:\n    env: *e\n"
    ),
    "merge then override": (
        "on: workflow_dispatch\nx: &x {a: 1}\nenv:\n  <<: *x\n  a: 2\n"
    ),
    "merge of two maps sharing a key": (
        "on: workflow_dispatch\nx: &x {a: 1}\ny: &y {a: 2}\nenv:\n  <<: [*x, *y]\n"
    ),
    "quoted and merge-like keys": (
        "on: workflow_dispatch\nenv: {'<<': a, '=': b, 'true': c, true: d}\n"
    ),
}


def invoke(read):
    lines: list[str] = []
    return triggers.main(read_workflows=read, out=lines.append), "\n".join(lines)


def follower(sources="[Source]", extra=""):
    return f"on:\n  workflow_run:\n    workflows: {sources}\n{extra}"


class BranchEventTest(unittest.TestCase):
    def assert_refused(self, event, reason):
        for text in (f"on: {event}", f"on: [pull_request, {event}]"):
            found = triggers.check({"x.yml": text})
            self.assertEqual(len(found), 1, found)
            self.assertIn(reason, found[0])

    def test_delete(self):
        self.assert_refused("delete", "delete runs when a branch is deleted")

    def test_check_suite(self):
        self.assert_refused("check_suite", "check_suite runs")

    def test_check_run(self):
        self.assert_refused("check_run", "check_run runs")

    def test_status(self):
        self.assert_refused("status", "status runs on a commit status")


class WorkflowRunTest(unittest.TestCase):
    def check(self, source, **others):
        files = {"source.yml": f"name: Source\n{source}"}
        files |= {f"{name}.yml": text for name, text in others.items()}
        return triggers.check(files)

    def test_following_a_safe_workflow_passes(self):
        for source in ("on: pull_request", "on: {push: {branches: [main]}}"):
            self.assertEqual(self.check(source, next=follower()), [])

    def test_following_a_branch_push_workflow_fails(self):
        for source in ("on: push", "on: delete", "on: status"):
            found = self.check(source, next=follower())
            self.assertIn("next.yml: workflow_run follows Source", found)

    def test_chains_are_followed_to_any_length(self):
        found = self.check(
            "on: create",
            a="name: A\n" + follower(),
            b="name: B\n" + follower("[A]"),
        )
        self.assertIn("a.yml: workflow_run follows Source", found)
        self.assertIn("b.yml: workflow_run follows A", found)

    def test_a_cycle_without_a_push_passes(self):
        files = {
            "a.yml": "name: A\n" + follower("B"),
            "b.yml": "name: B\n" + follower("A"),
        }
        self.assertEqual(triggers.check(files), [])

    def test_a_main_only_filter_stops_the_chain(self):
        safe = follower(extra="    branches: [main, '!x']\n")
        self.assertEqual(
            self.check("on: push", next=safe), ["source.yml: push has no branch filter"]
        )
        for extra in ("    branches: ['**']\n", "    branches-ignore: [main]\n"):
            found = self.check("on: push", next=follower(extra=extra))
            self.assertEqual(len(found), 2, found)

    def test_what_cannot_be_followed_fails(self):
        for text, reason in (
            ("on: workflow_run", "names no workflows"),
            ("on: {workflow_run: {types: [completed]}}", "names no workflows"),
            (follower("[Elsewhere]"), "unknown Elsewhere"),
        ):
            found = self.check("on: pull_request", next=text)
            self.assertEqual(len(found), 1, found)
            self.assertIn(reason, found[0])

    def test_an_unnamed_or_unreadable_source(self):
        files = {
            "s.yml": "on: push",
            "n.yml": follower("[.github/workflows/s.yml]"),
        }
        self.assertIn(
            "n.yml: workflow_run follows .github/workflows/s.yml",
            triggers.check(files),
        )
        found = triggers.check({"bad.yml": "on: [", "n.yml": follower("[x]")})
        self.assertIn("n.yml: workflow_run follows unknown x", found)


class PushTriggerTest(unittest.TestCase):
    def test_negative_controls_are_refused(self):
        for text, reason in REFUSED.items():
            with self.subTest(text=text):
                status, output = invoke(lambda text=text: {"x.yml": text})
                self.assertEqual(status, 1)
                self.assertIn("x.yml: ", output)
                self.assertIn(reason, output)

    def test_duplicate_keys_are_refused(self):
        for case, text in DUPLICATES.items():
            with self.subTest(case):
                self.assertEqual(
                    triggers.check({"x.yml": text}),
                    ["x.yml: cannot parse: DuplicateKey"],
                )

    def test_keys_that_only_look_repeated_pass(self):
        for case, text in NOT_DUPLICATES.items():
            with self.subTest(case):
                self.assertEqual(triggers.check({"x.yml": text}), [])

    def test_the_shared_yaml_loader_is_left_alone(self):
        text = "on: push\non: workflow_dispatch\n"
        self.assertEqual(yaml.safe_load(text), {True: "workflow_dispatch"})

    def test_a_non_scalar_key_is_refused(self):
        for key in ("[a]", "!!str {=: push}"):
            with self.subTest(key):
                found = triggers.check({"x.yml": f"on: push\n? {key}\n: b\n"})
                self.assertEqual(found, ["x.yml: cannot parse: NonScalarKey"])

    def test_alias_and_size_limits(self):
        def aliases(count):
            refs = ", ".join(["*a"] * count)
            return f"on: workflow_dispatch\nx: &a 1\ny: [{refs}]\n"

        def sized(length):
            head = "on: workflow_dispatch\n#"
            return head + "x" * (length - len(head))

        self.assertEqual(triggers.check({"x.yml": aliases(triggers.MAX_ALIASES)}), [])
        self.assertEqual(
            triggers.check({"x.yml": aliases(triggers.MAX_ALIASES + 1)}),
            ["x.yml: cannot parse: TooManyAliases"],
        )
        self.assertEqual(triggers.check({"x.yml": sized(triggers.MAX_BYTES)}), [])
        self.assertEqual(
            triggers.check({"x.yml": sized(triggers.MAX_BYTES + 1)}),
            [f"x.yml: larger than {triggers.MAX_BYTES} bytes"],
        )

    def test_a_bug_in_the_inspection_is_not_reported_as_bad_yaml(self):
        def broken(document):
            raise KeyError("bug")

        with self.assertRaises(KeyError):
            triggers.check({"x.yml": ALLOWED[0]}, inspect=broken)

    def test_a_file_that_will_not_load_does_not_hide_the_others(self):
        found = triggers.check({"a.yml": "on: [push", "b.yml": "on: push"})
        self.assertEqual(
            found,
            ["a.yml: cannot parse: ParserError", "b.yml: push has no branch filter"],
        )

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
        with tempfile.TemporaryDirectory() as folder:
            directory = Path(folder)
            for name in ("a.yml", "b.yaml", "README.md"):
                (directory / name).write_bytes(name.encode())
            self.assertEqual(
                triggers.read_workflow_files(directory),
                {"a.yml": "a.yml", "b.yaml": "b.yaml"},
            )

    def test_line_ends_reach_the_check_untranslated(self):
        with tempfile.TemporaryDirectory() as folder:
            directory = Path(folder)
            (directory / "a.yml").write_bytes(b"on: workflow_dispatch\rx: 1\r\n")
            read = triggers.read_workflow_files(directory)
        self.assertEqual(read["a.yml"], "on: workflow_dispatch\rx: 1\r\n")
        self.assertEqual(len(triggers.check(read)), 1)

    def test_odd_line_terminators_are_refused_before_parsing(self):
        for odd in ("\x85", "\u2028", "\u2029", "\r", "\x0b", "\x0c", "\x1c"):
            with self.subTest(odd=repr(odd)):
                text = f"on: workflow_dispatch\n# a{odd}on: push\n"
                self.assertEqual(
                    triggers.check({"x.yml": text}),
                    ["x.yml: has a line terminator other than \\n"],
                )

    def test_unix_and_windows_line_ends_pass(self):
        for end in ("\n", "\r\n"):
            text = f"on: workflow_dispatch{end}name: x{end}"
            self.assertEqual(triggers.check({"x.yml": text}), [])

    def refused(self, directory):
        status, output = invoke(lambda: triggers.read_workflow_files(directory))
        self.assertEqual(status, 1)
        return output

    def test_a_symlink_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            directory = Path(folder)
            (directory / "target").write_text("on: workflow_dispatch")
            (directory / "a.yml").symlink_to(directory / "target")
            self.assertIn("a.yml is not a regular file", self.refused(directory))

    def test_a_fifo_and_a_directory_are_refused(self):
        for make in (os.mkfifo, os.mkdir):
            with self.subTest(make.__name__), tempfile.TemporaryDirectory() as folder:
                make(Path(folder) / "a.yml")
                self.assertIn("not a regular file", self.refused(Path(folder)))

    def test_the_read_is_bounded(self):
        sizes = []

        class Endless(io.BytesIO):
            def read(self, size=-1):
                sizes.append(size)
                return b"#" * size

        entry = SimpleNamespace(
            name="a.yml",
            suffix=".yml",
            lstat=lambda: SimpleNamespace(st_mode=stat.S_IFREG),
            open=lambda mode: Endless(),
        )
        directory = SimpleNamespace(iterdir=lambda: [entry])
        self.assertIn("a.yml is larger than", self.refused(directory))
        self.assertEqual(sizes, [triggers.MAX_BYTES + 1])

    def test_bytes_that_are_not_utf8_fail(self):
        with tempfile.TemporaryDirectory() as folder:
            (Path(folder) / "a.yml").write_bytes(b"on: \xff")
            self.assertIn("UnicodeDecodeError", self.refused(Path(folder)))

    def test_no_workflows_or_unreadable_fails_closed(self):
        self.assertEqual(invoke(dict)[0], 1)

        def broken():
            raise FileNotFoundError("gone")

        status, output = invoke(broken)
        self.assertEqual(status, 1)
        self.assertIn("cannot read", output)


if __name__ == "__main__":
    unittest.main()
