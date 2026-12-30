"""Guard: every reader of the human-languages corpus is covered by the gate.

CI checks the repository out WITHOUT ``code/learning/human-languages`` (about 740
MB in 313,000 files, 60% of the repository) except where a job needs it. The
build job restores it only when the ``human-language-corpus`` gate in
``code/specs/data/ci-gates.json`` fires, which happens when one of the gate's
``packages`` is part of the build. It deliberately has no path glob for the corpus.

That only works while the gate's package list is complete. If a new package or
program starts reading the corpus and is not listed, its tests pass locally
(full checkout) and then fail in CI with a missing-file error, on whichever PR
happens to touch it first. This test finds the readers from the source so the
list cannot silently go stale.

What counts as a possible reader: a source or fixture file under
``code/packages`` or ``code/programs`` whose executable text mentions
``human-languages``, other than the
``_fonts`` folder (always checked out, 2.4 MB, read by rust/font-subset,
glyph-parser and pdf) and changelogs. The TypeScript/TSX scan omits only
standalone comments it can classify before JSX text; executable strings and
ambiguous syntax remain possible readers. A mention is accepted when its
package is in the gate, or is one of the ``MENTION_ONLY`` build tools below.
"""

from __future__ import annotations

import json
import os
import tempfile
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parents[3]
GATE_FILE = REPO / "code" / "specs" / "data" / "ci-gates.json"
GATE_ID = "human-language-corpus"

# Packages that name corpus paths without reading the corpus when they build or
# test. Each entry says why, because adding one removes the guard for it.
MENTION_ONLY = {
    # Generated registry of declared source inputs for the human-language-data
    # package. It lists paths as data; it reads them only when hashing that
    # package, which is in the gate.
    "dotnet/programs/build-tool-csharp": "source-input registry strings",
    "swift/programs/build-tool": "source-input registry strings",
    # Gate and planner tests build synthetic changed-file lists with corpus
    # paths; nothing opens a real corpus file (verified on a sparse tree).
    "go/programs/build-tool": "string literals in gate and planner tests",
}

SOURCE_SUFFIXES = (
    ".ts", ".tsx", ".mjs", ".js", ".cjs", ".py", ".rs", ".go", ".rb", ".sh",
    ".cs", ".fs", ".swift", ".kt", ".java", ".lua", ".pl", ".pm", ".ex", ".exs",
    ".hs", ".dart", ".json", ".txt", ".toml", ".ps1",
)
SKIP_DIRS = {
    "node_modules", "target", "dist", "build", ".venv", "__pycache__", ".git",
    ".dart_tool", ".build", "vendor", "_build", "deps",
}


def gate_packages() -> set[str]:
    registry = json.loads(GATE_FILE.read_text(encoding="utf-8"))
    return set(registry["gates"][GATE_ID]["packages"])


def package_of(relative: str) -> str:
    """Qualified package name the build tool uses for a repo-relative path."""
    parts = relative.split("/")
    if parts[1] == "packages":
        return f"{parts[2]}/{parts[3]}"
    return f"{parts[2]}/programs/{parts[3]}"


def without_proven_ts_comments(text: str) -> str:
    """Mask only standalone TS comments, keeping code and uncertain text.

    A raw slash in JSX text is not a comment, so after the first source ``<``
    we conservatively retain every later line. Template interpolation is
    likewise retained as a whole: this lexical guard does not parse it.
    """
    kept: list[str] = []
    block = False
    quote = ""
    jsx_possible = False
    for line in text.splitlines(keepends=True):
        if block:
            end = line.find("*/")
            if end < 0:
                kept.append("\n" if line.endswith("\n") else "")
                continue
            line = line[end + 2 :]
            block = False
        elif not quote and not jsx_possible:
            stripped = line.lstrip()
            if stripped.startswith("//"):
                kept.append("\n" if line.endswith("\n") else "")
                continue
            if stripped.startswith("/*"):
                end = line.find("*/", len(line) - len(stripped) + 2)
                if end < 0:
                    block = True
                    kept.append("\n" if line.endswith("\n") else "")
                    continue
                line = line[end + 2 :]

        kept.append(line)
        # Track lexical state only to avoid treating template/quoted or JSX
        # text on later lines as a comment. Inline comments remain in `kept`;
        # that is a deliberate conservative false-positive rather than a skip.
        index = 0
        while index < len(line):
            char = line[index]
            if quote:
                if char == "\\":
                    index += 2
                    continue
                if char == quote:
                    quote = ""
            elif char in ("'", '"', "`"):
                quote = char
            elif char == "<":
                jsx_possible = True
            elif char == "/" and line[index : index + 2] == "//":
                break
            index += 1
    return "".join(kept)


def file_mentions_corpus(relative: str, text: str) -> bool:
    """Apply the same bounded source-context test used by the repo scan."""
    if relative.endswith((".ts", ".tsx")):
        text = without_proven_ts_comments(text)
    return any(
        "human-languages" in line and "human-languages/_fonts" not in line
        for line in text.splitlines()
    )


def corpus_mentions(root: Path = REPO) -> dict[str, list[str]]:
    """Map package -> files that mention the corpus (outside ``_fonts``)."""
    found: dict[str, list[str]] = {}
    for top in ("code/packages", "code/programs"):
        for directory, subdirs, files in os.walk(root / top):
            subdirs[:] = [d for d in subdirs if d not in SKIP_DIRS]
            for name in files:
                if not name.endswith(SOURCE_SUFFIXES) or name.startswith("CHANGELOG"):
                    continue
                path = Path(directory) / name
                try:
                    text = path.read_text(encoding="utf-8", errors="ignore")
                except OSError:
                    continue
                relative = path.relative_to(root).as_posix()
                if not file_mentions_corpus(relative, text):
                    continue
                found.setdefault(package_of(relative), []).append(relative)
    return found


def uncovered_reader_files_from_mentions(
    mentions: dict[str, list[str]],
) -> dict[str, str]:
    """Compare discovered readers with the real gate and bounded exceptions."""
    covered = gate_packages() | set(MENTION_ONLY)
    return {
        package: files[0]
        for package, files in sorted(mentions.items())
        if package not in covered
    }


def uncovered_reader_files(root: Path = REPO) -> dict[str, str]:
    """Run the same scan and coverage predicate as the CI guard."""
    return uncovered_reader_files_from_mentions(corpus_mentions(root))


class HumanLanguageCorpusConsumers(unittest.TestCase):
    def test_engram_comment_is_not_a_reader_but_a_real_read_is(self) -> None:
        relative = "code/programs/typescript/engram-docs/src/components/Download.tsx"
        source = (REPO / relative).read_text(encoding="utf-8")
        self.assertNotIn("typescript/programs/engram-docs", corpus_mentions())
        self.assertFalse(file_mentions_corpus(relative, source))
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            fixture = root / relative
            fixture.parent.mkdir(parents=True)
            for inert in (source, '// "human-languages"\n' + source):
                fixture.write_text(inert, encoding="utf-8")
                self.assertEqual({}, uncovered_reader_files(root))
            for added in (
                '\nimport { data } from "../../../../../learning/human-languages/data";\n',
                '\nconst corpus = await readFile("code/learning/human-languages/data");\n',
            ):
                with self.subTest(added=added):
                    fixture.write_text(source + added, encoding="utf-8")
                    expected = {package_of(relative): relative}
                    self.assertEqual(expected, uncovered_reader_files(root))
                    # A fabricated skipped read must fail the same coverage
                    # predicate used by the complete repository check.
                    self.assertNotEqual(
                        expected, uncovered_reader_files_from_mentions({})
                    )

    def test_ts_comment_classifier_keeps_ambiguous_executable_mentions(self) -> None:
        relative = "code/programs/typescript/engram-docs/src/components/Download.tsx"
        self.assertFalse(file_mentions_corpus(relative, '// "human-languages"\n'))
        self.assertFalse(file_mentions_corpus(relative, '/* human-languages */\n'))
        for source in (
            'const path = "code/learning/human-languages"; // comment\n',
            '/* note */ const path = "human-languages";\n',
            'const url = "https://example.test";\nconst path = "human-languages";\n',
            'const template = `prefix ${readFile("human-languages")}`;\n',
            'return <div>\n// human-languages\n</div>;\n',
        ):
            with self.subTest(source=source):
                self.assertTrue(file_mentions_corpus(relative, source))

    def test_every_reader_is_in_the_gate(self) -> None:
        self.assertEqual(
            {},
            uncovered_reader_files(),
            "These packages have executable or conservatively retained "
            "code/learning/human-languages mentions but are not in "
            f"the '{GATE_ID}' gate in code/specs/data/ci-gates.json. Review "
            "whether they read the corpus: add real readers to the gate, or "
            "document inert path data in MENTION_ONLY with a reason. A comment "
            "in a proven TypeScript/TSX source context is omitted already.",
        )

    def test_gate_packages_still_exist_and_still_read_the_corpus(self) -> None:
        # A stale gate entry costs a full corpus checkout for nothing.
        mentions = corpus_mentions()
        stale = sorted(gate_packages() - set(mentions))
        self.assertEqual(
            [],
            stale,
            f"'{GATE_ID}' lists packages that no longer mention the corpus; "
            "remove them so builds that touch them stay on the lean checkout.",
        )

    def test_mention_only_entries_are_real(self) -> None:
        mentions = corpus_mentions()
        stale = sorted(set(MENTION_ONLY) - set(mentions))
        self.assertEqual([], stale, "MENTION_ONLY lists a package that mentions nothing")

    def test_gate_has_no_corpus_path_glob(self) -> None:
        # Deliberate. A glob such as code/learning/human-languages/** makes the
        # gate fire for every corpus-only change, which the selectivity test in
        # cigates_test.go (TestPathShardedLanguageDiffsStaySelective) forbids, and
        # at ~10,000 changed corpus paths it exceeds the matcher's work limit
        # (CI_GATE_MATCH_LIMIT_EXCEEDED). The gate only has to answer "is a
        # package that reads the corpus being built", which `packages` does: a
        # corpus-only change affects no package, so its build needs no corpus.
        registry = json.loads(GATE_FILE.read_text(encoding="utf-8"))
        paths = registry["gates"][GATE_ID].get("paths", [])
        self.assertEqual(
            [],
            [p for p in paths if "human-languages" in p],
            "do not add a corpus path glob to this gate; see this test's comment",
        )


if __name__ == "__main__":
    unittest.main()
