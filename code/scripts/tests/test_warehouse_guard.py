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
    def test_exact_for_literals_and_stars(self) -> None:
        cases = [
            ("main", "main", True), ("main", BRANCH, False),
            ("*", "warehouse/a", False), ("*", "feature", True),
            ("**", "warehouse/a/b", True),
            ("warehouse/*", "warehouse/a", True), ("warehouse/*", "warehouse/a/b", False),
            ("warehouse/**", "warehouse/a/b", True),
        ]
        for pattern, name, expected in cases:
            self.assertEqual(guard.github_glob_matches(pattern, name), expected, (pattern, name))

    def test_unmodelled_syntax_fails_closed(self) -> None:
        # GitHub's `?` is "zero or one of the preceding character", so
        # `w?arehouse/**` matches warehouse/... on GitHub; `\\` escapes. The
        # guard must never say "no match" when GitHub may say yes.
        for pattern in ("w?arehouse/**", "warehousex?/**", "warehouse\\/**", "[w]arehouse/**", "w+arehouse/**"):
            self.assertTrue(guard.github_glob_matches(pattern, BRANCH), pattern)

    def test_unmodelled_syntax_still_rules_out_by_literal_start(self) -> None:
        for pattern in ("main?", "release-v[12]", "x+/**"):
            self.assertFalse(guard.github_glob_matches(pattern, BRANCH), pattern)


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

    def test_unmodelled_syntax_cannot_clear_a_match_or_ignore_a_branch(self) -> None:
        # Round 3: "unknown counts as a match" is only safe where a match
        # refuses. In a negation or an ignore list it would let a push through.
        negated = wf("on:\n  push:\n    branches: ['**', '!warehouse/v?/**']\n")
        ignored = wf("on:\n  push:\n    branches-ignore: ['warehouse/[0-9]*']\n")
        for document in (negated, ignored):
            self.assertTrue(guard.workflow_problems({"w.yml": document}, BRANCH))
        # A literal ignore pattern that certainly matches still excludes.
        self.assertEqual(guard.workflow_problems({"w.yml": wf("on:\n  push:\n    branches-ignore: ['warehouse/**']\n")}, BRANCH), [])

    def test_default_branch_lifecycle_events_are_refused(self) -> None:
        for event in ("create", "delete", "workflow_run", "check_suite", "check_run", "status"):
            self.assertTrue(guard.lifecycle_problems({"w.yml": wf(f"on: [{event}]\n")}), event)
        self.assertEqual(guard.lifecycle_problems({"w.yml": wf("on:\n  push:\n    branches: [main]\n")}), [])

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
        "a credential in a URL": "postgres://user:" + "hunter22" + "@db.example/",
        "an npm token": "npm_" + "a1B2" * 9,
        "a PyPI token": "pypi-" + "AgE" + "Ic" * 30,
        "a RubyGems key": "rubygems_" + "0a" * 24,
        "a crates.io token": "cio" + "Ab3" * 10 + "Xy",
        "a Stripe live key": "sk_" + "live_" + "a" * 24,
        "a Hugging Face token": "hf_" + "Ab" * 17,
    }

    def test_a_token_glued_to_a_word_and_a_pgp_key_are_refused(self) -> None:
        self.assertTrue(guard.content_problems(["x" + "ghp_" + "A1b2" * 9]))
        self.assertTrue(guard.content_problems(["-----BEGIN PGP " + "PRIVATE KEY BLOCK-----"]))

    def test_key_store_file_names_are_refused(self) -> None:
        for path in ("a/b/release.p12", "id_ed25519", "deploy/.npmrc", ".env.local", "vault.kdbx"):
            self.assertTrue(guard.path_problems([path]), path)
        self.assertEqual(guard.path_problems(["code/fixtures/fonts/Inter-Regular.ttf", "README.md"]), [])

    def test_added_lines_are_parsed_by_hunk_not_by_prefix(self) -> None:
        patch = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -0,0 +1,2 @@\n+++hidden\n+plain\n-gone\n context"
        self.assertEqual(guard.added_lines_from_patch(patch), ["++hidden", "plain"])

    def test_clean_lines_pass(self) -> None:
        lines = ["## Unreleased", "- uses a token from the environment", "AKIA is how AWS key ids start"]
        self.assertEqual(guard.content_problems(lines, ["someone@example.com"]), [])

    def test_negative_controls_each_secret_shape_is_refused(self) -> None:
        for label, sample in self.SAMPLES.items():
            problems = guard.content_problems([f"value = {sample}"])
            self.assertTrue(any(label in problem for problem in problems), label)
            self.assertNotIn(sample, " ".join(problems), "a report must not repeat the secret")

    def test_only_a_real_address_is_private(self) -> None:
        self.assertTrue(guard.is_private_address("someone@example.com"))
        for public in ("noreply@anthropic.com", "123+me@users.noreply.github.com", "bot-noreply@x.org", "", "no-at-sign"):
            self.assertFalse(guard.is_private_address(public), public)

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

    def test_runs_as_a_program(self) -> None:
        result = subprocess.run(
            [sys.executable, str(SCRIPTS / "warehouse_guard.py"), "HEAD", "main"],
            capture_output=True, text=True, cwd=SCRIPTS.parents[1], check=False,
        )
        self.assertEqual(result.returncode, 1)
        self.assertIn("is not under warehouse/", result.stderr)


class Repository:
    """A throwaway repository with its own bare ``origin`` holding ``main``."""

    def __init__(self, directory: str) -> None:
        self.path = str(Path(directory, "work"))
        origin = str(Path(directory, "origin.git"))
        subprocess.run(["git", "init", "-q", "--bare", origin], check=True)
        subprocess.run(["git", "init", "-q", "-b", "main", self.path], check=True)
        self.git("config", "user.email", "nobody@example.invalid")
        self.git("config", "user.name", "test")
        self.git("config", "core.quotePath", "true")
        self.git("remote", "add", "origin", origin)
        self.write(".github/workflows/ci.yml", "on:\n  push:\n    branches: [main]\n")
        self.commit("base")
        self.git("push", "-q", "origin", "main")
        self.git("checkout", "-q", "-b", "shelf")

    def git(self, *args: str) -> str:
        return subprocess.run(["git", "-C", self.path, *args], capture_output=True, text=True, check=True).stdout

    def write(self, name: str, content: str | bytes) -> None:
        target = Path(self.path, name)
        target.parent.mkdir(parents=True, exist_ok=True)
        if isinstance(content, bytes):
            target.write_bytes(content)
        else:
            target.write_text(content, encoding="utf-8")

    def commit(self, message: str) -> str:
        self.git("add", "-A")
        self.git("commit", "-qm", message)
        return self.git("rev-parse", "HEAD").strip()

    def check(self, commit: str = "HEAD") -> list[str]:
        return guard.check(self.git("rev-parse", commit).strip(), BRANCH, [], cwd=self.path)


TOKEN = "ghp_" + "A1b2" * 9


class WhatAPushPublishes(unittest.TestCase):
    def setUp(self) -> None:
        self.directory = tempfile.TemporaryDirectory()
        self.repo = Repository(self.directory.name)

    def tearDown(self) -> None:
        self.directory.cleanup()

    def test_a_clean_commit_passes(self) -> None:
        self.repo.write("notes.md", "plain text\n")
        self.repo.commit("notes")
        self.assertEqual(self.repo.check(), [])

    def test_a_workflow_with_a_non_ascii_name_is_read(self) -> None:
        self.repo.write(".github/workflows/\u00fc.yml", "on: push\n")
        self.repo.write('.github/workflows/a"b.yml', "on: push\n")
        self.repo.commit("sneaky workflows")
        problems = " ".join(self.repo.check())
        self.assertIn("\u00fc.yml", problems)
        self.assertIn('a"b.yml', problems)

    def test_a_workflow_that_is_a_link_is_refused(self) -> None:
        Path(self.repo.path, ".github/workflows/link.yml").symlink_to("ci.yml")
        self.repo.commit("link")
        self.assertTrue(any("not a regular file" in problem for problem in self.repo.check()))

    def test_a_secret_added_then_removed_is_still_published_and_refused(self) -> None:
        self.repo.write("a.md", f"{TOKEN}\n")
        self.repo.commit("add")
        self.repo.write("a.md", "gone\n")
        self.repo.commit("remove")
        self.assertTrue(any("GitHub token" in problem for problem in self.repo.check()))

    def test_binary_and_minus_diff_files_are_scanned(self) -> None:
        self.repo.write("blob.bin", b"\x00\x01" + TOKEN.encode() + b"\n")
        self.repo.commit("binary")
        self.assertTrue(any("GitHub token" in problem for problem in self.repo.check()))

    def test_gitattributes_cannot_hide_a_file(self) -> None:
        self.repo.write(".gitattributes", "* -diff\n")
        self.repo.write("hidden.md", f"{TOKEN}\n")
        self.repo.commit("hide")
        self.assertTrue(any("GitHub token" in problem for problem in self.repo.check()))

    def test_a_commit_message_is_scanned(self) -> None:
        self.repo.write("a.md", "x\n")
        self.repo.commit(f"oops {TOKEN}")
        self.assertTrue(any("its header or message" in problem for problem in self.repo.check()))

    def _main_gains(self, name: str, content: str) -> None:
        """Commit ``content`` on main and publish it, then return to the shelf."""
        self.repo.git("checkout", "-q", "main")
        self.repo.write(name, content)
        self.repo.commit("main moves on")
        self.repo.git("push", "-q", "origin", "main")
        self.repo.git("checkout", "-q", "shelf")

    def test_merging_main_does_not_republish_what_main_already_published(self) -> None:
        self.repo.write("mine.md", "my work\n")
        self.repo.commit("work")
        self._main_gains("fixture.rs", f"const FAKE: &str = \"{TOKEN}\";\n")
        self.repo.git("merge", "-q", "--no-edit", "origin/main")
        self.assertEqual(self.repo.check(), [])
        # Either parent order: the same tree with main as the first parent.
        self.repo.git("checkout", "-q", "-b", "other", "origin/main")
        self.repo.git("merge", "-q", "--no-edit", "shelf")
        self.assertEqual(self.repo.check(), [])

    def test_a_secret_added_by_a_merge_resolution_is_refused(self) -> None:
        self.repo.write("a.md", "mine\n")
        self.repo.commit("work")
        self._main_gains("a.md", "theirs\n")
        subprocess.run(["git", "-C", self.repo.path, "merge", "-q", "origin/main"], capture_output=True, check=False)
        self.repo.write("a.md", f"resolved {TOKEN}\n")
        self.repo.commit("resolve")
        self.assertTrue(any("GitHub token" in problem for problem in self.repo.check()))

    def test_a_secret_on_an_unpublished_second_parent_is_refused(self) -> None:
        self.repo.git("checkout", "-q", "-b", "side", "main")
        self.repo.write("side.md", f"{TOKEN}\n")
        self.repo.commit("side")
        self.repo.git("checkout", "-q", "shelf")
        self.repo.write("mine.md", "my work\n")
        self.repo.commit("work")
        self.repo.git("merge", "-q", "--no-edit", "side")
        self.assertTrue(any("GitHub token" in problem for problem in self.repo.check()))

    def test_a_file_name_is_scanned_like_content(self) -> None:
        self.repo.write(f"notes-{TOKEN}.md", "plain\n")
        self.repo.commit("a named file")
        self.assertTrue(any("a file name" in problem and "GitHub token" in problem for problem in self.repo.check()))

    def test_a_linked_workflows_directory_is_refused(self) -> None:
        self.repo.git("rm", "-q", "-r", ".github")
        self.repo.write("ci/ci.yml", "on: push\n")
        Path(self.repo.path, ".github").mkdir()
        Path(self.repo.path, ".github/workflows").symlink_to("../ci")
        self.repo.commit("linked workflows")
        self.assertTrue(any("'.github/workflows' is not a directory" in problem for problem in self.repo.check()))

    def test_a_grafts_file_is_refused(self) -> None:
        self.repo.write("a.md", "x\n")
        self.repo.commit("work")
        Path(self.repo.path, ".git", "info").mkdir(parents=True, exist_ok=True)
        Path(self.repo.path, ".git", "info", "grafts").write_text("", encoding="utf-8")
        self.assertTrue(any("grafted history" in problem for problem in self.repo.check()))

    def test_user_diff_configuration_cannot_blank_the_scan(self) -> None:
        # Forced colour puts escape codes before every patch line, and
        # diff.relative hides changes outside the current directory. Both
        # silently emptied the scan when the guard used porcelain `git diff`.
        self.repo.git("config", "color.ui", "always")
        self.repo.git("config", "color.diff", "always")
        self.repo.git("config", "diff.relative", "true")
        self.repo.write("top.txt", f"{TOKEN}\n")
        self.repo.write("keys.p12", "x\n")
        self.repo.write("sub/plain.md", "x\n")
        self.repo.commit("secrets at the top")
        found = " ".join(guard.check(self.repo.git("rev-parse", "HEAD").strip(), BRANCH, [], cwd=str(Path(self.repo.path, "sub"))))
        self.assertIn("GitHub token", found)
        self.assertIn("keys.p12", found)

    def test_a_secret_named_file_added_by_a_merge_is_refused(self) -> None:
        self.repo.write("mine.md", "my work\n")
        self.repo.commit("work")
        self._main_gains("theirs.md", "x\n")
        self.repo.git("merge", "-q", "--no-commit", "origin/main")
        self.repo.write("keys.p12", "x\n")
        self.repo.commit("merge with a key store")
        self.assertTrue(any("keys.p12" in problem for problem in self.repo.check()))

    def test_a_key_store_file_is_refused(self) -> None:
        self.repo.write("deploy/signing.p12", b"\x30\x82\x01")
        self.repo.commit("keystore")
        self.assertTrue(any("signing.p12" in problem for problem in self.repo.check()))

    def test_bytes_that_are_not_utf8_are_read_past(self) -> None:
        self.repo.write("a.md", b"Added \x97 rows\n")
        self.repo.commit("cp1252")
        self.repo.write("a.md", f"Added \u2014 rows\nsee {LEAK}\n")
        self.repo.commit("fix")
        self.assertTrue(any("container-only path" in problem for problem in self.repo.check()))

    def test_a_root_commit_is_scanned_whole(self) -> None:
        # The ledger backup shares no history with main.
        self.repo.git("checkout", "-q", "--orphan", "ledger")
        self.repo.git("rm", "-qrf", ".")
        self.repo.write("ledger.jsonl", f"{TOKEN}\n")
        self.repo.commit("ledger")
        self.assertTrue(any("GitHub token" in problem for problem in self.repo.check()))

    def test_commits_already_on_origin_are_not_rescanned(self) -> None:
        # Only what the push would newly publish is in scope; main's own
        # history is already public.
        self.repo.write("a.md", "x\n")
        self.repo.commit("one")
        self.assertEqual(len(guard._commits_to_publish("HEAD", cwd=self.repo.path)), 1)

    def test_running_from_a_subdirectory_still_reads_the_workflows(self) -> None:
        self.repo.write(".github/workflows/w.yml", "on: push\n")
        self.repo.write("sub/dir/keep.md", "x\n")
        self.repo.commit("workflow")
        sha = self.repo.git("rev-parse", "HEAD").strip()
        problems = guard.check(sha, BRANCH, [], cwd=str(Path(self.repo.path, "sub", "dir")))
        self.assertTrue(any("runs on every push" in problem for problem in problems))

    def test_a_replace_ref_cannot_hide_what_the_push_sends(self) -> None:
        self.repo.write("a.md", f"{TOKEN}\n")
        bad = self.repo.commit("secret")
        self.repo.git("checkout", "-q", "main")
        self.repo.write("b.md", "clean\n")
        clean = self.repo.commit("clean")
        self.repo.git("replace", bad, clean)
        self.assertTrue(any("GitHub token" in problem for problem in self.repo.check(bad)))

    def test_a_token_in_the_author_name_is_refused(self) -> None:
        self.repo.write("a.md", "x\n")
        self.repo.git("add", "-A")
        self.repo.git("-c", f"user.name={TOKEN}", "commit", "-qm", "clean message")
        self.assertTrue(any("its header or message" in problem for problem in self.repo.check()))

    def test_a_missing_origin_main_is_refused(self) -> None:
        self.repo.git("update-ref", "-d", "refs/remotes/origin/main")
        self.assertTrue(any("origin/main is not available" in problem for problem in self.repo.check()))

    def test_a_default_branch_lifecycle_workflow_is_refused(self) -> None:
        self.repo.git("checkout", "-q", "main")
        self.repo.write(".github/workflows/on-delete.yml", "on: [delete]\n")
        self.repo.commit("lifecycle on main")
        self.repo.git("push", "-q", "origin", "main")
        self.repo.git("checkout", "-q", "shelf")
        self.assertTrue(any("(default branch)" in problem for problem in self.repo.check()))


if __name__ == "__main__":
    unittest.main()
