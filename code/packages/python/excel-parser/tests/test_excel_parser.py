from __future__ import annotations

from collections.abc import Callable

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

from excel_parser import create_excel_parser, parse_excel_formula


def test_parse_function_call_formula() -> None:
    ast = parse_excel_formula("=SUM(A1:B2)")
    assert ast.rule_name == "formula"


def test_parse_column_range_formula() -> None:
    ast = parse_excel_formula("A:C")
    assert ast.rule_name == "formula"


def test_parse_row_range_formula() -> None:
    ast = parse_excel_formula("1:3")
    assert ast.rule_name == "formula"


def test_factory_creates_parser() -> None:
    parser = create_excel_parser("A1")
    assert parser.parse().rule_name == "formula"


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
    """Collect all excel_parser tests into a deterministic Suite."""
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
