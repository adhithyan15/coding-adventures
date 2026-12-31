"""Exercise protected issuer identity checks without a registry or compiler."""
from __future__ import annotations

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

sys.path.append(str(Path(__file__).resolve().parents[1]))

import mosaic_protected_extern_issuer as issuer


class ExactSubjectTests(unittest.TestCase):
    def setUp(self) -> None:
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name).resolve()
        self.run_git("init", "-q")
        self.run_git("commit", "--allow-empty", "-qm", "inert base")
        self.base = self.run_git("rev-parse", "HEAD")
        self.run_git("commit", "--allow-empty", "-qm", "inert head")
        self.head = self.run_git("rev-parse", "HEAD")
        self.tree = self.run_git("rev-parse", "HEAD^{tree}")
        self.merge = self.run_git("commit-tree", self.tree, "-p", self.base, "-p", self.head, "-m", "inert projection")
        self.run_git("checkout", "--detach", "-q", self.merge)

    def run_git(self, *args: str) -> str:
        return subprocess.run(
            ["git", "-C", str(self.root), "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
             "-c", "commit.gpgsign=false", *args], check=True, capture_output=True, text=True,
        ).stdout.strip()

    def test_exact_ordered_parents_and_tree(self) -> None:
        issuer.verify_subject(self.root, issuer.Subject(self.base, self.head, self.merge, self.tree))
        for invalid in (
            issuer.Subject(self.head, self.base, self.merge, self.tree),
            issuer.Subject(self.base, self.head, self.merge, self.base),
            issuer.Subject(self.base, self.head, self.head, self.tree),
            issuer.Subject(self.base, self.head, self.merge[:8], self.tree),
        ):
            with self.subTest(invalid=invalid), self.assertRaises(issuer.IssuerError):
                issuer.verify_subject(self.root, invalid)

    def test_requires_repository_root(self) -> None:
        child = self.root / "not-the-root"
        child.mkdir()
        with self.assertRaisesRegex(issuer.IssuerError, "root or commit differs"):
            issuer.verify_subject(child, issuer.Subject(self.base, self.head, self.merge, self.tree))


class ProtectedEnvironmentTests(unittest.TestCase):
    def test_requires_isolated_system_git_environment(self) -> None:
        clean = {"PATH": os.defpath, **issuer.GIT_ENV}
        with patch.object(sys, "flags", SimpleNamespace(isolated=1)), patch.dict(os.environ, clean, clear=True):
            issuer.check_environment()
            with patch.dict(os.environ, {"GIT_DIR": "/elsewhere"}):
                with self.assertRaisesRegex(issuer.IssuerError, "unexpected protected Git environment"):
                    issuer.check_environment()
            with patch.dict(os.environ, {"PATH": "/subject/bin"}):
                with self.assertRaisesRegex(issuer.IssuerError, "system-only PATH"):
                    issuer.check_environment()
        with patch.object(sys, "flags", SimpleNamespace(isolated=0)):
            with self.assertRaisesRegex(issuer.IssuerError, "python3 -I"):
                issuer.check_environment()


if __name__ == "__main__":
    unittest.main()
