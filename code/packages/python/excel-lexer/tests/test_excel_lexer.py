from __future__ import annotations

import re
import time
from collections.abc import Callable

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

from excel_lexer import create_excel_lexer, tokenize_excel_formula
from excel_lexer._grammar import TOKEN_GRAMMAR


def token_types(source: str) -> list[str]:
    return [token.type_name for token in tokenize_excel_formula(source)]


def test_function_names_are_reclassified() -> None:
    assert token_types("=SUM(A1)")[:3] == ["EQUALS", "FUNCTION_NAME", "LPAREN"]


def test_table_names_are_reclassified() -> None:
    assert token_types("DeptSales[Sales Amount]")[0] == "TABLE_NAME"


def test_factory_matches_direct_tokenize() -> None:
    source = "A1 + 1"
    assert create_excel_lexer(source).tokenize() == tokenize_excel_formula(source)


# ---------------------------------------------------------------------------
# Linear matching
#
# A lexer tries each pattern at each position. A pattern that reads a long run
# again for every place it could have stopped is quadratic, and a crafted file
# then stalls the lexer. Ten times the input should cost about ten times as
# long; a quadratic pattern costs about a hundred times.
# ---------------------------------------------------------------------------


def _best_seconds(regex: re.Pattern[str], text: str) -> float:
    """The quickest of several timings, which is the least disturbed one."""
    best = float("inf")
    for _ in range(3):
        start = time.perf_counter()
        for _ in range(3):
            regex.match(text)
        best = min(best, time.perf_counter() - start)
    return best


def _assert_linear(name: str, unit: str) -> None:
    (pattern,) = [d.pattern for d in TOKEN_GRAMMAR.definitions if d.name == name]
    regex = re.compile(pattern)
    short = _best_seconds(regex, unit * (2_000 // len(unit)))
    long = _best_seconds(regex, unit * (20_000 // len(unit)))
    assert long < 40 * max(short, 2e-6), f"{name}: {short:.6f}s then {long:.6f}s"


def test_long_digit_runs_match_in_linear_time() -> None:
    _assert_linear("NUMBER_EXP", "1")


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Collect all excel_lexer tests into a deterministic Suite."""
    suite = Suite()
    for name, obj in list(globals().items()):
        if (
            name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == __name__
        ):
            suite.add(name, _wrap(obj))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
