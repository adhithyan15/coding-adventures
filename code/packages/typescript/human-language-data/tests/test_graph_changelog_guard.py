"""Replay the Books graph aggregate guard against real Git indexes on Linux.

Run: python3 code/packages/typescript/human-language-data/tests/test_graph_changelog_guard.py -q

The extracted Bash is the existing workflow step, not a second implementation
of its decision. A temporary repository supplies the three migration states.
"""

from __future__ import annotations

import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[5]
WORKFLOW = ROOT / ".github/workflows/human-languages-books.yml"
LANGUAGES = ("csharp", "ruby", "kotlin", "c", "dart", "ocaml", "elixir")


def guard_script() -> str:
    source = WORKFLOW.read_text(encoding="utf-8")
    start = source.index("          graph_pending_monoliths=(")
    end = source.index("          tracked_book_roots=", start)
    return "set -euo pipefail\ntracked_doc_monoliths=\n" + textwrap.dedent(source[start:end])


def run_case(paths: tuple[str, ...], *, broken_git: bool = False) -> subprocess.CompletedProcess[str]:
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        subprocess.run(["git", "init", "-q", str(root)], check=True)
        for relative in paths:
            target = root / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text("fixture\n", encoding="utf-8")
            subprocess.run(["git", "add", "--", relative], cwd=root, check=True)
        prefix = "git() { return 128; }\n" if broken_git else ""
        return subprocess.run(
            ["bash", "-c", "set -euo pipefail\n" + prefix + guard_script()],
            cwd=root,
            capture_output=True,
            text=True,
            check=False,
        )


def graph_paths(language: str) -> tuple[str, str]:
    root = f"code/packages/{language}/graph"
    return f"{root}/CHANGELOG.md", f"{root}/CHANGELOG.d/_meta.md"


class GraphChangelogGuardTests(unittest.TestCase):
    def test_still_monolithic_passes_for_each_graph(self) -> None:
        for language in LANGUAGES:
            with self.subTest(language=language):
                monolith, _meta = graph_paths(language)
                result = run_case((monolith,))
                self.assertEqual(result.returncode, 0, result.stderr + result.stdout)

    def test_converted_graph_passes_for_each_graph(self) -> None:
        for language in LANGUAGES:
            with self.subTest(language=language):
                _monolith, meta = graph_paths(language)
                result = run_case((meta,))
                self.assertEqual(result.returncode, 0, result.stderr + result.stdout)

    def test_reintroduced_aggregate_fails_for_each_graph(self) -> None:
        for language in LANGUAGES:
            with self.subTest(language=language):
                monolith, meta = graph_paths(language)
                result = run_case((monolith, meta))
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(monolith, result.stdout)
                self.assertIn("Generated Markdown aggregates must remain untracked", result.stdout)

    def test_other_graph_metadata_does_not_activate_a_monolith(self) -> None:
        for monolith_language in LANGUAGES:
            for metadata_language in LANGUAGES:
                if monolith_language == metadata_language:
                    continue
                with self.subTest(monolith=monolith_language, metadata=metadata_language):
                    monolith, _ = graph_paths(monolith_language)
                    _, meta = graph_paths(metadata_language)
                    result = run_case((monolith, meta))
                    self.assertEqual(result.returncode, 0, result.stderr + result.stdout)

    def test_git_error_fails_closed(self) -> None:
        result = run_case((), broken_git=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Could not check graph shard metadata", result.stdout)


if __name__ == "__main__":
    unittest.main()
