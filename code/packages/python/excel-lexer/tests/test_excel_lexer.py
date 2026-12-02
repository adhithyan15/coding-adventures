from __future__ import annotations

from collections.abc import Callable

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

from excel_lexer import create_excel_lexer, tokenize_excel_formula


def token_types(source: str) -> list[str]:
    return [token.type_name for token in tokenize_excel_formula(source)]


def test_function_names_are_reclassified() -> None:
    assert token_types("=SUM(A1)")[:3] == ["EQUALS", "FUNCTION_NAME", "LPAREN"]


def test_table_names_are_reclassified() -> None:
    assert token_types("DeptSales[Sales Amount]")[0] == "TABLE_NAME"


def test_factory_matches_direct_tokenize() -> None:
    source = "A1 + 1"
    assert create_excel_lexer(source).tokenize() == tokenize_excel_formula(source)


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
