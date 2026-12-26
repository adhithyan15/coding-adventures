"""F12: GrammarParser never consumes a LEX_ERROR token.
=====================================================

The grammar lexer's one-token-at-a-time API (``GrammarLexer.next_token``)
turns text it cannot lex into a ``LEX_ERROR`` token instead of raising, so
that a parse fails only if it needs that text. That holds only if no grammar
element accepts one. A LEX_ERROR carries the raw text as its value, so a
literal, which matches by value, would take ``enum`` in ``x.enum`` (with
``enum`` reserved) as the keyword ``"enum"``.

These tests are modelled on the Rust port's ``tests/lex_error_tokens.rs``
and the Go port's ``lex_error_test.go``. Every refusal has a positive
control: the same grammar accepts the same input without the bad text, so a
test cannot pass merely because the grammar never matched anything.
"""

from __future__ import annotations

import lexer
from _harness import raises
from grammar_tools import parse_parser_grammar, parse_token_grammar
from lexer import GrammarLexer, Token, TokenType

from lang_parser.grammar_parser import (
    LEX_ERROR_TYPE_NAME,
    GrammarParseError,
    GrammarParser,
    _token_type_name,
)

TOKENS = 'NAME = /[a-z]+/\nDOT = "."\nskip:\n  WS = /[ \\n]+/\n'
MEMBER_GRAMMAR = 'prog = NAME DOT ( "enum" | NAME ) ;'


def pull(source: str, reserved: bool = False) -> list[Token]:
    """Lex ``source`` one token at a time, as F12's token source will, until
    EOF."""
    text = TOKENS + ("reserved:\n  enum\n" if reserved else "")
    lx = GrammarLexer(source, parse_token_grammar(text))
    out: list[Token] = []
    for _ in range(len(source) + 2):
        token = lx.next_token()
        out.append(token)
        if token.type == TokenType.EOF:
            return out
    raise AssertionError("no EOF")


def parse(grammar: str, tokens: list[Token]) -> object:
    return GrammarParser(tokens, parse_parser_grammar(grammar)).parse()


class TestLiteralMatches:
    def test_a_literal_matches_a_real_token_with_that_value(self) -> None:
        # Control: without ``enum`` reserved, ``enum`` is a NAME and the
        # literal (the first alternative) takes it.
        parse(MEMBER_GRAMMAR, pull("x.enum"))

    def test_a_literal_never_matches_a_lex_error_with_that_value(self) -> None:
        tokens = pull("x.enum", reserved=True)
        bad = tokens[2]
        assert (bad.type, bad.value) == (LEX_ERROR_TYPE_NAME, "enum")
        with raises(GrammarParseError):
            parse(MEMBER_GRAMMAR, tokens)

    def test_a_literal_after_skipped_newlines_refuses_it_too(self) -> None:
        # Newlines are insignificant in this grammar, so the literal skips
        # them first and then meets the LEX_ERROR.
        newline_tokens = [
            Token(TokenType.NAME, "x", 1, 1),
            Token(TokenType.NEWLINE, "\\n", 1, 2),
            Token(LEX_ERROR_TYPE_NAME, "y", 2, 1),
            Token(TokenType.EOF, "", 2, 2),
        ]
        with raises(GrammarParseError):
            parse('prog = NAME "y" ;', newline_tokens)
        clean = list(newline_tokens)
        clean[2] = Token("NAME", "y", 2, 1)
        parse('prog = NAME "y" ;', clean)


class TestTokenReferences:
    def test_no_token_reference_matches_a_lex_error(self) -> None:
        # Not even a reference spelled LEX_ERROR, and not as one choice of
        # an alternation.
        for grammar in (
            "prog = NAME DOT LEX_ERROR ;",
            "prog = NAME DOT NAME ;",
            "prog = NAME DOT ( NAME | DOT | LEX_ERROR ) ;",
            "prog = NAME DOT ( LEX_ERROR | NAME ) NAME ;",
        ):
            with raises(GrammarParseError):
                parse(grammar, pull("x.enum", reserved=True))
        # Control: the same input without the reserved word parses.
        parse("prog = NAME DOT NAME ;", pull("x.enum"))

    def test_the_failure_names_what_was_expected_at_the_lex_error(self) -> None:
        # The refusal records its expected-token failure, so the furthest
        # failure (the parse error's position) is the LEX_ERROR itself.
        tokens = pull("x.enum", reserved=True)
        try:
            parse("prog = NAME { DOT NAME } ;", tokens)
        except GrammarParseError as exc:
            assert exc.token is tokens[2], exc.token
            assert "Expected NAME, got 'enum'" in str(exc), str(exc)
        else:
            raise AssertionError("the LEX_ERROR was consumed")
        try:
            parse('prog = NAME { DOT "enum" } ;', tokens)
        except GrammarParseError as exc:
            assert exc.token is tokens[2], exc.token
            assert "Expected \"enum\", got 'enum'" in str(exc), str(exc)
        else:
            raise AssertionError("the LEX_ERROR was consumed")


class TestEndOfInput:
    def test_the_eof_after_a_lex_error_is_never_a_successful_end(self) -> None:
        # The lexer returns EOF right after a LEX_ERROR. Grammars that would
        # accept an end of input there (a nullable rule, an explicit EOF, a
        # negative lookahead, an optional) must still fail: the LEX_ERROR
        # stands between.
        for grammar, source in (
            ("prog = { NAME } ;", "x y \u00a7"),
            ("prog = { NAME } ;", "\u00a7"),
            ("prog = NAME EOF ;", "x \u00a7"),
            ("prog = NAME !NAME ;", "x \u00a7"),
            ("prog = NAME [ DOT ] ;", "x \u00a7"),
            ("prog = NAME { DOT NAME } ;", "x.y.\u00a7"),
        ):
            tokens = pull(source)
            assert _token_type_name(tokens[-2]) == LEX_ERROR_TYPE_NAME, tokens
            assert tokens[-1].type == TokenType.EOF
            with raises(GrammarParseError):
                parse(grammar, tokens)
            # Control: the same grammar accepts the input without the bad
            # text (and without the dangling dot that preceded it).
            clean = pull(source.removesuffix("\u00a7").removesuffix("."))
            parse(grammar, clean)


class TestTheMark:
    def test_a_hand_built_lex_error_is_refused_by_reference_and_literal(
        self,
    ) -> None:
        for grammar in ("prog = NAME NAME ;", 'prog = NAME "y" ;'):
            tokens = [
                Token(TokenType.NAME, "x", 1, 1),
                Token(LEX_ERROR_TYPE_NAME, "y", 1, 3),
                Token(TokenType.EOF, "", 1, 4),
            ]
            with raises(GrammarParseError):
                parse(grammar, tokens)
            parse(grammar, pull("x y"))

    def test_the_parser_and_lexer_agree_on_the_name(self) -> None:
        assert LEX_ERROR_TYPE_NAME == lexer.LEX_ERROR_TYPE_NAME == "LEX_ERROR"
