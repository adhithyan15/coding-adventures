"""Token patterns that were once quadratic still match in linear time.

A lexer tries each pattern at each position. A pattern that reads a long run
again for every place it could have stopped is quadratic, and a crafted file
then stalls the lexer. Ten times the input should cost about ten times as
long; a quadratic pattern costs about a hundred times.

This reads the ``.tokens`` files themselves, so a grammar that goes back to a
quadratic shape fails here even while every checked-in copy is still good.
"""

from __future__ import annotations

import re
import time

from test_round_trip_repo import GRAMMARS_DIR

from grammar_tools import parse_token_grammar

#: (file, definition, start of the witness, what is then repeated)
WITNESSES = (
    ("css/css.tokens", "DIMENSION", "", "1"),
    ("css/css.tokens", "PERCENTAGE", "", "1"),
    ("lattice/lattice.tokens", "DIMENSION", "", "1"),
    ("lattice/lattice.tokens", "PERCENTAGE", "", "1"),
    ("excel/excel.tokens", "NUMBER_EXP", "", "1"),
    ("mermaid/requirement.tokens", "RELATIONSHIP", "a", " "),
    ("mermaid/radar.tokens", "CURVE_STATEMENT", "curve", " "),
    ("mermaid/radar.tokens", "CURVE_STATEMENT", "curve a{1},", " "),
    ("mermaid/swimlane.tokens", "DOTTED_LABEL_EDGE_LINE", "A-.a", "."),
    ("mermaid/swimlane.tokens", "DOTTED_LABEL_EDGE_LINE", "A", "-.a"),
)


def _best_seconds(regex: re.Pattern[str], text: str) -> float:
    """The quickest of several timings, which is the least disturbed one."""
    best = float("inf")
    for _ in range(3):
        start = time.perf_counter()
        for _ in range(3):
            regex.match(text)
        best = min(best, time.perf_counter() - start)
    return best


def test_changed_token_patterns_match_in_linear_time() -> None:
    for file, name, head, unit in WITNESSES:
        text = (GRAMMARS_DIR / file).read_text(encoding="utf-8")
        grammar = parse_token_grammar(text)
        (pattern,) = [d.pattern for d in grammar.definitions if d.name == name]
        regex = re.compile(pattern)
        short = _best_seconds(regex, head + unit * (2_000 // len(unit)))
        long = _best_seconds(regex, head + unit * (20_000 // len(unit)))
        assert long < 40 * max(short, 20e-6), (
            f"{file} {name}: {short:.6f}s then {long:.6f}s"
        )
