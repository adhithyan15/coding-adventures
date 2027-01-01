"""Exercise the document guard with real, isolated Git commit trees."""

from __future__ import annotations

import importlib
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.append(str(SCRIPTS))

guard = importlib.import_module("doc_shard_guard")


def policy(*entries: tuple[str, bool]) -> bytes:
    return json.dumps(
        {
            "version": 1,
            "documents": [
                {"path": path, "appendOnly": strict} for path, strict in entries
            ],
        }
    ).encode()


class GitGuardTests(unittest.TestCase):
    def setUp(self) -> None:
        fixture = tempfile.TemporaryDirectory()
        self.addCleanup(fixture.cleanup)
        self.repo = Path(fixture.name)
        self.git_env = {
            key: value
            for key, value in os.environ.items()
            if not key.startswith("GIT_")
        }
        self.git_env.update(
            GIT_AUTHOR_NAME="Validation",
            GIT_AUTHOR_EMAIL="validation@example.invalid",
            GIT_COMMITTER_NAME="Validation",
            GIT_COMMITTER_EMAIL="validation@example.invalid",
        )
        self.git("init", "-q")
        self.history = "backend/CHANGELOG.d/00010-example.md"
        self.mutable = "corpus/roadmap.d/00010-example.md"
        self.base = self.snapshot(
            {
                guard.POLICY_PATH: policy(
                    ("backend/CHANGELOG.md", True), ("corpus/roadmap.md", False)
                ),
                self.history: b"history\n",
                self.mutable: b"draft\n",
            }
        )

    def git(self, *args: str, data: bytes | None = None) -> str:
        return (
            subprocess.run(
                ["git", *args],
                input=data,
                cwd=self.repo,
                env=self.git_env,
                capture_output=True,
                check=True,
            )
            .stdout.strip()
            .decode()
        )

    def snapshot(self, files=None, *, remove=(), mode="100644") -> str:
        parent = getattr(self, "base", None)
        if parent:
            self.git("read-tree", parent)
        for path in remove:
            self.git("update-index", "--force-remove", "--", path)
        for path, body in (files or {}).items():
            obj = self.git("hash-object", "-w", "--stdin", data=body)
            self.git("update-index", "--add", "--cacheinfo", f"{mode},{obj},{path}")
        parent_args = ["-p", parent] if parent else []
        return self.git(
            "commit-tree", self.git("write-tree"), *parent_args, "-m", "fixture"
        )

    def result(self, candidate: str, base: str | None = None, **git_overrides: str):
        args = ["--base", base] if base is not None else []
        result = subprocess.run(
            [
                sys.executable,
                "-I",
                str(SCRIPTS / "doc_shard_guard.py"),
                "--repo",
                str(self.repo),
                "--candidate",
                candidate,
                *args,
            ],
            env={**self.git_env, **git_overrides},
            capture_output=True,
            text=True,
        )
        return result.returncode, json.loads(result.stdout)

    def test_accepts_history_addition_and_mutable_owner_removal(self):
        candidate = self.snapshot(
            {"backend/CHANGELOG.d/00020-addition.md": b"addition\n"},
            remove=(self.mutable,),
        )
        self.assertEqual(
            self.result(candidate, self.base),
            (0, {"lostShards": [], "trackedAggregates": []}),
        )

    def test_rejects_deleted_and_renamed_non_curriculum_history(self):
        for files in ({}, {"backend/CHANGELOG.d/00010-renamed.md": b"history\n"}):
            with self.subTest(files=files):
                candidate = self.snapshot(files, remove=(self.history,))
                self.assertEqual(
                    self.result(candidate, self.base),
                    (
                        1,
                        {"lostShards": [self.history], "trackedAggregates": []},
                    ),
                )

    def test_rejects_replacing_an_existing_regular_history_shard(self):
        candidate = self.snapshot({self.history: b"fixture"}, mode="120000")
        self.assertEqual(
            self.result(candidate, self.base),
            (1, {"lostShards": [self.history], "trackedAggregates": []}),
        )
        ordinary = self.snapshot({self.history: b"ordinary edit\n"})
        self.assertEqual(
            self.result(ordinary, self.base),
            (0, {"lostShards": [], "trackedAggregates": []}),
        )

    def test_verifier_controls_git_environment(self):
        candidate = self.snapshot(remove=(self.history,))
        self.assertEqual(
            self.result(
                candidate,
                self.base,
                GIT_LITERAL_PATHSPECS="1",
                GIT_INDEX_FILE="ignored",
            ),
            (1, {"lostShards": [self.history], "trackedAggregates": []}),
        )

    def test_rejects_existing_and_new_render_targets_with_any_policy(self):
        candidate = self.snapshot(
            {
                guard.POLICY_PATH: policy(
                    ("backend/CHANGELOG.md", True),
                    ("corpus/roadmap.md", False),
                    ("new/CHANGELOG.md", True),
                ),
                "corpus/roadmap.md": b"retracked\n",
                "new/CHANGELOG.md": b"rendered\n",
            }
        )
        expected = (
            1,
            {
                "lostShards": [],
                "trackedAggregates": ["corpus/roadmap.md", "new/CHANGELOG.md"],
            },
        )
        self.assertEqual(self.result(candidate), expected)
        self.assertEqual(self.result(candidate, self.base), expected)

    def test_protects_existing_paths_across_later_pull_requests(self):
        entries = [
            (
                policy(("corpus/roadmap.md", False)),
                "existing document policy is missing",
            ),
            (
                policy(("backend/CHANGELOG.md", False), ("corpus/roadmap.md", False)),
                "existing append-only policy must be retained",
            ),
        ]
        for payload, message in entries:
            with self.subTest(message=message):
                code, report = self.result(
                    self.snapshot({guard.POLICY_PATH: payload}), self.base
                )
                self.assertEqual(code, 2)
                self.assertIn(message, report["policyError"])

    def test_uses_the_supplied_revisions_instead_of_candidate_files(self):
        candidate = self.snapshot(
            {
                ".github/workflows/ci.yml": b"name: Candidate workflow fixture\n",
                "code/scripts/doc_shard_guard.py": b"# Candidate verifier fixture\n",
            },
            remove=(self.history,),
        )
        inventory = self.repo / guard.POLICY_PATH
        inventory.parent.mkdir(parents=True)
        inventory.write_bytes(b"uncommitted fixture\n")
        self.assertEqual(
            self.result(candidate, self.base),
            (
                1,
                {"lostShards": [self.history], "trackedAggregates": []},
            ),
        )

    def test_rejects_non_commit_or_unrelated_git_inputs(self):
        for invalid in (
            "HEAD",
            "a" * 40,
            self.git("rev-parse", f"{self.base}^{{tree}}"),
        ):
            with self.subTest(invalid=invalid):
                code, report = self.result(invalid, self.base)
                self.assertEqual(code, 2)
                self.assertIn("policyError", report)
        detached = self.git(
            "commit-tree",
            self.git("rev-parse", f"{self.base}^{{tree}}"),
            "-m",
            "unrelated",
        )
        with self.assertRaises(subprocess.CalledProcessError):
            guard.verify(self.repo, detached, self.base)

    def test_rejects_missing_nonregular_or_malformed_inventory(self):
        malformed = [
            b"",
            b"\xff",
            b'{"version":1,"version":1,"documents":[]}',
            b'{"version":true,"documents":[]}',
            policy(),
            policy(("../CHANGELOG.md", True)),
            policy(("text/a*.md", True)),
            policy(("text/./CHANGELOG.md", True)),
            policy(("CHANGELOG.md", True), ("CHANGELOG.md", False)),
        ]
        for value in malformed:
            with self.subTest(value=value), self.assertRaises(ValueError):
                guard.read_inventory(
                    self.repo, self.snapshot({guard.POLICY_PATH: value})
                )
        with self.assertRaisesRegex(ValueError, "committed regular file"):
            guard.read_inventory(
                self.repo,
                self.snapshot({guard.POLICY_PATH: b"elsewhere"}, mode="120000"),
            )
        with self.assertRaisesRegex(ValueError, "committed regular file"):
            guard.read_inventory(self.repo, self.snapshot(remove=(guard.POLICY_PATH,)))


if __name__ == "__main__":
    unittest.main()
