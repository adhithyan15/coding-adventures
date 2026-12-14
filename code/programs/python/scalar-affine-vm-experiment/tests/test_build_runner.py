"""BUILD front-door contract for the local source-test controller."""

import hashlib
import io
import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from run_tests import main, resolve_source_revision

APP_ROOT = Path(__file__).resolve().parents[1]


class BuildRunnerTests(unittest.TestCase):
    @property
    def repo_root(self) -> Path:
        return APP_ROOT.parents[3]

    def test_both_platform_fronts_use_the_revision_initializing_runner(self) -> None:
        for name in ("BUILD", "BUILD_windows"):
            with self.subTest(front=name):
                content = (APP_ROOT / name).read_text(encoding="utf-8").replace("\\", "/")
                self.assertIn(
                    "tests/run_tests.py",
                    content,
                    f"{name} must initialize the exact local source revision before discovery",
                )

    def test_runner_reads_actual_head_without_a_caller_label(self) -> None:
        expected = subprocess.run(
            ["git", "-C", str(self.repo_root), "rev-parse", "--verify", "HEAD^{commit}"],
            check=True,
            capture_output=True,
            text=True,
            timeout=5,
        ).stdout.strip()
        self.assertEqual(resolve_source_revision(self.repo_root, {}), expected)

    def test_runner_rejects_a_stale_caller_label(self) -> None:
        with self.assertRaisesRegex(RuntimeError, "does not match Git HEAD"):
            resolve_source_revision(self.repo_root, {"NN59_LOCAL_SOURCE_REVISION": "0" * 40})

    def test_runner_accepts_matching_caller_label(self) -> None:
        revision = resolve_source_revision(self.repo_root, {})
        self.assertEqual(
            resolve_source_revision(self.repo_root, {"NN59_LOCAL_SOURCE_REVISION": revision}),
            revision,
        )

    def test_runner_rejects_malformed_git_output(self) -> None:
        result = subprocess.CompletedProcess([], 0, stdout="not-a-commit\n", stderr="")
        with patch("run_tests.subprocess.run", return_value=result), self.assertRaisesRegex(
            RuntimeError, "valid lowercase commit ID"
        ):
            resolve_source_revision(self.repo_root, {})

    def test_runner_rejects_missing_git(self) -> None:
        with patch("run_tests.subprocess.run", side_effect=FileNotFoundError), self.assertRaisesRegex(
            RuntimeError, "cannot read exact local source revision"
        ):
            resolve_source_revision(self.repo_root, {})

    def test_git_dir_cannot_redirect_revision_probe_to_another_repository(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            local = root / "local"
            alternate = root / "alternate"
            local.mkdir()
            alternate.mkdir()
            local_revision = self._commit_fixture(local, "local.py", b"local\n")
            alternate_revision = self._commit_fixture(alternate, "alternate.py", b"alternate\n")
            self.assertNotEqual(local_revision, alternate_revision)

            with patch.dict(
                "os.environ",
                {"GIT_DIR": str(alternate / ".git"), "GIT_WORK_TREE": str(alternate)},
            ):
                observed = resolve_source_revision(local, {})
            self.assertEqual(observed, local_revision)

    def test_git_probe_removes_git_environment_names_case_insensitively(self) -> None:
        expected = resolve_source_revision(self.repo_root, {})
        ordinary_environment = {
            key: value for key, value in os.environ.items() if not key.upper().startswith("GIT_")
        }
        real_run = subprocess.run

        def check_child_environment(*args: object, **kwargs: object) -> subprocess.CompletedProcess[str]:
            child_environment = kwargs.get("env")
            self.assertIsInstance(child_environment, dict)
            self.assertFalse(
                any(key.upper().startswith("GIT_") for key in child_environment),
                "the Git probe child environment must not contain Git redirection variables",
            )
            return real_run(*args, **kwargs)

        with patch.dict("os.environ", ordinary_environment, clear=True):
            os.environ["GIT_TRACE"] = "1"
            os.environ["git_trace"] = "1"
            with patch("run_tests.subprocess.run", side_effect=check_child_environment):
                self.assertEqual(resolve_source_revision(self.repo_root, {}), expected)

    def test_dirty_consumed_and_unrelated_files_do_not_masquerade_as_commit_bytes(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)

            def git(*args: str) -> str:
                return subprocess.run(
                    ["git", "-C", str(root), *args],
                    check=True,
                    capture_output=True,
                    text=True,
                    timeout=5,
                ).stdout.strip()

            git("init", "--quiet")
            git("config", "user.name", "NN59 test")
            git("config", "user.email", "nn59@example.invalid")
            consumed = root / "consumed-source.py"
            consumed.write_bytes(b"committed source\n")
            git("add", "consumed-source.py")
            git("commit", "--quiet", "-m", "fixture")
            revision = resolve_source_revision(root, {})

            consumed.write_bytes(b"dirty consumed source\n")
            (root / "unrelated.txt").write_bytes(b"unrelated untracked bytes\n")
            self.assertEqual(resolve_source_revision(root, {}), revision)
            self.assertNotEqual(
                hashlib.sha256(consumed.read_bytes()).hexdigest(),
                hashlib.sha256(git("show", "HEAD:consumed-source.py").encode()).hexdigest(),
            )

    def test_runner_fails_closed_on_zero_discovery(self) -> None:
        empty = unittest.TestSuite()
        error_output = io.StringIO()
        with (
            patch("run_tests.unittest.defaultTestLoader.discover", return_value=empty),
            patch("run_tests.sys.stderr", error_output),
        ):
            self.assertEqual(main(), 2)
        self.assertIn("discovery selected zero tests", error_output.getvalue())

    def _commit_fixture(self, root: Path, filename: str, content: bytes) -> str:
        def git(*args: str) -> str:
            return subprocess.run(
                ["git", "-C", str(root), *args],
                check=True,
                capture_output=True,
                text=True,
                timeout=5,
            ).stdout.strip()

        git("init", "--quiet")
        git("config", "user.name", "NN59 test")
        git("config", "user.email", "nn59@example.invalid")
        (root / filename).write_bytes(content)
        git("add", filename)
        git("commit", "--quiet", "-m", filename)
        return git("rev-parse", "--verify", "HEAD^{commit}")


if __name__ == "__main__":
    unittest.main()
