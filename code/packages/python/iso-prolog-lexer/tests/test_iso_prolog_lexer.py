"""Tests for tokenizing ISO/Core Prolog source."""

from __future__ import annotations

from collections.abc import Callable
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main
from lexer import Token, TokenType

from iso_prolog_lexer import (
    __version__,
    create_iso_prolog_lexer,
    tokenize_iso_prolog,
)
from iso_prolog_lexer._grammar import TOKEN_GRAMMAR


def token_types(tokens: list[Token]) -> list[str]:
    """Return token type names as strings for readable assertions."""

    result: list[str] = []
    for token in tokens:
        if isinstance(token.type, TokenType):
            result.append(token.type.name)
        else:
            result.append(token.type)
    return result


class TestVersion:
    """Verify the package is importable and versioned."""

    def test_version_exists(self) -> None:
        assert __version__ == "0.1.0"


class TestIsoTokenization:
    """ISO/Core source should tokenize through its pre-compiled grammar."""

    def test_uses_precompiled_iso_token_grammar(self) -> None:
        lexer = create_iso_prolog_lexer("parent(homer, bart).\n")

        assert lexer._grammar is TOKEN_GRAMMAR

    def test_fact(self) -> None:
        tokens = tokenize_iso_prolog("parent(homer, bart).\n")

        assert token_types(tokens) == [
            "ATOM",
            "LPAREN",
            "ATOM",
            "COMMA",
            "ATOM",
            "RPAREN",
            "DOT",
            "EOF",
        ]

    def test_rule_query_and_list(self) -> None:
        tokens = tokenize_iso_prolog("?- member(X, [a, b | T]).\n")

        assert token_types(tokens) == [
            "QUERY",
            "ATOM",
            "LPAREN",
            "VARIABLE",
            "COMMA",
            "LBRACKET",
            "ATOM",
            "COMMA",
            "ATOM",
            "BAR",
            "VARIABLE",
            "RBRACKET",
            "RPAREN",
            "DOT",
            "EOF",
        ]

    def test_dcg_rule_with_braced_goal(self) -> None:
        tokens = tokenize_iso_prolog("digits(X) --> { X = done }, [X].\n")

        assert token_types(tokens) == [
            "ATOM",
            "LPAREN",
            "VARIABLE",
            "RPAREN",
            "DCG",
            "LCURLY",
            "VARIABLE",
            "ATOM",
            "ATOM",
            "RCURLY",
            "COMMA",
            "LBRACKET",
            "VARIABLE",
            "RBRACKET",
            "DOT",
            "EOF",
        ]

    def test_create_iso_prolog_lexer(self) -> None:
        lexer = create_iso_prolog_lexer("likes(marge, donuts).\n")

        assert token_types(lexer.tokenize()) == [
            "ATOM",
            "LPAREN",
            "ATOM",
            "COMMA",
            "ATOM",
            "RPAREN",
            "DOT",
            "EOF",
        ]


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
    """Collect all iso-prolog-lexer tests into a deterministic ``Suite``."""
    suite = Suite()
    for name, obj in list(globals().items()):
        if name.startswith("Test") and isinstance(obj, type):
            for method_name, member in obj.__dict__.items():
                if method_name.startswith("test_") and callable(member):

                    def _call(cls: type[Any] = obj, m: str = method_name) -> None:
                        getattr(cls(), m)()

                    suite.add(f"{obj.__name__}.{method_name}", _wrap(_call))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
