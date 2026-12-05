"""Tests for the Haskell parser package."""

from __future__ import annotations

from collections.abc import Callable

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

from haskell_parser import create_haskell_parser, parse_haskell


def test_parser_root_is_file() -> None:
    ast = parse_haskell("x")
    assert ast.rule_name == "file"


def test_create_parser_returns_working_parser() -> None:
    parser = create_haskell_parser("let { x = y } in x", "2010")
    ast = parser.parse()
    assert ast.rule_name == "file"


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
    """Collect all Haskell parser tests into a deterministic Suite."""
    suite = Suite()
    for name, obj in list(globals().items()):
        if name.startswith("test_") and callable(obj):
            suite.add(name, _wrap(obj))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
