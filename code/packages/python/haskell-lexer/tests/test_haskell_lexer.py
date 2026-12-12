"""Tests for the Haskell lexer package."""

from __future__ import annotations

from collections.abc import Callable

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

from haskell_lexer import create_haskell_lexer, tokenize_haskell


def test_default_version_uses_haskell2010() -> None:
    lexer = create_haskell_lexer("x")
    tokens = lexer.tokenize()
    assert tokens[0].type_name == "NAME"


def test_layout_tokens_are_emitted() -> None:
    tokens = tokenize_haskell("let\n  x = y\nin x")
    types = [token.type_name for token in tokens]
    assert "VIRTUAL_LBRACE" in types
    assert "VIRTUAL_RBRACE" in types


def test_versioned_grammar_is_available() -> None:
    tokens = tokenize_haskell("x", "98")
    assert tokens[0].type_name == "NAME"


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
    """Collect all Haskell lexer tests into a deterministic Suite."""
    suite = Suite()
    for name, obj in list(globals().items()):
        if name.startswith("test_") and callable(obj):
            suite.add(name, _wrap(obj))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
