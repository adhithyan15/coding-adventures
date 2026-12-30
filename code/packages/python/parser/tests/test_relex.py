"""F12 phase 2: a GrammarParser fed by a lexer, re-reading on mismatch.
====================================================================

``GrammarParser.with_lexer`` pulls tokens from a lexer as it parses. When
the grammar expects a token the lexer did not produce, and a relex rule
says ``T from U in mode M``, the parser reads that token again in mode M.

The tests follow the Go port's ``relex_test.go`` (itself following the
TypeScript and Rust ports), so the ports agree case by case. Each property
has a negative control: the same input without the rule, or from a token
list, fails, so no test passes merely because nothing was re-read. Sizes
are smaller than Go's, because the Python interpreter is slower; the
counters the tests assert on (attempts, work) are deterministic.
"""

from __future__ import annotations

import time
from typing import Any

import lexer
from _harness import raises
from _relex_support import (
    ORACLE_RELEX,
    RELEX_DIV,
    RELEX_RULES,
    RELEX_TOKENS,
    CharLexer,
    char_parse,
    lazy_parser,
    leaves,
    lexer_for,
    outcome,
    parse_lazily,
    rule,
)
from grammar_tools import (
    Alternation,
    ParserGrammar,
    RelexRule,
    RuleReference,
    SeparatedRepetition,
    Sequence,
    parse_parser_grammar,
    parse_token_grammar,
)
from lexer import GrammarLexer, Token, TokenType

import lang_parser
from lang_parser import (
    GrammarParseError,
    GrammarParser,
    InputDoesNotLexError,
    LazyParserReusedError,
    LazyPreParseHooksError,
    LexerFailedError,
    RelexBudgetError,
    RelexLimitError,
    RelexStats,
)
from lang_parser import relex as relex_module
from lang_parser.grammar_parser import ASTNode
from lang_parser.relex import (
    RELEX_CAP_BASE,
    RELEX_CAP_FACTOR,
    LazyState,
)
from lang_parser.token_source import (
    LEX_ERROR_TYPE_NAME,
    LexerTokenSource,
    RelexUndo,
    TokenSourceError,
    token_has_type,
)

SLASHES = ["NAME:a", "SLASH:/", "NAME:b", "SLASH:/", "NAME:c", "SEMI:;"]


def tok(name: str) -> RuleReference:
    return RuleReference(name=name, is_token=True)


def ref(name: str) -> RuleReference:
    return RuleReference(name=name, is_token=False)


def alternatives_grammar(n: int) -> str:
    names = [f"r{i}" for i in range(n)]
    rules = "".join(f"{name} = SLASH NUMBER ;\n" for name in names)
    return RELEX_DIV + "program = " + " | ".join(names) + " | REGEX ;\n" + rules


class CountingLexer(GrammarLexer):
    """A GrammarLexer that counts next_token calls, in total and by mode."""

    def __init__(self, source: str, tokens: str = RELEX_TOKENS) -> None:
        super().__init__(source, parse_token_grammar(tokens))
        self.calls = 0
        self.by_mode: dict[str | None, int] = {}

    def next_token(self, mode: str | None = None) -> Token:
        self.calls += 1
        self.by_mode[mode] = self.by_mode.get(mode, 0) + 1
        return super().next_token(mode)


# ---------------------------------------------------------------------------
# Relex on mismatch
# ---------------------------------------------------------------------------


class TestRelexOnMismatch:
    def test_re_reads_a_regex_guess_as_division(self) -> None:
        parser = lazy_parser("a / b / c;", RELEX_DIV + RELEX_RULES)
        assert leaves(parser.parse()) == SLASHES
        assert parser.relex_stats().attempts == 1

    def test_keeps_the_regex_where_the_grammar_wants_one(self) -> None:
        got = leaves(parse_lazily("/re/; a / b;", RELEX_DIV + RELEX_RULES))
        assert got == [
            "REGEX:/re/",
            "SEMI:;",
            "NAME:a",
            "SLASH:/",
            "NAME:b",
            "SEMI:;",
        ]

    def test_negative_control_without_the_rule(self) -> None:
        with raises(GrammarParseError):
            parse_lazily("a / b / c;", RELEX_RULES)

    def test_negative_control_from_a_token_list(self) -> None:
        # The rule is there, but a token list cannot be re-read.
        tokens = lexer_for("a / b / c;").tokenize()
        parser = GrammarParser(tokens, parse_parser_grammar(RELEX_DIV + RELEX_RULES))
        with raises(GrammarParseError):
            parser.parse()
        assert parser.relex_stats() == RelexStats()

    def test_parses_like_the_token_list_when_nothing_needs_re_reading(self) -> None:
        pg = parse_parser_grammar(RELEX_RULES)
        for source in ["a;", "(a);", "/re/; 1;", "(a) /re/;", "a b", "", "a;;", "(a"]:
            tokens = lexer_for(source).tokenize()
            want = outcome(lambda t=tokens: GrammarParser(t, pg).parse())
            got = outcome(lambda s=source: parse_lazily(s, pg))
            assert got == want, (source, got, want)

    def test_drives_any_resumable_lexer(self) -> None:
        # The char lexer of the oracle tests is not a GrammarLexer at all.
        pg = "relex:\n  A from AB in mode m\nprogram = A B ;"
        parser = GrammarParser.with_lexer(CharLexer("ab"), parse_parser_grammar(pg))
        assert leaves(parser.parse()) == ["A:a", "B:b"]

    def test_a_rule_whose_target_is_never_expected_is_inert(self) -> None:
        pg = parse_parser_grammar(RELEX_RULES)
        pg.relex = [RelexRule("UNUSED", ("NAME",), "div", 1)]
        assert leaves(parse_lazily("a;", pg)) == ["NAME:a", "SEMI:;"]


# ---------------------------------------------------------------------------
# The parser object
# ---------------------------------------------------------------------------


class TestLazyParserObject:
    def test_refuses_pre_parse_hooks(self) -> None:
        parser = lazy_parser("a;", RELEX_DIV + RELEX_RULES)
        parser.add_pre_parse(lambda tokens: tokens)
        with raises(LazyPreParseHooksError) as info:
            parser.parse()
        assert "pre-parse hooks need the whole token list" in str(info.value)

    def test_is_single_use(self) -> None:
        parser = lazy_parser("a;", RELEX_DIV + RELEX_RULES)
        parser.parse()
        with raises(LazyParserReusedError) as info:
            parser.parse()
        assert "this parser already ran" in str(info.value)
        # A token-list parser reports zero stats.
        assert GrammarParser([], parse_parser_grammar(RELEX_RULES)).relex_stats() == (
            RelexStats()
        )

    def test_runs_post_parse_hooks(self) -> None:
        parser = lazy_parser("a / b;", RELEX_DIV + RELEX_RULES)

        def hook(node: ASTNode) -> ASTNode:
            node.rule_name = "hooked"
            return node

        parser.add_post_parse(hook)
        assert parser.parse().rule_name == "hooked"

    def test_an_undefined_rule_fails_like_the_list_path(self) -> None:
        pg = parse_parser_grammar("program = NAME | missing ;")
        want = outcome(lambda: GrammarParser(lexer_for("1").tokenize(), pg).parse())
        assert outcome(lambda: parse_lazily("1", pg)) == want
        assert want.startswith("error")

    def test_a_grammar_with_no_rules(self) -> None:
        with raises(GrammarParseError) as info:
            GrammarParser.with_lexer(lexer_for("a"), ParserGrammar()).parse()
        assert "Grammar has no rules" in str(info.value)

    def test_refuses_malformed_hand_built_rules(self) -> None:
        bad: list[Any] = [
            RelexRule("", ("REGEX",), "div", 1),
            RelexRule("SLASH", (), "div", 1),
            RelexRule("SLASH", ("REGEX",), "", 1),
            RelexRule("EOF", ("REGEX",), "div", 1),
            RelexRule("SLASH", (LEX_ERROR_TYPE_NAME,), "div", 1),
            RelexRule("SLASH", ("",), "div", 1),
            RelexRule("SLASH", ("SLASH",), "div", 1),
            RelexRule("SLASH", "REGEX", "div", 1),  # type: ignore[arg-type]
            RelexRule("SLASH", ("REGEX",), 5, 1),  # type: ignore[arg-type]
            RelexRule(7, ("REGEX",), "div", 1),  # type: ignore[arg-type]
            object(),
        ]
        for r in bad:
            pg = parse_parser_grammar(RELEX_RULES)
            pg.relex = [r]
            with raises(ValueError) as info:
                GrammarParser.with_lexer(lexer_for("a;"), pg)
            assert "malformed relex rule" in str(info.value), r
        # Control: well-formed rules are accepted, a list for sources too.
        pg = parse_parser_grammar(RELEX_RULES)
        pg.relex = [
            RelexRule("SLASH", ("REGEX",), "div", 1),
            RelexRule("UNUSED", ["NAME"], "div", 2),  # type: ignore[arg-type]
        ]
        GrammarParser.with_lexer(lexer_for("a;"), pg)

    def test_reports_lexer_failures(self) -> None:
        # An unknown mode is the lexer's own refusal.
        pg = "relex:\n  SLASH from REGEX in mode nope\nprogram = NAME SLASH NAME ;"
        with raises(LexerFailedError) as info:
            parse_lazily("a /b/", pg)
        assert str(info.value).startswith("Parse error: the lexer failed: ")
        assert "nope" in str(info.value)

    def test_the_refusal_messages(self) -> None:
        assert str(RelexLimitError("68 attempts")) == (
            "Parse error: re-lex limit exceeded; the input is too ambiguous "
            "to parse (68 attempts)"
        )
        assert str(RelexBudgetError("9 > 8")).endswith("(9 > 8)")
        assert str(LexerFailedError("boom")) == "Parse error: the lexer failed: boom"
        assert str(InputDoesNotLexError()) == (
            "Parse error: the input does not lex to its end"
        )
        assert RelexLimitError().detail is None
        # Every refusal is a GrammarParseError, so existing handlers see it.
        for cls in (
            RelexLimitError,
            RelexBudgetError,
            LexerFailedError,
            LazyParserReusedError,
            LazyPreParseHooksError,
            InputDoesNotLexError,
        ):
            assert issubclass(cls, GrammarParseError)

    def test_exports(self) -> None:
        for name in (
            "RelexStats",
            "ResumableLexer",
            "LexerTokenSource",
            "RELEX_CAP_FACTOR",
            "RELEX_WORK_BASE",
        ):
            assert name in lang_parser.__all__, name
        assert lang_parser.LEX_ERROR_TYPE_NAME == lexer.LEX_ERROR_TYPE_NAME


# ---------------------------------------------------------------------------
# Undo on backtrack
# ---------------------------------------------------------------------------


class TestUndo:
    def test_restores_the_original_tokens_for_the_next_alternative(self) -> None:
        # Alternative 1 re-reads `/b/` as SLASH NAME SLASH, then fails at
        # `;`. Alternative 2 needs the original REGEX.
        pg = RELEX_DIV + "program = NAME SLASH NAME SLASH NAME SEMI | NAME REGEX SEMI ;"
        assert leaves(parse_lazily("a /b/ ;", pg)) == ["NAME:a", "REGEX:/b/", "SEMI:;"]

    def test_undoes_re_reads_inside_a_lookahead(self) -> None:
        pg = RELEX_DIV + "program = NAME & ( SLASH NAME ) REGEX SEMI ;"
        assert leaves(parse_lazily("a /b/ ;", pg)) == ["NAME:a", "REGEX:/b/", "SEMI:;"]

    def test_undoes_re_reads_inside_a_negative_lookahead(self) -> None:
        pg = RELEX_DIV + "program = NAME ! ( SLASH NUMBER ) REGEX SEMI ;"
        assert leaves(parse_lazily("a /b/ ;", pg)) == ["NAME:a", "REGEX:/b/", "SEMI:;"]

    def test_a_negative_lookahead_fails_where_a_re_read_would_fit(self) -> None:
        # The documented lookahead caveat: `!(X)` fails when the token COULD
        # be re-read as X.
        pg = RELEX_DIV + "program = NAME ! ( SLASH NAME ) REGEX SEMI ;"
        with raises(GrammarParseError):
            parse_lazily("a /b/ ;", pg)

    def test_keeps_a_left_recursive_rules_tokens_consistent(self) -> None:
        # `e` grows `e SLASH NUMBER`; the last growth attempt re-reads `/x/`
        # and then fails, so its re-read is undone before the result is kept.
        pg = RELEX_DIV + "program = e REGEX SEMI ;\ne = e SLASH NUMBER | NAME ;"
        assert leaves(parse_lazily("a / 1 /x/ ;", pg)) == [
            "NAME:a",
            "SLASH:/",
            "NUMBER:1",
            "REGEX:/x/",
            "SEMI:;",
        ]

    def test_undoes_a_growth_attempt_that_matches_without_growing(self) -> None:
        # The growth attempt takes the first alternative, which re-reads
        # `/x/` as SLASH and MATCHES, but ends where the seed ended. Its
        # re-read must still be undone, or `program` would find NAME x where
        # the seed left SEMI.
        parser = lazy_parser(
            "a /x/ ;",
            RELEX_DIV + "program = e SEMI ;\ne = & e NAME SLASH | NAME REGEX ;",
        )
        assert leaves(parser.parse()) == ["NAME:a", "REGEX:/x/", "SEMI:;"]
        assert parser.relex_stats().attempts == 1

    def test_undoes_a_separators_re_read_when_no_element_follows(self) -> None:
        # `.grammar` text cannot spell `{ x // sep }`, so build the rule.
        # On `a /1/;` the separator re-reads `/1/` as SLASH, then NUMBER is
        # no NAME; `rest` must see the original REGEX.
        pg = ParserGrammar(
            rules=[
                rule("program", Sequence(elements=[ref("list"), ref("rest")])),
                rule(
                    "list",
                    SeparatedRepetition(
                        element=tok("NAME"),
                        separator=tok("SLASH"),
                        at_least_one=True,
                    ),
                ),
                rule(
                    "rest",
                    Alternation(
                        choices=[
                            Sequence(elements=[tok("REGEX"), tok("SEMI")]),
                            Sequence(
                                elements=[
                                    tok("SLASH"),
                                    tok("NUMBER"),
                                    tok("SLASH"),
                                    tok("SEMI"),
                                ]
                            ),
                        ]
                    ),
                ),
            ],
            relex=[RelexRule("SLASH", ("REGEX",), "div", 1)],
        )
        from_list = leaves(GrammarParser(lexer_for("a /1/;").tokenize(), pg).parse())
        assert from_list == ["NAME:a", "REGEX:/1/", "SEMI:;"]
        assert leaves(parse_lazily("a /1/;", pg)) == from_list

    def test_a_separated_repetition_that_re_reads_its_separator(self) -> None:
        pg = ParserGrammar(
            rules=[
                rule(
                    "list",
                    SeparatedRepetition(
                        element=tok("NAME"),
                        separator=tok("SLASH"),
                        at_least_one=False,
                    ),
                )
            ],
            relex=[RelexRule("SLASH", ("REGEX",), "div", 1)],
        )
        assert leaves(parse_lazily("a / b / c", pg)) == [
            "NAME:a",
            "SLASH:/",
            "NAME:b",
            "SLASH:/",
            "NAME:c",
        ]
        assert leaves(parse_lazily("", pg)) == []
        assert outcome(lambda: parse_lazily("1", pg)).startswith("error:")
        pg.rules[0] = rule(
            "list",
            SeparatedRepetition(
                element=tok("NAME"),
                separator=tok("SLASH"),
                at_least_one=True,
            ),
        )
        assert outcome(lambda: parse_lazily("1", pg)).startswith("error:")
        assert leaves(parse_lazily("a", pg)) == ["NAME:a"]

    def test_one_or_more_with_re_reads(self) -> None:
        pg = RELEX_DIV + "program = { NAME SLASH }+ NAME ;"
        assert leaves(parse_lazily("a / b / c", pg)) == [
            "NAME:a",
            "SLASH:/",
            "NAME:b",
            "SLASH:/",
            "NAME:c",
        ]
        with raises(GrammarParseError):
            parse_lazily("1", pg)


# ---------------------------------------------------------------------------
# Memo invalidation
# ---------------------------------------------------------------------------


class TestMemoInvalidation:
    def test_does_not_reuse_a_result_computed_from_replaced_tokens(self) -> None:
        # Alternative 1 memoizes `w` at token 2 as NAME c. Alternative 2
        # re-reads token 1, which makes token 2 NAME b. A stale entry would
        # put `c` there.
        pg = (
            RELEX_DIV
            + "program = NAME REGEX w NUMBER | NAME SLASH w SLASH w ;\nw = NAME ;"
        )
        assert leaves(parse_lazily("a /b/ c", pg)) == [
            "NAME:a",
            "SLASH:/",
            "NAME:b",
            "SLASH:/",
            "NAME:c",
        ]

    def test_does_not_reuse_a_stale_result_of_another_shape(self) -> None:
        pg = (
            RELEX_DIV
            + "program = NAME REGEX w NUMBER | NAME SLASH w ;\n"
            + "w = NAME SLASH NAME | NAME ;"
        )
        assert leaves(parse_lazily("a /b/ c", pg)) == [
            "NAME:a",
            "SLASH:/",
            "NAME:b",
            "SLASH:/",
            "NAME:c",
        ]

    def test_puts_back_what_an_undone_re_read_made_stale(self) -> None:
        # Each alternative re-reads token 0 and fails. Its failure, memoized
        # for the original tokens, survives the next alternative's re-read
        # and undo. The div reading of token 0 is lexed once: every later
        # peek and commit reuses the cached reading.
        lx = CountingLexer("/b/")
        parser = GrammarParser.with_lexer(
            lx, parse_parser_grammar(alternatives_grammar(30))
        )
        assert leaves(parser.parse()) == ["REGEX:/b/"]
        assert parser.relex_stats().attempts == 30
        assert lx.by_mode.get("div") == 1

    def test_restores_a_stashed_entry_over_a_newer_one(self) -> None:
        pg = (
            RELEX_DIV
            + "program = NAME REGEX & ( w ) NUMBER | NAME SLASH w SLASH NUMBER"
            + " | NAME REGEX w ;\nw = NAME ;"
        )
        parser = lazy_parser("a /b/ c", pg)
        assert leaves(parser.parse()) == ["NAME:a", "REGEX:/b/", "NAME:c"]
        # Two, where the Go port has one: this engine runs a growth attempt
        # after every successful rule (any rule may be left-recursive), and
        # the second alternative's SLASH is a token, not a memoized rule, so
        # the growth attempt tries it again.
        assert parser.relex_stats().attempts == 2

    def test_a_stash_put_back_saves_the_growth_loop_from_repeating(self) -> None:
        # `program` grows after its seed, running the body again. Each r_i
        # failed (after a re-read of token 0, undone) in the seed; those
        # failures must be put back on undo, so the growth attempt finds
        # them in the memo. Without the put-back: 40 attempts, not 20.
        names = [f"r{i}" for i in range(20)]
        rules = "".join(f"{n} = SLASH NUMBER ;\n" for n in names)
        pg = (
            RELEX_DIV
            + "program = program SEMI | "
            + " | ".join(names)
            + " | REGEX ;\n"
            + rules
        )
        parser = lazy_parser("/b/", pg)
        assert leaves(parser.parse()) == ["REGEX:/b/"]
        assert parser.relex_stats().attempts == 20

    def test_conservative_memo_agrees(self) -> None:
        pg = (
            RELEX_DIV
            + "program = NAME REGEX w NUMBER | NAME SLASH w SLASH w ;\nw = NAME ;"
        )
        parser = lazy_parser("a /b/ c", pg)
        parser._relex_conservative_memo = True
        assert leaves(parser.parse()) == [
            "NAME:a",
            "SLASH:/",
            "NAME:b",
            "SLASH:/",
            "NAME:c",
        ]

    def test_put_back_keeps_one_entry_per_key(self) -> None:
        source: LexerTokenSource[Any] = LexerTokenSource(CharLexer(""), [])
        lz = LazyState(source, {}, 1)
        memo: dict[Any, Any] = {("w", 0): ("newer", 1), ("v", 0): ("other", 1)}
        lz.file(("w", 0), 0)
        lz.file(("v", 0), 0)
        lz.put_back((("w", 0), ("older", 2), 4), memo)
        assert memo[("w", 0)] == ("older", 2)
        assert lz.state[("w", 0)] == 4
        # The stale bucket reference to w at 0 is skipped by the next take.
        taken, work = lz.take_from(0, memo)
        assert sorted(k for k, _, _ in taken) == [("v", 0), ("w", 0)]
        assert memo == {}
        assert work == 5 + 3  # five buckets, three references

    def test_wipe_keeps_entries_still_being_computed(self) -> None:
        source: LexerTokenSource[Any] = LexerTokenSource(CharLexer(""), [])
        lz = LazyState(source, {}, 1)
        memo: dict[Any, Any] = {("a", 0): (None, 0), ("b", 0): ([], 0)}
        lz.file(("b", 0), 0)
        lz.wipe(memo)
        assert memo == {("a", 0): (None, 0)}
        assert lz.state == {} and lz.buckets == []


# ---------------------------------------------------------------------------
# Deferred lexing errors
# ---------------------------------------------------------------------------


class TestLexErrors:
    def test_never_matches_a_lex_error_by_type_or_literal(self) -> None:
        for g in [
            'program = NAME "@" NAME ;',
            "program = NAME LEX_ERROR NAME ;",
            "program = NAME ;",
            "program = NAME [ NAME ] ;",
        ]:
            with raises(GrammarParseError):
                parse_lazily("a @ b", g)
        # Control: a prefix that ends before the bad text parses.
        parse_lazily("a", "program = NAME ;")

    def test_the_parse_stops_at_the_lex_error_itself(self) -> None:
        # The refusal is the first line of defence: the parse fails AT the
        # LEX_ERROR with the usual "Expected ..." error, naming the bad
        # text, before the end-of-stream check (the second line) is reached.
        # A literal or reference that took the LEX_ERROR would instead fail
        # later, at that check.
        for g in ['program = { NAME "@" } ;', "program = { NAME LEX_ERROR } ;"]:
            with raises(GrammarParseError) as info:
                parse_lazily("a @", g)
            assert not isinstance(info.value, InputDoesNotLexError), g
            assert "Expected" in str(info.value), (g, str(info.value))
            assert info.value.token is not None and info.value.token.value == "@"

    def test_the_stopped_eof_is_never_a_successful_end(self) -> None:
        grammars = [
            "program = { NAME } ;",
            "program = NAME EOF ;",
            "program = NAME ! NAME ;",
        ]
        for g in grammars:
            with raises(GrammarParseError):
                parse_lazily("a @", g)
        for g in grammars:
            parse_lazily("a", g)

    def test_the_end_check_refuses_a_stream_that_did_not_end_at_eof(self) -> None:
        # The second, independent check, reached by a lexer that returns
        # EOF-less streams: a NAME, then a "LEX_ERROR" whose type is the
        # enum EOF in name only is still not "EOF".
        class Truncated(CharLexer):
            def next_token(self, mode: str | None = None) -> Token:
                return Token(LEX_ERROR_TYPE_NAME, "", 1, 1)  # type: ignore[arg-type]

        parser = GrammarParser.with_lexer(
            Truncated(""), parse_parser_grammar("program = { NAME } ;")
        )
        with raises(GrammarParseError) as info:
            parser.parse()
        # The ordinary end check reports the LEX_ERROR first.
        assert "Unexpected token" in str(info.value)

        # Reach InputDoesNotLexError itself by forcing the cursor past the
        # end: a stream of one LEX_ERROR, and a grammar that matches nothing.
        parser = GrammarParser.with_lexer(
            Truncated(""), parse_parser_grammar("program = [ NAME ] ;")
        )
        parser._lazy.source.fill(0)  # type: ignore[union-attr]
        parser._pos = 1
        original = parser._parse_rule

        def at_end(name: str) -> ASTNode:
            node = original(name)
            parser._pos = 1
            return node

        parser._parse_rule = at_end  # type: ignore[method-assign]
        with raises(InputDoesNotLexError):
            parser.parse()

    def test_recovers_from_text_that_only_lexes_under_the_right_reading(self) -> None:
        tokens = r"""NAME = /[a-z]+/
REGEX = /\/[^\/\n]+\//
SLASH = /\//
STRING = /'[^'\n]*'/
skip:
  WS = /[ \t]+/
group div:
  SLASH = /\//
"""
        # First guess: NAME a, REGEX "/'/", then `b '` cannot close a
        # STRING: LEX_ERROR. Re-read as division: SLASH, STRING "'/ b '".
        got = leaves(
            parse_lazily(
                "a /'/ b '", RELEX_DIV + "program = NAME SLASH STRING ;", tokens
            )
        )
        assert got[:2] == ["NAME:a", "SLASH:/"] and got[2].startswith("STRING:")
        with raises(GrammarParseError):
            parse_lazily("a /'/ b '", "program = NAME SLASH STRING ;", tokens)


# ---------------------------------------------------------------------------
# The cap and the budget
# ---------------------------------------------------------------------------


class TestLimits:
    def test_cap_fails_closed_past_four_times_relexable_plus_64(self) -> None:
        assert RELEX_CAP_FACTOR * 1 + RELEX_CAP_BASE == 68
        with raises(RelexLimitError) as info:
            parse_lazily("/b/", alternatives_grammar(80))
        assert str(info.value) == (
            "Parse error: re-lex limit exceeded; the input is too ambiguous "
            "to parse (68 attempts)"
        )
        # Negative control: 60 alternatives stay under the cap and parse.
        assert leaves(parse_lazily("/b/", alternatives_grammar(60))) == ["REGEX:/b/"]
        # Exactly at the cap: 68 attempts are allowed, the 69th refused.
        parser = lazy_parser("/b/", alternatives_grammar(68))
        assert leaves(parser.parse()) == ["REGEX:/b/"]
        assert parser.relex_stats().attempts == 68
        with raises(RelexLimitError):
            parse_lazily("/b/", alternatives_grammar(69))

    def test_stays_linear_with_one_correction_per_statement(self) -> None:
        tokens = RELEX_TOKENS.replace("  WS = /[ \\t]+/", "  WS = /[ \\t\\n]+/")

        def run(n: int) -> tuple[RelexStats, float]:
            parser = lazy_parser("a / b / c;\n" * n, RELEX_DIV + RELEX_RULES, tokens)
            start = time.perf_counter()
            got = leaves(parser.parse())
            elapsed = time.perf_counter() - start
            assert got.count("SLASH:/") == 2 * n
            return parser.relex_stats(), elapsed

        run(50)
        small, small_time = run(150)
        large, large_time = run(1200)
        assert small.attempts * 8 == large.attempts
        assert large.work <= small.work * 9, (small, large)
        assert large.work <= large.budget
        # Quadratic would be about 64x; allow a loaded machine much noise.
        assert large_time <= 24 * small_time or large_time <= 2.0

    def test_charges_undo_and_the_re_lexing_after_it(self) -> None:
        # One accepted re-read per level; unwinding undoes them one by one,
        # and at each level the fallback re-lexes the whole tail again.
        tokens = (
            "QA = /q/\nNAME = /[a-z]+/\nBANG = /!/\n"
            "skip:\n  WS = /[ \\t]+/\ngroup m:\n  QB = /q/\n"
        )
        pg = (
            "relex:\n  QB from QA in mode m\nprogram = level ;\n"
            "level = QB level | alt ;\nalt = rest BANG ;\nrest = item { item } ;\n"
            "item = NAME | QA ;\n"
        )
        parser = lazy_parser("q " * 120 + "z " * 9000, pg, tokens)
        start = time.perf_counter()
        with raises(RelexBudgetError) as info:
            parser.parse()
        assert (
            "re-lex work budget exceeded; the input is too ambiguous to parse ("
            in str(info.value)
        )
        stats = parser.relex_stats()
        assert stats.work > stats.budget
        assert time.perf_counter() - start < 60
        # Negative control: a short tail stays inside the budget and fails
        # for want of a BANG.
        with raises(GrammarParseError) as info:
            parse_lazily("q " * 5 + "z z", pg, tokens)
        assert not isinstance(info.value, RelexBudgetError)
        assert "Expected" in str(info.value)

    def test_every_element_match_is_charged(self) -> None:
        # After the first re-read (AB as A, then B), `item` tries k failing
        # alternatives at every token before X matches. Nothing is lexed
        # twice and the memo holds `item` once per position, so only the
        # per-element charge sees the alternatives: 20 more alternatives
        # must cost at least 20 units per item.
        def work(k: int) -> int:
            alts = " | ".join(["V V"] * k)
            pg = ORACLE_RELEX + f"program = A B {{ item }} ;\nitem = {alts} | X ;"
            ast, stats, err = char_parse(pg, "ab" + "x" * 200)
            assert err is None and ast is not None, err
            assert len(leaves(ast)) == 202 and stats.attempts == 1
            return stats.work

        assert work(21) - work(1) >= 20 * 200

    def test_charges_skipped_newlines(self) -> None:
        tokens = (
            "X = /x/\nSEMI = /;/\nSTOP = /!/\nNEWLINE = /\\n/\ngroup q:\n  Q = /x/\n"
        )
        pg = (
            'relex:\n  Q from X in mode q\nfile = Q e ;\ne = "x" STOP | e ";" | "x" ;\n'
        )
        with raises(RelexBudgetError):
            parse_lazily("xx" + "\n" * 2000 + ";" * 2000, pg, tokens)
        got = leaves(parse_lazily("xx" + "\n" * 5 + ";" * 5, pg, tokens))
        assert sum(1 for x in got if x.endswith(":;")) == 5

    def test_tries_a_reading_without_moving_the_overrides_after_it(self) -> None:
        tokens = (
            "X = /x/\nSEMI = /;/\nSTOP = /!/\nY = /y/\n"
            "group q:\n  Q = /x/\ngroup r:\n  R = /x/\n"
        )
        pg = (
            "relex:\n  Q from X in mode q\n  Y from Q in mode r\nfile = e ;\n"
            'e = walk STOP | e SEMI | qs ;\nqs = Q { Q } ;\nwalk = { Y | "x" } ;\n'
        )

        def run(n: int) -> RelexStats:
            parser = lazy_parser("x" * n + ";", pg, tokens)
            got = leaves(parser.parse())
            assert sum(1 for x in got if x.startswith("Q:")) == n
            return parser.relex_stats()

        small, large = run(200), run(800)
        assert large.work / small.work < 4.5, (small, large)

    def test_does_not_redo_the_lexers_work_at_a_position_it_keeps_trying(self) -> None:
        k = 600
        trivia = (
            "X = /x/\nSTOP = /!/\nY = /y/\nskip:\n  WS = /[ ]+/\n"
            "group q:\n  Q = /x/\ngroup r:\n  R = /x/\n"
        )
        pg = (
            "relex:\n  Q from X in mode q\n  Y from X in mode r\nfile = Q e ;\n"
            'e = Y STOP | e "x" | "x" ;\n'
        )
        lx = CountingLexer("x" + " " * (1 << 16) + "x" * k, trivia)
        parser = GrammarParser.with_lexer(lx, parse_parser_grammar(pg))
        parser.parse()
        assert lx.calls < 3 * k, lx.calls
        assert parser.relex_stats().work > 1 << 16

        scan = (
            "X = /x/\nSL = /\\//\nSTOP = /!/\nY = /y/\nskip:\n  WS = /[ ]+/\n"
            "group q:\n  Q = /x/\ngroup r:\n  RX = /\\/[^\\/\\n]+\\//\n  SL2 = /\\//\n"
        )
        pg2 = (
            "relex:\n  Q from X in mode q\n  Y from SL in mode r\nfile = Q e ;\n"
            'e = Y STOP | e "x" | "/" ;\n'
        )
        lx2 = CountingLexer("x/" + "x" * k + " " * (1 << 16), scan)
        GrammarParser.with_lexer(lx2, parse_parser_grammar(pg2)).parse()
        assert lx2.calls < 3 * k, lx2.calls
        assert 0 < lx2.scan_count < 8 * k, lx2.scan_count

    def test_does_not_rescan_after_rewinding(self) -> None:
        tokens = RELEX_TOKENS.replace("  WS = /[ \\t]+/", "  WS = /[ \\t\\n]+/")

        def scans(n: int) -> int:
            lx = lexer_for("a / b / c;\n" * n, tokens)
            GrammarParser.with_lexer(
                lx, parse_parser_grammar(RELEX_DIV + RELEX_RULES)
            ).parse()
            return lx.scan_count

        small, large = scans(50), scans(400)
        assert large <= small * 9, (small, large)

    def test_fails_closed_when_re_reading_costs_more_than_the_budget(self) -> None:
        def parse(extra: int) -> GrammarParser:
            parser = lazy_parser("a /b/ c;", RELEX_DIV + RELEX_RULES)
            lz = parser._lazy
            assert lz is not None
            honest = lz.source.work_count
            # The extra work appears only after the first re-read, so the
            # budget (which leaves out the work before it) sees it.
            lz.source.work_count = lambda: (
                honest()
                + (  # type: ignore[method-assign]
                    extra if lz.attempts else 0
                )
            )
            parser.parse()
            return parser

        with raises(RelexBudgetError):
            parse(10**12)
        parse(0)  # control: honest accounting parses

    def test_a_limit_raised_by_the_end_checks_wins(self) -> None:
        # `/b/` is re-read as SLASH NAME SLASH; then the end check lexes
        # token 4. Once it is lexed the work explodes: the refusal, not a
        # syntax error or a success, is the answer.
        pg = RELEX_DIV + "program = NAME SLASH NAME [ SLASH ] ;"

        def parse(text: str, at: int) -> None:
            parser = lazy_parser(text, pg)
            source = parser._lazy.source  # type: ignore[union-attr]
            honest = source.work_count
            source.work_count = lambda: (
                honest()
                + (  # type: ignore[method-assign]
                    10**12 if len(source.tokens) > at else 0
                )
            )
            parser.parse()

        for text in ["a /b/ c", "a /b/"]:
            with raises(RelexBudgetError):
                parse(text, 4)
        with raises(GrammarParseError) as info:
            parse("a /b/ c", 1 << 20)
        assert "Unexpected token" in str(info.value)
        parse("a /b/", 1 << 20)

    def test_matching_is_refused_once_over_budget(self) -> None:
        # The charge for an element match is checked before the element runs.
        parser = lazy_parser("a;", RELEX_DIV + RELEX_RULES)
        lz = parser._lazy
        assert lz is not None
        lz.attempts = 1
        lz.work = 10**12
        with raises(RelexBudgetError):
            parser.parse()

    def test_leaves_real_code_far_inside_the_budget(self) -> None:
        tokens = RELEX_TOKENS.replace("  WS = /[ \\t]+/", "  WS = /[ \\t\\n]+/")
        source = "x / (y / 2) / /re/;\n/q/;\n(a) / b;\n" * 200
        parser = lazy_parser(source, RELEX_DIV + RELEX_RULES, tokens)
        parser.parse()
        stats = parser.relex_stats()
        assert stats.attempts > 0
        assert stats.work * 4 < stats.budget, stats


# ---------------------------------------------------------------------------
# The token source
# ---------------------------------------------------------------------------


class ScriptedLexer:
    """A ResumableLexer over a fixed list of token kinds; state is the
    index. In any mode, a REGEX reads as SLASH."""

    def __init__(self, *kinds: str) -> None:
        self.kinds = kinds
        self.i = 0
        self.fail: dict[str, int] = {}
        self.counts: dict[str, int] = {}
        self.offsets: list[Any] | None = None

    def _tick(self, what: str) -> None:
        self.counts[what] = self.counts.get(what, 0) + 1
        if self.fail.get(what) == self.counts[what]:
            raise RuntimeError(f"{what} fault")

    def snapshot(self) -> int:
        self._tick("snapshot")
        return self.i

    def restore(self, state: int) -> None:
        self._tick("restore")
        self.i = state

    @property
    def offset(self) -> object:
        if self.offsets is not None:
            return self.offsets.pop(0) if self.offsets else 0
        return self.i

    def next_token(self, mode: str | None = None) -> Token:
        self._tick("next")
        if self.i >= len(self.kinds):
            return Token(TokenType.EOF, "", 1, self.i + 1)
        kind = self.kinds[self.i]
        self.i += 1
        if mode is not None and kind == "REGEX":
            kind = "SLASH"
        value = {"NAME": "name", "REGEX": "/re/", "SLASH": "/"}.get(kind, kind.lower())
        return Token(kind, value, 1, self.i)  # type: ignore[arg-type]


class TestTokenSource:
    def test_a_scripted_lexer(self) -> None:
        pg = parse_parser_grammar(RELEX_DIV + "program = NAME SLASH NAME ;")
        parser = GrammarParser.with_lexer(ScriptedLexer("NAME", "REGEX", "NAME"), pg)
        assert leaves(parser.parse()) == ["NAME:name", "SLASH:/", "NAME:name"]

    def test_reports_lexer_faults(self) -> None:
        pg = parse_parser_grammar(RELEX_DIV + "program = NAME SLASH NAME ;")
        for what in ["next", "snapshot", "restore"]:
            lx = ScriptedLexer("NAME", "REGEX", "NAME")
            lx.fail[what] = 1 if what != "next" else 2
            with raises(LexerFailedError) as info:
                GrammarParser.with_lexer(lx, pg).parse()
            assert f"the lexer failed: RuntimeError: {what} fault" in str(info.value), (
                what
            )

    def test_refuses_a_lexer_whose_offset_moves_backwards(self) -> None:
        lx = ScriptedLexer("NAME")
        # 0 for the constructor's fresh-lexer check; the first token goes
        # 0 -> 5, and the second starts where it should (5) and ends at 2.
        lx.offsets = [0, 0, 5, 5, 2]
        with raises(LexerFailedError) as info:
            GrammarParser.with_lexer(
                lx, parse_parser_grammar("program = NAME ;")
            ).parse()
        assert "moved backwards" in str(info.value)

    def test_refuses_a_bad_offset(self) -> None:
        for bad in [-1, "3", 1.5, True]:
            lx = ScriptedLexer("NAME")
            lx.offsets = [0, bad]  # fresh at construction, bad while lexing
            with raises(LexerFailedError) as info:
                GrammarParser.with_lexer(
                    lx, parse_parser_grammar("program = NAME ;")
                ).parse()
            assert "not an int >= 0" in str(info.value), bad

    def test_recursion_error_passes_through(self) -> None:
        class Deep(ScriptedLexer):
            def next_token(self, mode: str | None = None) -> Token:
                raise RecursionError("deep")

        with raises(RecursionError):
            GrammarParser.with_lexer(
                Deep(), parse_parser_grammar("program = NAME ;")
            ).parse()

    def test_never_keeps_a_reading_its_source_did_not_promise(self) -> None:
        # A source whose commit does not do what its peek promised.
        parser = lazy_parser("a / b / c;", RELEX_DIV + RELEX_RULES)
        source = parser._lazy.source  # type: ignore[union-attr]
        real_relex = source.relex_at
        undone = []
        real_undo = source.undo

        def relex_default(index: int, mode: str) -> RelexUndo | None:
            return real_relex(index, "default")

        def undo(record: RelexUndo) -> None:
            undone.append(record)
            real_undo(record)

        source.relex_at = relex_default  # type: ignore[method-assign]
        source.undo = undo  # type: ignore[method-assign]
        with raises(GrammarParseError) as info:
            parser.parse()
        assert "Expected" in str(info.value)
        assert parser.relex_stats().attempts > 0 and undone

    def test_token_has_type_mirrors_the_token_reference_match(self) -> None:
        cases = [
            (Token("SLASH", "/", 1, 1), "SLASH", True),  # type: ignore[arg-type]
            (Token("REGEX", "/a/", 1, 1), "SLASH", False),  # type: ignore[arg-type]
            (Token(TokenType.NUMBER, "1", 1, 1), "NUMBER", True),
            (Token(TokenType.NAME, "a", 1, 1), "NAME", True),
            (Token("IDENT", "a", 1, 1), "NAME", False),  # type: ignore[arg-type]
            (Token(LEX_ERROR_TYPE_NAME, "@", 1, 1), LEX_ERROR_TYPE_NAME, False),  # type: ignore[arg-type]
        ]
        for token, name, want in cases:
            assert token_has_type(token, name) is want, (token, name)
            # And the parser's own match agrees on every case.
            matched = GrammarParser(
                [token, Token(TokenType.EOF, "", 1, 2)],
                ParserGrammar(rules=[rule("p", tok(name))]),
            )
            ok = outcome(matched.parse)
            assert (not ok.startswith("error")) is want, (token, name, ok)

    def test_source_contract(self) -> None:
        lx = lexer_for("a /b/ c")
        source: LexerTokenSource[Any] = LexerTokenSource(lx, ["REGEX"])
        assert source.token_at(0).value == "a"
        assert source.token_at(99).type == TokenType.EOF
        assert source.tokens_seen() == 4 and source.relexable_count() == 1
        assert source.chars_seen() == 7
        # A token that may not be re-read: no peek, no relex.
        assert source.peek_at(0, "div") is None
        assert source.relex_at(0, "div") is None
        assert source.peek_at(99, "div") is None
        # Peek changes nothing; relex changes the stream; undo restores it.
        before = [t.value for t in source.tokens]
        peeked = source.peek_at(1, "div")
        assert peeked is not None and peeked.value == "/"
        assert [t.value for t in source.tokens] == before
        undo = source.relex_at(1, "div")
        assert undo is not None and undo.saved == ()
        source.fill(10)
        assert [t.value for t in source.tokens] == ["a", "/", "b", "/", "c", ""]
        # A second re-read before the first: the first's override is saved.
        source.fill(0)
        assert source._mode_at(1) == "div" and source._mode_at(2) is None
        source.undo(undo)
        source.fill(10)
        assert [t.value for t in source.tokens] == before
        # The relexable count only counts a token index once.
        assert source.relexable_count() == 1

    def test_moving_overrides_is_charged_one_per_entry(self) -> None:
        lx = lexer_for("/a/ /b/ /c/")
        source: LexerTokenSource[Any] = LexerTokenSource(lx, ["REGEX"])
        source.fill(10)
        source.relex_at(1, "default")
        source.relex_at(2, "default")
        work = source.work_count()
        cut = source._cut_overrides_from(1)
        assert len(cut) == 2 and source.work_count() - work == 2
        for at, mode in cut:
            source._override_at.append(at)
            source._override_mode.append(mode)
        undo = source.relex_at(0, "default")
        assert undo is not None and len(undo.saved) == 2
        source._override_at.append(5)
        source._override_mode.append("div")
        work = source.work_count()
        source.undo(undo)
        # Cut 2 (the re-read at 0 and the entry at 5), put back the 2 saved.
        assert source.work_count() - work == 2 + 2

    def test_the_stream_ends_at_a_lex_error(self) -> None:
        source: LexerTokenSource[Any] = LexerTokenSource(lexer_for("a @ b"), [])
        source.fill(10)
        assert [t.value for t in source.tokens] == ["a", "@"]
        assert source.token_at(5).value == "@"

    def test_lexer_faults_inside_the_source(self) -> None:
        # fill takes the state before token 0 (snapshot 1), then caches the
        # reading after it (snapshot 2).
        lx = ScriptedLexer("REGEX")
        lx.fail["snapshot"] = 2
        source: LexerTokenSource[Any] = LexerTokenSource(lx, ["REGEX"])
        with raises(TokenSourceError):
            source.fill(0)
        # A cached reading is restored to its after-state.
        lx = ScriptedLexer("REGEX")
        lx.fail["restore"] = 4
        source = LexerTokenSource(lx, ["REGEX"])
        source.fill(1)
        source.peek_at(0, "m")  # restores 1 (before) and 2 (resume)
        with raises(TokenSourceError):
            source.peek_at(0, "m")  # restore 3, then 4: the cached reading

    def test_unknown_mode_from_the_grammar_lexer(self) -> None:
        source: LexerTokenSource[Any] = LexerTokenSource(lexer_for("/a/"), ["REGEX"])
        source.fill(0)
        with raises(TokenSourceError):
            source.peek_at(0, "nope")


# ---------------------------------------------------------------------------
# Example from the docstring
# ---------------------------------------------------------------------------


def test_example_from_the_docstring() -> None:
    tokens = parse_token_grammar(RELEX_TOKENS)
    grammar = parse_parser_grammar(
        "relex:\n  SLASH from REGEX in mode div\nexpr = NAME { SLASH NAME } ;"
    )
    parser = GrammarParser.with_lexer(GrammarLexer("a / b / c", tokens), grammar)
    assert leaves(parser.parse()) == [
        "NAME:a",
        "SLASH:/",
        "NAME:b",
        "SLASH:/",
        "NAME:c",
    ]
    assert relex_module.RELEX_WORK_BASE == 1 << 20


# ---------------------------------------------------------------------------
# Recursion depth
# ---------------------------------------------------------------------------


def test_a_lazy_parse_nests_as_deep_as_a_list_parse() -> None:
    # The lazy twins use one frame per grammar level, like the originals
    # (with_lexer swaps the methods instead of adding wrappers); only the
    # lexer's frames at the leaf come on top. So deep input reaches
    # Python's recursion limit at about the same nesting either way, and
    # past it both raise RecursionError, never a wrong tree or a lexer
    # failure.
    pg = parse_parser_grammar("a = LPAREN [ a ] RPAREN | NUMBER ;")

    def fits(n: int, lazy: bool) -> bool:
        src = "(" * n + ")" * n
        try:
            if lazy:
                GrammarParser.with_lexer(lexer_for(src), pg).parse()
            else:
                GrammarParser(lexer_for(src).tokenize(), pg).parse()
        except RecursionError:
            return False
        return True

    def deepest(lazy: bool) -> int:
        lo, hi = 1, 2000
        while lo < hi:
            mid = (lo + hi + 1) // 2
            if fits(mid, lazy):
                lo = mid
            else:
                hi = mid - 1
        return lo

    listed, lazy = deepest(False), deepest(True)
    assert 20 < listed < 2000
    assert listed - 4 <= lazy <= listed, (listed, lazy)
