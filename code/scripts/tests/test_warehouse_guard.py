"""Tests for warehouse_guard.py (CI-S18).

Every rule is fed data directly: parsed workflow mappings, branch names and
added lines. Each check has a negative control that proves it can fail, and
the last test runs the real script against this repository's own HEAD.
"""

from __future__ import annotations

import subprocess
import sys
import tempfile
import typing
import unittest
from pathlib import Path

import yaml

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))

import warehouse_guard as guard

BRANCH = "warehouse/claude-01afqkxb-doc-shard"

#: A container-only path, built from the guard's own list so this file never
#: holds one literally (the guard scans its own shelf when it is backed up).
LEAK = guard.CONTAINER_PATHS[0] + "/x"


def wf(text: str) -> object:
    """A workflow, parsed the way GitHub's YAML 1.1 reads it (``on`` -> True)."""
    return yaml.safe_load(text)


class BranchNames(unittest.TestCase):
    def test_accepts_a_plain_warehouse_name(self) -> None:
        self.assertEqual(guard.branch_problems(BRANCH), [])
        self.assertEqual(guard.branch_problems("warehouse/a/b-c_d.e"), [])

    def test_refuses_anything_outside_the_namespace(self) -> None:
        for name in ("main", "claude/keen-franklin-2y3c43", "warehousex/a", "refs/heads/main"):
            self.assertTrue(guard.branch_problems(name), name)

    def test_refuses_unsafe_names(self) -> None:
        for name in ("warehouse/", "warehouse/../main", "warehouse/a..b", "warehouse/.hidden",
                     "warehouse/a b", "warehouse/a;rm", "warehouse/a.lock", "warehouse/a.", "warehouse//a"):
            self.assertTrue(guard.branch_problems(name), name)


class GlobMatching(unittest.TestCase):
    def test_github_semantics(self) -> None:
        cases = [
            ("main", "main", True), ("main", BRANCH, False),
            ("*", "warehouse/a", False), ("*", "feature", True),
            ("**", "warehouse/a/b", True),
            ("warehouse/*", "warehouse/a", True), ("warehouse/*", "warehouse/a/b", False),
            ("warehouse/**", "warehouse/a/b", True),
            ("release-v?", "release-v1", True), ("release-v?", "release-v10", False),
            ("v[12]", "v1", True), ("v[12]", "v3", False),
            ("ma+in", "maaain", True),
        ]
        for pattern, name, expected in cases:
            self.assertEqual(guard.github_glob_matches(pattern, name), expected, (pattern, name))

    def test_an_unparseable_pattern_counts_as_a_match(self) -> None:
        # Fail closed: a pattern the guard cannot reason about must refuse.
        self.assertTrue(guard.github_glob_matches("v[z-a]", "anything"))


class WorkflowTriggers(unittest.TestCase):
    def check(self, text: str) -> list[str]:
        return guard.workflow_problems({"w.yml": wf(text)}, BRANCH)

    def test_main_only_and_tag_only_pushes_are_safe(self) -> None:
        self.assertEqual(self.check("on:\n  push:\n    branches: [main]\n  pull_request:\n"), [])
        self.assertEqual(self.check("on:\n  push:\n    tags: ['v*']\n"), [])
        self.assertEqual(self.check("on: [pull_request, workflow_dispatch]\n"), [])
        self.assertEqual(self.check("on:\n  schedule:\n    - cron: '0 0 * * *'\n"), [])
        self.assertEqual(self.check("on:\n  push:\n    branches: ['**', '!warehouse/**']\n"), [])
        self.assertEqual(self.check("on:\n  push:\n    branches-ignore: ['warehouse/**']\n"), [])

    def test_negative_controls_each_trigger_is_refused(self) -> None:
        refused = {
            "every push (string)": "on: push\n",
            "every push (list)": "on: [push, pull_request]\n",
            "every push (empty)": "on:\n  push:\n",
            "a wildcard": "on:\n  push:\n    branches: ['**']\n",
            "the namespace": "on:\n  push:\n    branches: ['warehouse/*']\n",
            "an ignore list that misses it": "on:\n  push:\n    branches-ignore: [main]\n",
            "a paths filter only": "on:\n  push:\n    paths: ['code/**']\n",
            "branch creation": "on:\n  create:\n",
            "branch deletion": "on: [delete]\n",
            "a chained run": "on:\n  workflow_run:\n    workflows: [x]\n",
            "an unreadable push block": "on:\n  push: 3\n",
        }
        for label, text in refused.items():
            self.assertTrue(self.check(text), label)

    def test_an_unreadable_workflow_is_refused(self) -> None:
        self.assertTrue(guard.workflow_problems({"w.yml": None}, BRANCH))
        self.assertTrue(guard.workflow_problems({"w.yml": ["not", "a", "mapping"]}, BRANCH))

    def test_a_workflow_with_no_triggers_is_safe(self) -> None:
        self.assertEqual(guard.workflow_problems({"w.yml": {"jobs": {}}}, BRANCH), [])
        self.assertEqual(guard.workflow_problems({"w.yml": {True: 7}}, BRANCH), [])


class PrivateContent(unittest.TestCase):
    # Built at run time so this file holds no literal credential shapes.
    SAMPLES: typing.ClassVar[dict[str, str]] = {
        "a GitHub token": "ghp_" + "A1b2" * 9,
        "an AWS access key id": "AKIA" + "ABCDEFGHIJKLMNOP",
        "a private key": "-----BEGIN " + "RSA PRIVATE KEY-----",
        "a Slack token": "xoxb-" + "1234567890-abc",
        "an Anthropic or OpenAI key": "sk-" + "ant-" + "x" * 40,
        "a Google API key": "AIza" + "B" * 35,
        "a JSON web token": "eyJ" + "a" * 12 + ".eyJ" + "b" * 12 + "." + "c" * 12,
        "a credential in a URL": "https://user:" + "hunter22" + "@example.com/",
    }

    def test_clean_lines_pass(self) -> None:
        lines = ["## Unreleased", "- uses a token from the environment", "AKIA is how AWS key ids start"]
        self.assertEqual(guard.content_problems(lines, ["someone@example.com"]), [])

    def test_negative_controls_each_secret_shape_is_refused(self) -> None:
        for label, sample in self.SAMPLES.items():
            problems = guard.content_problems([f"value = {sample}"])
            self.assertTrue(any(label in problem for problem in problems), label)
            self.assertNotIn(sample, " ".join(problems), "a report must not repeat the secret")

    def test_private_values_and_container_paths_are_refused(self) -> None:
        self.assertTrue(guard.content_problems(["mail Someone@Example.com"], ["someone@example.com"]))
        self.assertEqual(guard.content_problems(["no address"], [""]), [])
        for path in guard.CONTAINER_PATHS:
            self.assertTrue(guard.content_problems([f"see {path}/x"]), path)


class TheScript(unittest.TestCase):
    def test_usage_error(self) -> None:
        self.assertEqual(guard.main([]), 2)

    def test_refuses_a_target_outside_the_namespace(self) -> None:
        self.assertEqual(guard.main(["HEAD", "main"]), 1)

    def test_unknown_commit_is_a_usage_error(self) -> None:
        self.assertEqual(guard.main(["no-such-commit-xyz", BRANCH]), 2)

    def test_this_repository_head_against_its_own_workflows(self) -> None:
        # The repository's own workflow files must keep every backup push free.
        # If this fails, a workflow gained a trigger that a warehouse branch
        # fires: fix the workflow, not this test (CI-S18, "Durability").
        workflows = {
            str(path.relative_to(SCRIPTS.parents[1])): yaml.safe_load(path.read_text(encoding="utf-8"))
            for path in sorted((SCRIPTS.parents[1] / ".github" / "workflows").glob("*.y*ml"))
        }
        self.assertGreater(len(workflows), 0)
        self.assertEqual(guard.workflow_problems(workflows, BRANCH), [])

    def test_a_root_commit_is_scanned_whole(self) -> None:
        # The ledger backup shares no history with main. Every line it holds
        # must be scanned, including one carrying a private value.
        with tempfile.TemporaryDirectory() as directory:
            def git(*args: str) -> str:
                return subprocess.run(["git", "-C", directory, *args], capture_output=True, text=True, check=True).stdout

            git("init", "-q")
            git("config", "user.email", "nobody@example.invalid")
            git("config", "user.name", "test")
            Path(directory, "a.md").write_text(f"clean line\nsee {LEAK}\n", encoding="utf-8")
            git("add", "a.md")
            git("commit", "-qm", "root")
            git("checkout", "-q", "--orphan", "other")
            git("rm", "-qrf", ".")
            Path(directory, "b.md").write_text("other\n", encoding="utf-8")
            git("add", "b.md")
            git("commit", "-qm", "unrelated")
            first = "master" if git("branch", "--list", "master") else "main"
            lines = guard._added_lines(first, "other", cwd=directory)
        self.assertEqual(lines, ["clean line", f"see {LEAK}"])

    def test_a_diff_with_bytes_that_are_not_utf8_is_still_scanned(self) -> None:
        # Repairing a Windows-1252 byte is itself a diff line holding that
        # byte. The scan must read past it, not crash.
        with tempfile.TemporaryDirectory() as directory:
            def git(*args: str) -> None:
                subprocess.run(["git", "-C", directory, *args], capture_output=True, check=True)

            git("init", "-q")
            git("config", "user.email", "nobody@example.invalid")
            git("config", "user.name", "test")
            Path(directory, "a.md").write_bytes(b"Added \x97 rows\n")
            git("add", "a.md")
            git("commit", "-qm", "base")
            git("branch", "base")
            Path(directory, "a.md").write_bytes(f"Added \u2014 rows\nsee {LEAK}\n".encode())
            git("commit", "-qam", "fix")
            lines = guard._added_lines("HEAD", "base", cwd=directory)
        self.assertEqual(lines, ["Added \u2014 rows", f"see {LEAK}"])
        self.assertTrue(guard.content_problems(lines))

    def test_runs_as_a_program(self) -> None:
        result = subprocess.run(
            [sys.executable, str(SCRIPTS / "warehouse_guard.py"), "HEAD", "main"],
            capture_output=True, text=True, cwd=SCRIPTS.parents[1], check=False,
        )
        self.assertEqual(result.returncode, 1)
        self.assertIn("is not under warehouse/", result.stderr)


if __name__ == "__main__":
    unittest.main()
