"""Initialize the test-only source revision before discovering the suite."""

from __future__ import annotations

import os
import re
import subprocess
import sys
import unittest
from pathlib import Path

APP_ROOT = Path(__file__).resolve().parents[1]
REPO_ROOT = Path(__file__).resolve().parents[5]
REVISION_ENV = "NN59_LOCAL_SOURCE_REVISION"


def resolve_source_revision(repo_root: Path, environment: dict[str, str]) -> str:
    """Read HEAD and reject a caller-supplied revision that does not match it."""
    git_environment = {
        key: value for key, value in os.environ.items() if not key.upper().startswith("GIT_")
    }
    try:
        result = subprocess.run(
            ["git", "-C", str(repo_root), "rev-parse", "--verify", "HEAD^{commit}"],
            env=git_environment,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            check=False,
            text=True,
            timeout=5,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        raise RuntimeError("cannot read exact local source revision from Git") from error
    revision = result.stdout.strip()
    if result.returncode != 0 or re.fullmatch(r"[0-9a-f]{40}", revision) is None:
        raise RuntimeError("Git did not return a valid lowercase commit ID")
    supplied = environment.get(REVISION_ENV)
    if supplied is not None and supplied != revision:
        raise RuntimeError("caller-supplied local source revision does not match Git HEAD")
    return revision


def main() -> int:
    environment = dict(os.environ)
    try:
        environment[REVISION_ENV] = resolve_source_revision(REPO_ROOT, environment)
    except RuntimeError as error:
        print(f"NN59 source test runner: {error}", file=sys.stderr)
        return 2

    # The suite's local controllers read the explicit child-process binding.
    # This runner is the child command itself, so give discovery the same value.
    os.environ[REVISION_ENV] = environment[REVISION_ENV]
    suite = unittest.defaultTestLoader.discover(
        start_dir=str(APP_ROOT / "tests"),
        pattern="test_*.py",
    )
    selected = suite.countTestCases()
    if selected == 0:
        print("NN59 source test runner: discovery selected zero tests", file=sys.stderr)
        return 2
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    raise SystemExit(main())
