"""Tests for code/scripts/token_regex_redos.py (the ReDoS check).

The important ones are the *negative controls*: the patterns this repository
actually shipped before the fix must still be reported. A check that stops
detecting them would otherwise keep passing forever.
"""

from __future__ import annotations

import signal
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import token_regex_redos as redos

# Exponential patterns exactly as they were shipped. Each has two ways to
# consume the same text: a newline (triple quotes) or "}}" (C#).
OLD_PATTERNS = {
    "python triple double": r'"""([^"\\]|\\.|\n)*"""',
    "python triple single": r"'''([^'\\]|\\.|\n)*'''",
    "prefixed triple": r'[uU][rR]"""([^"\\]|\\.|\n)*"""|[rR][uU]"""([^"\\]|\\.|\n)*"""',
    "starlark bytes": r'[bB]?"""([^"\\]|\\.|\n)*"""',
    "csharp interpolated": r'\$"([^"\\{]|\\.|\{\{|\}\})*"',
    "csharp verbatim": r'(\$@|@\$)"([^"{]|""|\{\{|\}\})*"',
}

# Their replacements.
NEW_PATTERNS = {
    "python triple double": r'"""([^"\\\n]|\\.|\n)*"""',
    "python triple single": r"'''([^'\\\n]|\\.|\n)*'''",
    "prefixed triple": r'[uU][rR]"""([^"\\\n]|\\.|\n)*"""|[rR][uU]"""([^"\\\n]|\\.|\n)*"""',
    "starlark bytes": r'[bB]?"""([^"\\\n]|\\.|\n)*"""',
    "csharp interpolated": r'\$"([^"\\{]|\\.|\{\{)*"',
    "csharp verbatim": r'(\$@|@\$)"([^"{]|""|\{\{)*"',
}

# Enough CPU for any linear pattern, and nowhere near enough for 2**48 steps.
BUDGET = 1.0


@unittest.skipUnless(hasattr(signal, "setitimer"), "needs POSIX timers")
class DetectionTests(unittest.TestCase):
    def setUp(self) -> None:
        self.inputs = list(redos.hostile_inputs())

    def culprit(self, pattern: str) -> str | None:
        compiled = redos.compile_like_a_lexer(pattern, True)
        return redos.slow_input(compiled, self.inputs, BUDGET)

    def test_every_old_pattern_is_detected(self) -> None:
        for name, pattern in OLD_PATTERNS.items():
            with self.subTest(name):
                self.assertIsNotNone(self.culprit(pattern))

    def test_every_replacement_is_clean(self) -> None:
        for name, pattern in NEW_PATTERNS.items():
            with self.subTest(name):
                self.assertIsNone(self.culprit(pattern))


class GrammarDirectoryTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)

    def grammar(self, text: str) -> None:
        (self.root / "g.tokens").write_text(text, encoding="utf-8")

    def check(self, **options: object) -> tuple[int, list[str]]:
        options.setdefault("uncompilable", frozenset())
        return redos.check(self.root, **options)

    def test_reads_every_section_and_guarded_definitions(self) -> None:
        self.grammar(
            "# NOT = /a/\n"
            'LIT = "x"\n'
            "A = /a\\/b/ -> B\n"
            "BOM = /[/]/ @input_start\n"
            "skip:\n"
            "  WS = /[ ]+/\n"
        )
        self.assertEqual(
            list(redos.definitions(self.root / "g.tokens")),
            [
                ("A", 3, "a\\/b", True),
                ("BOM", 4, "[/]", True),
                ("WS", 6, "[ ]+", True),
            ],
        )

    def test_case_insensitive_grammar(self) -> None:
        self.grammar("case_sensitive: false\nA = /a/\n")
        self.assertFalse(next(redos.definitions(self.root / "g.tokens"))[3])

    @unittest.skipUnless(hasattr(signal, "setitimer"), "needs POSIX timers")
    def test_exponential_definition_is_a_finding(self) -> None:
        self.grammar(f"S = /{OLD_PATTERNS['python triple double']}/\n")
        tested, findings = self.check(budget=BUDGET)
        self.assertEqual(tested, 1)
        self.assertEqual(len(findings), 1)
        self.assertIn("g.tokens:1 S", findings[0])

    def test_uncompilable_pattern_fails_unless_listed(self) -> None:
        self.grammar("A = /\\p{L}/\n")
        self.assertIn("does not compile", self.check()[1][0])
        listed = frozenset({("g.tokens", "A")})
        self.assertEqual(self.check(uncompilable=listed)[1], [])

    def test_stale_uncompilable_entry_is_a_finding(self) -> None:
        self.grammar('A = "a"\n')
        findings = self.check(uncompilable=frozenset({("g.tokens", "A")}))[1]
        self.assertIn("stale", findings[0])

    def test_no_patterns_is_not_a_pass(self) -> None:
        self.assertEqual(redos.main(["--grammar-dir", str(self.root)]), 2)


if __name__ == "__main__":
    unittest.main()
