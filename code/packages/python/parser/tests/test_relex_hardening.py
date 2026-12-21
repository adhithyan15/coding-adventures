"""F12 hardening: what a hostile grammar cannot do.
=================================================

A finding of the security review of the Python port, pinned here.

**Relex tables are hashed.** A ``relex:`` section may name thousands of
``from`` kinds. If the parser scanned them, every token lexed and every
mismatch would cost time proportional to that number, uncharged to the
work budget: a few kilobytes of .grammar file could make each token take
milliseconds. The tables are a set and a dictionary instead, and the
total number of (target, from) pairs is capped (``MAX_RELEX_PAIRS``).

The cost tests count, rather than time. A token whose type is a *counting
string* (a ``str`` subclass that counts every ``__eq__`` and ``__hash__``)
tells exactly how many comparisons a lookup made. A scan makes one or more
per kind; a hashed lookup makes a fixed few, so the tests assert the count
is the same with one kind and with 4096.

Every refusal has its negative control: the same thing done right works.
"""

from __future__ import annotations

from collections.abc import Callable
from enum import Enum
from typing import Any

from _harness import raises
from _relex_support import RELEX_RULES, CharLexer, lexer_for
from grammar_tools import (
    MAX_RELEX_FROM,
    MAX_RELEX_PAIRS,
    RelexRule,
    parse_parser_grammar,
)
from lexer import Token, TokenType

from lang_parser import GrammarParser, LexerTokenSource
from lang_parser.grammar_parser import _compile_relex
from lang_parser.token_source import LEX_ERROR_TYPE_NAME, token_has_type


class CountingKind(str):
    """A token type that counts how often it is compared or hashed.

    ``calls`` is shared by every instance; ``measure`` resets it around one
    operation.
    """

    calls = 0

    def __eq__(self, other: object) -> bool:
        CountingKind.calls += 1
        return str.__eq__(self, other)

    def __ne__(self, other: object) -> bool:
        CountingKind.calls += 1
        return str.__ne__(self, other)

    def __hash__(self) -> int:
        CountingKind.calls += 1
        return str.__hash__(self)


def measure[R](fn: Callable[[], R]) -> tuple[R, int]:
    """Run ``fn()`` and return its result and the comparisons it made."""
    CountingKind.calls = 0
    result = fn()
    return result, CountingKind.calls


def counting_token(kind: str) -> Token:
    return Token(CountingKind(kind), "x", 1, 1)  # type: ignore[arg-type]


def wide_rules(rules: int, target: str = "SLASH") -> list[RelexRule]:
    """``rules`` hand-built rules for ``target``, each with the most
    sources a rule may have: rules x MAX_RELEX_FROM distinct kinds."""
    return [
        RelexRule(
            target,
            tuple(f"S{r}_{k}" for k in range(MAX_RELEX_FROM)),
            "div",
            r + 1,
        )
        for r in range(rules)
    ]


FULL = MAX_RELEX_PAIRS // MAX_RELEX_FROM  # rules that fill the pair cap


# ---------------------------------------------------------------------------
# Relex tables: hashed, capped, and equivalent to the scan they replace
# ---------------------------------------------------------------------------


class TestRelexTables:
    def test_the_compiled_tables_are_a_set_and_a_dictionary(self) -> None:
        alts, relexable = _compile_relex(
            [
                RelexRule("SLASH", ("REGEX", "NAME"), "div", 1),
                RelexRule("REGEX", ("SLASH",), "default", 2),
                # The same pair again (only a hand-built grammar can say
                # this): the first mode is kept, as a scan in grammar
                # order would have found it first.
                RelexRule("SLASH", ("REGEX",), "other", 3),
            ]
        )
        assert type(relexable) is frozenset
        assert relexable == {"REGEX", "NAME", "SLASH"}
        assert alts == {
            "SLASH": {"REGEX": "div", "NAME": "div"},
            "REGEX": {"SLASH": "default"},
        }
        assert all(type(table) is dict for table in alts.values())
        assert _compile_relex(None) == ({}, frozenset())

    def test_hand_built_rules_are_capped_like_a_relex_section(self) -> None:
        # Exactly MAX_RELEX_PAIRS pairs: accepted ...
        alts, relexable = _compile_relex(wide_rules(FULL))
        assert len(relexable) == MAX_RELEX_PAIRS
        assert len(alts["SLASH"]) == MAX_RELEX_PAIRS
        # ... one more: refused, before anything is built.
        too_many = [*wide_rules(FULL), RelexRule("NAME", ("REGEX",), "div", 99)]
        with raises(ValueError) as info:
            _compile_relex(too_many)
        assert str(info.value) == (
            f"too many relex (target, from) pairs (max {MAX_RELEX_PAIRS})"
        )
        # And through the public constructor.
        pg = parse_parser_grammar(RELEX_RULES)
        pg.relex = too_many
        with raises(ValueError):
            GrammarParser.with_lexer(lexer_for("a;"), pg)
        pg.relex = wide_rules(FULL)
        GrammarParser.with_lexer(lexer_for("a;"), pg)  # control

    def test_whether_a_token_may_be_re_read_costs_the_same_for_any_table(
        self,
    ) -> None:
        def cost(kinds: list[str], probe: str) -> tuple[bool, int]:
            source: LexerTokenSource[Any] = LexerTokenSource(CharLexer(""), kinds)
            token = counting_token(probe)
            return measure(lambda: source._is_relexable(token))

        few = ["S0"]
        many = [f"S{k}" for k in range(MAX_RELEX_PAIRS)]
        for probe, want in (("S0", True), ("NOPE", False)):
            small = cost(few, probe)
            large = cost(many, probe)
            assert small[0] is want and large[0] is want, probe
            # The same handful of comparisons, whatever the table size. (A
            # scan made at least one per kind: 4096 here.)
            assert large[1] == small[1] <= 4, (probe, small, large)

    def test_a_mismatch_looks_up_its_alternatives_once(self) -> None:
        def cost(rules: list[RelexRule], probe: str) -> tuple[object, int]:
            pg = parse_parser_grammar(RELEX_RULES)
            pg.relex = rules
            parser = GrammarParser.with_lexer(lexer_for("a;"), pg)
            found = counting_token(probe)
            # Only the lookup touches ``found``; what follows a hit (a peek
            # in mode div, which reads "a" as no SLASH) uses other tokens.
            return measure(lambda: parser._try_relex("SLASH", found))

        for probe in ("S0_0", "NOPE"):
            small = cost(wide_rules(1)[:1], probe)
            large = cost(wide_rules(FULL), probe)
            assert small[0] is None and large[0] is None
            assert large[1] == small[1] <= 4, (probe, small, large)

    def test_a_lex_error_is_never_looked_up(self) -> None:
        # The parser refuses a LEX_ERROR before it ever asks for a re-read,
        # and no rule may name one; the lookup refuses it a third time, so
        # neither of the other two is load-bearing alone.
        pg = parse_parser_grammar(RELEX_RULES)
        pg.relex = [RelexRule("SLASH", ("REGEX",), "div", 1)]
        parser = GrammarParser.with_lexer(lexer_for("a;"), pg)
        parser._lazy.alts["SLASH"][LEX_ERROR_TYPE_NAME] = "div"  # type: ignore[union-attr]
        error = Token(LEX_ERROR_TYPE_NAME, "@", 1, 1)  # type: ignore[arg-type]
        assert parser._try_relex("SLASH", error) is None
        assert parser.relex_stats().attempts == 0
        # Control: a REGEX is looked up and tried (the peek reads "a" in
        # mode div, which is no SLASH).
        regex = Token("REGEX", "/a/", 1, 1)  # type: ignore[arg-type]
        assert parser._try_relex("SLASH", regex) is None
        assert parser.relex_stats().attempts == 1

    def test_the_lookups_answer_as_token_has_type_does(self) -> None:
        # The set and dictionary lookups go by the token's type name. That
        # is the same answer as asking token_has_type of every kind because
        # TokenType is a plain Enum with no aliases: a token can equal only
        # the member its own name gives. Pin that, then compare directly.
        assert TokenType.__mro__ == (TokenType, Enum, object)
        assert all(m.name == n for n, m in TokenType.__members__.items())
        assert len(TokenType.__members__) == len(list(TokenType))

        # Every member a relex rule may name (EOF may not be a source).
        names = [m.name for m in TokenType if m.name != "EOF"]
        kind_sets = [
            [],
            ["NAME"],
            ["REGEX", "SLASH"],
            names,
            [*names, "REGEX", "SLASH", "S1"],
        ]
        tokens = [Token(m, "x", 1, 1) for m in TokenType] + [
            Token(kind, "x", 1, 1)  # type: ignore[arg-type]
            for kind in ("REGEX", "SLASH", "NAME", "S1", "other", LEX_ERROR_TYPE_NAME)
        ]
        for kinds in kind_sets:
            source: LexerTokenSource[Any] = LexerTokenSource(CharLexer(""), kinds)
            alts, _ = _compile_relex(
                [RelexRule("TARGET", (k,), "m", 1) for k in kinds]
            )
            table = alts.get("TARGET", {})
            for token in tokens:
                scan = any(token_has_type(token, k) for k in kinds)
                assert source._is_relexable(token) is scan, (kinds, token)
                kind = token.type if isinstance(token.type, str) else token.type.name
                hit = kind != LEX_ERROR_TYPE_NAME and kind in table
                assert hit is scan, (kinds, token)

        # A source built directly is not checked like a grammar's rules, so
        # it may be handed LEX_ERROR as a kind; a LEX_ERROR token is still of
        # no kind, as token_has_type says.
        odd = [LEX_ERROR_TYPE_NAME, "EOF", "NAME"]
        source = LexerTokenSource(CharLexer(""), odd)
        for token in tokens:
            scan = any(token_has_type(token, k) for k in odd)
            assert source._is_relexable(token) is scan, token
