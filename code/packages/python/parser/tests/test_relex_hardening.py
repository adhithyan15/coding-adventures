"""F12 hardening: what a hostile grammar or a misused lexer cannot do.
=================================================================

Two findings of the security review of the Python port, each pinned here.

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

**A lazy parser reads from the start, alone.** A lexer handed to
``GrammarParser.with_lexer`` part-way through its input, or already used by
another lazy parser, would let a parse succeed on a *suffix* of the input:
after a first parse of ``"evil admin 42 ok"`` failed, a second parser given
the same lexer once accepted ``42 ok``. The token source now refuses such a
lexer (``LexerInUseError``) before anything is lexed. And since the caller
still holds the lexer after ``with_lexer``, the source checks before each
lex that the lexer is where it left it: moved by anything else, before
``parse()`` or during it, the parse fails (``LexerFailedError``).

Every refusal has its negative control: the same thing done right works.
"""

from __future__ import annotations

import contextlib
import gc
from collections.abc import Callable
from enum import Enum
from typing import Any

from _harness import raises
from _relex_support import RELEX_DIV, RELEX_RULES, CharLexer, leaves, lexer_for
from grammar_tools import (
    MAX_RELEX_FROM,
    MAX_RELEX_PAIRS,
    RelexRule,
    parse_parser_grammar,
)
from lexer import Token, TokenType

import lang_parser
from lang_parser import (
    GrammarParseError,
    GrammarParser,
    LexerFailedError,
    LexerInUseError,
    LexerTokenSource,
    RelexUndo,
    ResumableLexer,
    TokenSourceError,
)
from lang_parser import token_source as token_source_module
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


class AnyModeLexer:
    """A ResumableLexer over single characters that accepts every mode
    without comparing it (so only the source touches a counting mode);
    state is the offset."""

    def __init__(self, src: str) -> None:
        self.src = src
        self.pos = 0

    def snapshot(self) -> int:
        return self.pos

    def restore(self, state: int) -> None:
        self.pos = state

    @property
    def offset(self) -> int:
        return self.pos

    def next_token(self, mode: str | None = None) -> Token:
        if self.pos >= len(self.src):
            return Token(TokenType.EOF, "", 1, self.pos + 1)
        self.pos += 1
        return Token("X", self.src[self.pos - 1], 1, self.pos)  # type: ignore[arg-type]


class TestReadingCache:
    def test_finding_a_cached_reading_costs_the_same_for_any_number_of_modes(
        self,
    ) -> None:
        # Every mode tried at a token leaves a cached reading there, and a
        # grammar may declare thousands of modes. Finding the reading for a
        # mode must not compare it with every mode tried before.
        def cost(modes: int) -> tuple[Token | None, int]:
            source: LexerTokenSource[Any] = LexerTokenSource(AnyModeLexer("xy"), ["X"])
            source.fill(0)
            tried = [CountingKind(f"g{k}") for k in range(modes)]
            for mode in tried:
                source.peek_at(0, mode)
            work = source.work_count()
            # The newest mode: a list searched in order compared it with
            # every one before it.
            result = measure(lambda: source.peek_at(0, tried[-1]))
            assert source.work_count() - work == 1  # a reuse: one unit
            return result

        small, large = cost(1), cost(512)
        assert small[0] is not None and large[0] is not None
        assert small[0].value == large[0].value == "x"
        assert large[1] == small[1] <= 4, (small, large)

    def test_a_reading_is_reused_only_for_its_own_mode(self) -> None:
        # Control: the cache answers by mode, never another mode's reading.
        source: LexerTokenSource[Any] = LexerTokenSource(AnyModeLexer("xy"), ["X"])
        source.fill(0)
        first = source.peek_at(0, "a")
        work = source.work_count()
        again = source.peek_at(0, "a")
        assert again is first and source.work_count() - work == 1
        other = source.peek_at(0, "b")
        assert other is not first and other is not None
        assert source.work_count() - work == 1 + 2  # lexed: one + one char


# ---------------------------------------------------------------------------
# One lexer, one lazy parser, from the start of the input
# ---------------------------------------------------------------------------

SUFFIX_TOKENS = "NAME = /[a-z]+/\nNUMBER = /[0-9]+/\nskip:\n  WS = /[ ]+/\n"
SUFFIX_GRAMMAR = "prog = NUMBER NAME ;"


def suffix_parser(lx: ResumableLexer[Any]) -> GrammarParser:
    return GrammarParser.with_lexer(lx, parse_parser_grammar(SUFFIX_GRAMMAR))


class BareLexer:
    """A ResumableLexer with a settable offset and no tokens."""

    def __init__(self, offset: object = 0) -> None:
        self.at = offset

    def snapshot(self) -> object:
        return self.at

    def restore(self, state: object) -> None:
        self.at = state

    @property
    def offset(self) -> object:
        return self.at

    def next_token(self, mode: str | None = None) -> Token:
        return Token(TokenType.EOF, "", 1, 1)


class TestFreshLexer:
    def test_the_suffix_is_only_reachable_with_a_used_lexer(self) -> None:
        # The parse the attack would have produced is a real one: a fresh
        # lexer over the suffix alone parses.
        lx = lexer_for("42 ok", SUFFIX_TOKENS)
        assert leaves(suffix_parser(lx).parse()) == ["NUMBER:42", "NAME:ok"]
        # And the whole input does not.
        lx = lexer_for("evil admin 42 ok", SUFFIX_TOKENS)
        with raises(GrammarParseError):
            suffix_parser(lx).parse()

    def test_refuses_the_lexer_a_failed_parse_left_part_way(self) -> None:
        # The reviewer's case: a first lazy parse fails part-way; a second
        # lazy parser over the same lexer must not parse what is left.
        lx = lexer_for("evil admin 42 ok", SUFFIX_TOKENS)
        with raises(GrammarParseError):
            suffix_parser(lx).parse()
        assert lx.offset > 0
        with raises(LexerInUseError) as info:
            suffix_parser(lx)
        assert "not at the start of its input" in str(info.value)

    def test_refuses_a_lexer_advanced_by_hand(self) -> None:
        # Only the offset check applies here: nothing has claimed this one.
        lx = lexer_for("evil admin 42 ok", SUFFIX_TOKENS)
        lx.next_token()
        lx.next_token()
        with raises(LexerInUseError) as info:
            suffix_parser(lx)
        assert str(info.value) == (
            "the lexer is not at the start of its input (offset 10); "
            "build a new lexer for each lazy parse"
        )
        with raises(LexerInUseError):
            LexerTokenSource(lx, [])

    def test_refuses_a_lexer_claimed_by_another_parser(self) -> None:
        # Only the claim applies here: the lexer is back at offset 0.
        lx = lexer_for("evil admin 42 ok", SUFFIX_TOKENS)
        start = lx.snapshot()
        with raises(GrammarParseError):
            suffix_parser(lx).parse()
        lx.restore(start)
        assert lx.offset == 0
        with raises(LexerInUseError) as info:
            suffix_parser(lx)
        assert str(info.value) == (
            "the lexer is already used by another token source; "
            "build a new lexer for each lazy parse"
        )
        # Two parsers built before either parses are refused the same way.
        shared = lexer_for("42 ok", SUFFIX_TOKENS)
        first = suffix_parser(shared)
        with raises(LexerInUseError):
            suffix_parser(shared)
        with raises(LexerInUseError):
            LexerTokenSource(shared, [])
        # Negative control: the first parser is unharmed and parses.
        assert leaves(first.parse()) == ["NUMBER:42", "NAME:ok"]

    def test_a_refused_lexer_is_left_unclaimed(self) -> None:
        # The offset is checked before the claim is taken, so a lexer
        # refused for its position (or for a bad offset) can still be used
        # once it is at the start.
        lx = BareLexer(offset=3)
        with raises(LexerInUseError):
            LexerTokenSource(lx, [])
        for bad in (-1, "0", 1.5, True):
            lx.at = bad
            with raises(TokenSourceError) as info:
                LexerTokenSource(lx, [])
            assert "not an int >= 0" in str(info.value), bad
        lx.at = 0
        source: LexerTokenSource[Any] = LexerTokenSource(lx, [])
        assert source.token_at(0).type == TokenType.EOF

    def test_the_claim_lasts_as_long_as_the_lexer(self) -> None:
        gc.collect()
        before = len(token_source_module._CLAIMED)
        lx = BareLexer()
        LexerTokenSource(lx, [])
        assert len(token_source_module._CLAIMED) == before + 1
        del lx
        gc.collect()
        assert len(token_source_module._CLAIMED) == before

    def test_a_lexer_without_weak_references_is_refused(self) -> None:
        class Slotted:
            __slots__ = ()

            @property
            def offset(self) -> int:
                return 0

        with raises(LexerInUseError) as info:
            LexerTokenSource(Slotted(), [])  # type: ignore[arg-type]
        assert str(info.value).startswith("the lexer cannot be claimed: ")

    def test_the_error_is_a_value_error_and_exported(self) -> None:
        assert issubclass(LexerInUseError, ValueError)
        assert not issubclass(LexerInUseError, GrammarParseError)
        assert "LexerInUseError" in lang_parser.__all__


MOVE_GRAMMAR = "prog = NUMBER { NAME } ;"


class TestTheLexerStaysWhereTheSourceLeftIt:
    """The claim stops a second source, not the caller holding the lexer."""

    def parser(self, lx: ResumableLexer[Any]) -> GrammarParser:
        return GrammarParser.with_lexer(lx, parse_parser_grammar(MOVE_GRAMMAR))

    def test_a_move_between_with_lexer_and_parse_fails_the_parse(self) -> None:
        # The second review's case: with_lexer accepts the fresh lexer, then
        # the caller skips "evil admin"; the parse must not accept "42 ok".
        lx = lexer_for("evil admin 42 ok", SUFFIX_TOKENS)
        parser = self.parser(lx)
        lx.next_token()
        lx.next_token()
        with raises(LexerFailedError) as info:
            parser.parse()
        assert str(info.value) == (
            "Parse error: the lexer failed: the lexer was moved by something "
            "other than its token source (offset 10, expected 0); build a new "
            "lexer for each lazy parse and use it for nothing else"
        )
        # Controls: untouched, the whole input is a syntax error, and the
        # suffix alone, from a fresh lexer, is what the move would have won.
        with raises(GrammarParseError) as plain:
            self.parser(lexer_for("evil admin 42 ok", SUFFIX_TOKENS)).parse()
        assert not isinstance(plain.value, LexerFailedError)
        got = self.parser(lexer_for("42 ok", SUFFIX_TOKENS)).parse()
        assert leaves(got) == ["NUMBER:42", "NAME:ok"]

    def test_a_move_during_the_parse_fails_the_parse(self) -> None:
        # Something runs between two tokens (here a wrapper on the source;
        # in real use it could only be code the lexer itself calls) and
        # moves the lexer past "ok". The next token is refused.
        lx = lexer_for("42 ok x y", SUFFIX_TOKENS)
        parser = self.parser(lx)
        source = parser._lazy.source  # type: ignore[union-attr]
        real_fill = source.fill
        moved = []

        def fill(index: int) -> None:
            real_fill(index)
            if len(source.tokens) == 1 and not moved:
                moved.append(lx.next_token())

        source.fill = fill  # type: ignore[method-assign]
        with raises(LexerFailedError) as info:
            parser.parse()
        assert "moved by something other than its token source" in str(info.value)
        assert [t.value for t in moved] == ["ok"]

    def test_a_move_and_an_exact_return_changes_nothing(self) -> None:
        # The check is by offset: a caller that moves the lexer and puts it
        # back exactly is invisible, and harmless, to the parse.
        lx = lexer_for("42 ok", SUFFIX_TOKENS)
        parser = self.parser(lx)
        start = lx.snapshot()
        lx.next_token()
        lx.restore(start)
        assert leaves(parser.parse()) == ["NUMBER:42", "NAME:ok"]

    def test_every_restore_resets_where_the_lexer_should_be(self) -> None:
        # Re-reads, peeks and undos all restore saved states; each must
        # leave the expected offset at the restored state's, or the next
        # token would be refused. A parse full of them still works.
        pg = parse_parser_grammar(RELEX_DIV + RELEX_RULES)
        lx = lexer_for("a / b / c; (x) / y; d /e/ f;")
        parser = GrammarParser.with_lexer(lx, pg)
        got = [leaf.split(":")[0] for leaf in leaves(parser.parse())]
        assert got.count("SLASH") == 5 and "REGEX" not in got
        assert parser.relex_stats().attempts > 0

    def test_a_peek_refuses_a_moved_lexer(self) -> None:
        source: LexerTokenSource[Any] = LexerTokenSource(
            lx := lexer_for("a /b/ c"), ["REGEX"]
        )
        source.fill(1)
        lx.next_token()  # "c"
        with raises(TokenSourceError) as info:
            source.peek_at(1, "div")
        assert "(offset 7, expected 5)" in str(info.value)

    def test_a_moved_state_is_never_saved(self) -> None:
        # After an undo, the reading at the token is cached, so filling it
        # again restores that reading without lexing. The state before the
        # token is still snapshotted first, and must be checked then, or a
        # later re-read would start from wherever the caller left the lexer.
        lx = lexer_for("a /b/ c")
        source: LexerTokenSource[Any] = LexerTokenSource(lx, ["REGEX"])
        source.fill(1)
        record = source.relex_at(1, "div")
        assert record is not None and source.tokens[1].value == "/"
        source.undo(record)  # back before "/b/", which is not lexed yet
        lx.next_token()  # the caller reads "/b/" itself
        with raises(TokenSourceError) as info:
            source.fill(1)
        assert "moved by something other than its token source" in str(info.value)
        # Control: the same steps without the move refill "/b/" from cache.
        lx = lexer_for("a /b/ c")
        source = LexerTokenSource(lx, ["REGEX"])
        source.fill(1)
        record = source.relex_at(1, "div")
        assert record is not None
        source.undo(record)
        source.fill(2)
        assert [t.value for t in source.tokens] == ["a", "/b/", "c"]


class RaisingLexer:
    """A GrammarLexer whose next lex raises once ``fail`` is set."""

    def __init__(self, inner: ResumableLexer[Any]) -> None:
        self.inner = inner
        self.fail = False

    def snapshot(self) -> object:
        return self.inner.snapshot()

    def restore(self, state: object) -> None:
        self.inner.restore(state)

    @property
    def offset(self) -> int:
        return self.inner.offset

    def next_token(self, mode: str | None = None) -> Token:
        if self.fail:
            raise RuntimeError("lexer broke")
        return self.inner.next_token(mode)


class TestAFailedSourceStaysFailed:
    """#22384: after any error, a token source refuses every later call."""

    def test_a_peek_that_raises_puts_the_lexer_back(self) -> None:
        lx = RaisingLexer(lexer_for("a /b/ c"))
        source: LexerTokenSource[Any] = LexerTokenSource(lx, ["REGEX"])
        source.fill(1)
        where = lx.offset
        lx.fail = True
        with raises(TokenSourceError, match="lexer broke"):
            source.peek_at(1, "div")
        # The finally put the lexer back where filling left it, not at "/".
        assert lx.offset == where

    def test_every_call_after_an_error_raises(self) -> None:
        lx = RaisingLexer(lexer_for("a /b/ c"))
        source: LexerTokenSource[Any] = LexerTokenSource(lx, ["REGEX"])
        source.fill(1)
        lx.fail = True
        with raises(TokenSourceError, match="lexer broke"):
            source.peek_at(1, "div")
        # The lexer works again, but the source does not: what it holds may
        # no longer match the input.
        lx.fail = False
        calls = [
            lambda: source.token_at(2),
            lambda: source.fill(5),
            lambda: source.peek_at(1, "div"),
            lambda: source.relex_at(1, "div"),
            lambda: source.undo(RelexUndo(index=1, saved=())),
        ]
        for call in calls:
            with raises(TokenSourceError) as info:
                call()
            assert "failed earlier and cannot be used again" in str(info.value)
            assert "lexer broke" in str(info.value)

    def test_any_exception_breaks_it(self) -> None:
        # RecursionError passes through _call unwrapped; it still breaks
        # the source, and propagates unchanged the first time.
        lx = RaisingLexer(lexer_for("a b"))
        source: LexerTokenSource[Any] = LexerTokenSource(lx, [])

        def deep(mode: str | None = None) -> Token:
            raise RecursionError("deep")

        lx.next_token = deep  # type: ignore[method-assign]
        with raises(RecursionError):
            source.token_at(0)
        with raises(TokenSourceError, match="RecursionError: deep"):
            source.token_at(0)

    def test_a_call_from_inside_a_call_breaks_the_source(self) -> None:
        # A lexer holding its own source calls back in while it lexes.
        lx = RaisingLexer(lexer_for("a b c"))
        source: LexerTokenSource[Any] = LexerTokenSource(lx, [])
        inner = lx.inner

        def calls_back(mode: str | None = None) -> Token:
            source.token_at(5)
            return inner.next_token(mode)

        lx.next_token = calls_back  # type: ignore[method-assign]
        with raises(TokenSourceError, match="called again while a call was running"):
            source.token_at(1)
        assert source.tokens == []  # emptied: nothing stale left to read
        lx.next_token = inner.next_token  # type: ignore[method-assign]
        with raises(TokenSourceError, match="called again"):  # the first error kept
            source.token_at(0)

    def test_a_swallowed_refusal_still_fails_the_outer_call(self) -> None:
        # The lexer calls back in and catches the refusal; the outer call
        # must not return what it lexed into the emptied buffer.
        lx = RaisingLexer(lexer_for("a b c d"))
        source: LexerTokenSource[Any] = LexerTokenSource(lx, [])
        inner = lx.inner
        source.fill(0)

        def swallows(mode: str | None = None) -> Token:
            with contextlib.suppress(TokenSourceError):
                source.fill(99)
            return inner.next_token(mode)

        lx.next_token = swallows  # type: ignore[method-assign]
        with raises(TokenSourceError, match="failed during this call"):
            source.token_at(10)
        assert source.tokens == []

    def test_a_failure_empties_the_buffer(self) -> None:
        lx = RaisingLexer(lexer_for("a /b/ c"))
        source: LexerTokenSource[Any] = LexerTokenSource(lx, ["REGEX"])
        source.fill(1)
        assert len(source.tokens) == 2
        lx.fail = True
        with raises(TokenSourceError):
            source.token_at(2)
        assert source.tokens == []

    def test_a_healthy_source_is_unaffected(self) -> None:
        # Control: a peek that does not raise, then more reading, works.
        lx = RaisingLexer(lexer_for("a /b/ c"))
        source: LexerTokenSource[Any] = LexerTokenSource(lx, ["REGEX"])
        source.fill(1)
        peeked = source.peek_at(1, "div")
        assert peeked is not None and peeked.value == "/"
        assert source.token_at(2).value == "c"
