"""Replay the TypeScript Graph Books index guard on Linux.

Run: python3 code/packages/typescript/human-language-data/tests/test_ts_graph_books_guard.py
The script uses isolated temporary Git indexes and does not alter the checkout.
"""

from __future__ import annotations

import os
from pathlib import Path
import shutil
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[5]
WORKFLOW = ROOT / ".github/workflows/human-languages-books.yml"
MONOLITH = "code/packages/typescript/graph/CHANGELOG.md"
META = "code/packages/typescript/graph/CHANGELOG.d/_meta.md"
OTHER_META = "code/packages/haskell/graph/CHANGELOG.d/_meta.md"


def run(*args: str, env: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        args, cwd=ROOT, env=env, text=True, capture_output=True, check=False
    )


def gate_script() -> str:
    workflow = WORKFLOW.read_text()
    start = workflow.index("ts_graph_meta=code/packages/typescript/graph/CHANGELOG.d/_meta.md")
    end = workflow.index("          tracked_book_roots=$(git ls-files --", start)
    return "set -e\n" + workflow[start:end]


def check_case(name: str, paths: tuple[str, ...], expected: int, fail_git: bool = False) -> None:
    with tempfile.TemporaryDirectory(prefix="ts-graph-books-") as temporary:
        env = os.environ.copy()
        env["GIT_INDEX_FILE"] = str(Path(temporary) / "index")
        empty = run("git", "read-tree", "--empty", env=env)
        assert empty.returncode == 0, empty.stderr
        # The migration removes MONOLITH, so use an unrelated stable blob for
        # index identity; the guard examines paths, never file contents.
        blob = run("git", "rev-parse", "HEAD:.gitignore")
        assert blob.returncode == 0, blob.stderr
        for path in paths:
            add = run(
                "git", "update-index", "--add", "--cacheinfo", "100644", blob.stdout.strip(), path,
                env=env,
            )
            assert add.returncode == 0, add.stderr
        if fail_git:
            git = shutil.which("git")
            assert git is not None
            shim = Path(temporary) / "git"
            shim.write_text(
                "#!/bin/bash\n"
                "if [[ \"$*\" == *--error-unmatch* ]]; then exit 128; fi\n"
                f'exec "{git}" "$@"\n'
            )
            shim.chmod(0o755)
            env["PATH"] = temporary + os.pathsep + env["PATH"]
        result = run("bash", "-c", gate_script(), env=env)
        assert result.returncode == expected, (
            f"{name}: exit {result.returncode}, expected {expected}; "
            f"stdout={result.stdout!r} stderr={result.stderr!r}"
        )


def main() -> None:
    assert "'code/packages/typescript/graph/CHANGELOG.d/*.md'" in WORKFLOW.read_text()
    check_case("current monolith", (MONOLITH,), 0)
    check_case("migrated shards", (META,), 0)
    check_case("aggregate reintroduced", (META, MONOLITH), 1)
    check_case("other graph metadata isolated", (OTHER_META, MONOLITH), 0)
    check_case("Git index error fails closed", (META,), 1, fail_git=True)
    print("TypeScript Graph Books guard: 5/5 index controls passed")


if __name__ == "__main__":
    main()
