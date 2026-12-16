"""Tests for tokenizing SWI-Prolog source."""

from __future__ import annotations

from collections.abc import Callable
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main
from lexer import Token, TokenType

from swi_prolog_lexer import (
    __version__,
    create_swi_prolog_lexer,
    tokenize_swi_prolog,
)
from swi_prolog_lexer._grammar import TOKEN_GRAMMAR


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


class TestSwiTokenization:
    """SWI-Prolog source should tokenize through its pre-compiled grammar."""

    def test_uses_precompiled_swi_token_grammar(self) -> None:
        lexer = create_swi_prolog_lexer("parent(homer, bart).\n")

        assert lexer._grammar is TOKEN_GRAMMAR

    def test_fact(self) -> None:
        tokens = tokenize_swi_prolog("parent(homer, bart).\n")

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

    def test_line_and_block_comments_are_skipped(self) -> None:
        tokens = tokenize_swi_prolog(
            "% line comment\nparent(homer, bart). /* block comment */\n",
        )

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

    def test_directive_and_backquoted_string(self) -> None:
        tokens = tokenize_swi_prolog(":- initialization(main).\nmessage(`hello`).\n")

        assert token_types(tokens) == [
            "RULE",
            "ATOM",
            "LPAREN",
            "ATOM",
            "RPAREN",
            "DOT",
            "ATOM",
            "LPAREN",
            "STRING",
            "RPAREN",
            "DOT",
            "EOF",
        ]

    def test_dcg_rule_with_braced_goal(self) -> None:
        tokens = tokenize_swi_prolog("digits(X) --> { X = done }, [X].\n")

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

    def test_clpfd_range_operator_is_one_symbolic_atom(self) -> None:
        tokens = tokenize_swi_prolog("?- X in 1..4, X #=< 3.\n")

        assert [(token.type_name, token.value) for token in tokens] == [
            ("QUERY", "?-"),
            ("VARIABLE", "X"),
            ("ATOM", "in"),
            ("INTEGER", "1"),
            ("ATOM", ".."),
            ("INTEGER", "4"),
            ("COMMA", ","),
            ("VARIABLE", "X"),
            ("ATOM", "#=<"),
            ("INTEGER", "3"),
            ("DOT", "."),
            ("EOF", ""),
        ]

    def test_create_swi_prolog_lexer(self) -> None:
        lexer = create_swi_prolog_lexer("likes(marge, donuts).\n")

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
    """Collect all swi-prolog-lexer tests into a deterministic Suite."""
    suite = Suite()
    for attr_name, obj in list(globals().items()):
        if attr_name.startswith("Test") and isinstance(obj, type):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):

                    def _call(cls: type[Any] = obj, method_name: str = name) -> None:
                        getattr(cls(), method_name)()

                    suite.add(f"{obj.__name__}.{name}", _wrap(_call))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
