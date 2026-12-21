"""F12 phase 1: resumable, one-token-at-a-time lexing.
====================================================

``GrammarLexer.next_token``, ``snapshot`` and ``restore`` let a parser pull
tokens one at a time and, when the grammar needs a different reading of the
same text, rewind and lex one token in another mode. The properties under
test, in order (they port the TypeScript, Rust and Go regression shapes):

1. **Equivalence.** Pulling ``next_token()`` until EOF yields exactly
   ``tokenize()``'s tokens, every field, for toy grammars, keywords, skip
   patterns, F10 modes and real grammars (``test_f12_alldiff.py`` does
   every grammar under ``code/grammars``).
2. **Determinism.** ``restore(s)`` and lexing again gives the same tokens,
   however far the lexer has moved since, from any snapshot.
3. **Containment.** A mode override applies to one token only.
4. **Deferred errors.** Text that matches nothing becomes one LEX_ERROR
   token (one character, or a whole reserved word) and the stream ends
   there: EOF, without scanning, until a restore.
5. **Rollback.** Any error leaves the lexer exactly where it was.
6. **O(1) snapshots.** Snapshots share the group stack instead of copying.
7. **Refusal.** Whole-stream features, foreign snapshots, unknown modes and
   mixing with ``tokenize()`` are errors, never a silently different lexing.
"""

from __future__ import annotations

import copy
import pickle
import random
import time
import tracemalloc

from _f12_support import (
    GRAMMARS_DIR,
    check_pull_matches_tokenize,
    check_restores_everywhere,
    fingerprint,
    fingerprints,
    pull_until_eof,
    type_name,
)
from _harness import raises
from grammar_tools import TokenGrammar, parse_token_grammar

import lexer
from lexer.grammar_lexer import (
    LEX_ERROR_TYPE_NAME,
    ForeignSnapshotError,
    GrammarLexer,
    HookAfterIncrementalError,
    IncrementalAfterTokenizeError,
    IncrementalLexingError,
    IncrementalLexingUnsupportedError,
    LexerSnapshot,
    TokenizeAfterIncrementalError,
    UnknownLexerModeError,
    _ModeNode,
)
from lexer.tokenizer import LexerError, Token, TokenType

# ---------------------------------------------------------------------------
# Grammars
# ---------------------------------------------------------------------------

# No skip patterns: the built-in whitespace rule and the built-in NEWLINE
# apply.
PLAIN = 'NAME = /[a-z]+/\nNUMBER = /[0-9]+/\nPLUS = "+"\n'

# Skip patterns with comments, keywords, a reserved word, an alias, a context
# keyword, string escapes, brackets and an error pattern.
SKIPPY = r"""
NAME = /[a-zA-Z_][a-zA-Z0-9_]*/
NUMBER = /[0-9]+/
STRING_DQ = /"([^"\\\n]|\\.)*"/ -> STRING
EQUALS = "="
LPAREN = "("
RPAREN = ")"
LBRACKET = "["
RBRACKET = "]"
LBRACE = "{"
RBRACE = "}"
COMMA = ","
keywords:
  if
  else
reserved:
  class
context_keywords:
  async
skip:
  WS = /[ \t]+/
  COMMENT = /#[^\n]*/
errors:
  BAD_STRING = /"[^"\n]*/
"""

# The classic ambiguity: is ``/`` a regular expression or a division? The
# default mode guesses REGEX; ``div`` reads SLASH. With transitions, a NAME
# switches to ``div`` (a flat mode that inherits the default rules) and an
# EQUALS switches back.
SLASH = r"""
NAME = /[A-Za-z_][A-Za-z0-9_]*/
NUMBER = /[0-9]+/
REGEX = /\/[^\/\n]+\//
SLASH = /\//
EQUALS = /=/
skip:
  WS = /[ \t]+/
group div:
  SLASH = /\//
"""
SLASH_TRANSITIONS = SLASH + """transitions:
  on NAME -> set-mode div
  on EQUALS -> set-mode default
"""

# Nested regions: ``(`` pushes ``inner`` (which keeps its own patterns and a
# closing paren), ``)`` pops. Used to build a deep group stack.
NESTED = r"""
NAME = /[a-z]+/
LPAREN = "("
RPAREN = ")"
skip:
  WS = /[ \t\n]+/
group inner:
  NAME = /[a-z]+/
  LPAREN = "("
  RPAREN = ")"
transitions:
  on LPAREN -> push inner
  on RPAREN -> pop
"""

# A quoted string that can run to the end of the input before it fails.
QUOTES = r"""
STR = /'(\\.|[^'\\])*'/
NAME = /[a-z]+/
skip:
  WS = /[ \t]+/
"""

# A pattern that matches the empty string (a grammar bug the incremental API
# refuses rather than hand back the same token forever).
EMPTYISH = 'NAME = /[a-z]+/\nOPT = /x*/\n'

CASE_INSENSITIVE = """# @case_insensitive true
NAME = /[a-zA-Z]+/
keywords:
  select
reserved:
  drop
"""


def g(text: str) -> TokenGrammar:
    """Parse a toy grammar."""
    return parse_token_grammar(text)


def real(rel: str) -> TokenGrammar:
    """Parse a grammar from ``code/grammars``."""
    return parse_token_grammar((GRAMMARS_DIR / rel).read_text(encoding="utf-8"))


def names(tokens: list[Token]) -> list[str]:
    return [type_name(t) for t in tokens]


def state(lx: GrammarLexer) -> tuple[object, ...]:
    """Every field a snapshot covers, plus the API flags, for rollback
    checks. The group stack is compared by identity (it is never copied)."""
    return (
        lx._pos, lx._line, lx._column, id(lx._modes), lx._skip_enabled,
        lx._last_emitted_token, dict(lx._bracket_depths), lx._stopped,
        lx._incremental, lx._tokenized, lx._source,
    )


# ---------------------------------------------------------------------------
# 1. Equivalence
# ---------------------------------------------------------------------------


class TestEquivalence:
    CASES = [
        (PLAIN, "abc + 12\n\nd+e  f\t\r\n"),
        (PLAIN, ""),
        (PLAIN, "\n\n"),
        (SKIPPY, 'if x = "a\\n\\"b" # c\n else (y) [z] {w}, async'),
        (SKIPPY, '"unterminated\nx = 1'),
        (SKIPPY, "x = class"),
        (SKIPPY, "x @ y"),
        (SLASH, "a / b / c"),
        (SLASH_TRANSITIONS, "a / b / c = /re/ x"),
        (NESTED, "a (b (c d) e) f ) )"),
        (QUOTES, "'a\\'b' c 'd"),
        (CASE_INSENSITIVE, "SeLeCt Foo select DROP x"),
        (CASE_INSENSITIVE, "a b ? c"),
    ]

    def test_pulling_until_eof_reproduces_tokenize(self) -> None:
        for text, source in self.CASES:
            check_pull_matches_tokenize(g(text), source)

    def test_real_grammars(self) -> None:
        samples = {
            "ecmascript/es2025.tokens": [
                "let x = a / b / c; const r = /ab+c/gi.test(s);\n",
                "`a ${b / 2} c ${ `n${d}` }` x\n",
                "x = enum + 1",
                "a = 'unterminated",
            ],
            "typescript/ts5.8.tokens": [
                "type T<A> = A extends B ? C : D; let x: T<number> = a / b;\n",
            ],
            "strace/strace.tokens": [
                'open("/etc/passwd", O_RDONLY) = 3\n',
                "--- SIGCHLD {si_signo=SIGCHLD} ---\n",
            ],
            "json/json.tokens": ['{"a": [1, 2.5e3, true, null, "\\u00e9"]}'],
        }
        for rel, sources in samples.items():
            grammar = real(rel)
            for source in sources:
                check_pull_matches_tokenize(grammar, source)

    def test_keeps_returning_eof_after_the_end(self) -> None:
        lx = GrammarLexer("ab", g(PLAIN))
        first = lx.next_token()
        assert fingerprint(first) == (
            "TokenType", TokenType.NAME, "ab", 1, 1, None,
        )
        for _ in range(5):
            eof = lx.next_token()
            assert fingerprint(eof) == ("TokenType", TokenType.EOF, "", 1, 3, None)

    def test_newline_tokens_and_default_whitespace(self) -> None:
        lx = GrammarLexer(" a\t\r\n b", g(PLAIN))
        assert names(pull_until_eof(lx)) == ["NAME", "NEWLINE", "NAME", "EOF"]

    def test_offset_tracks_the_cursor(self) -> None:
        lx = GrammarLexer("ab  cd", g(PLAIN))
        assert lx.offset == 0
        lx.next_token()
        assert lx.offset == 2
        lx.next_token()  # the skipped whitespace is consumed with "cd"
        assert lx.offset == 6

    def test_the_constant_is_exported(self) -> None:
        assert lexer.LEX_ERROR_TYPE_NAME == LEX_ERROR_TYPE_NAME == "LEX_ERROR"
        for name in (
            "LexerSnapshot", "IncrementalLexingError", "ForeignSnapshotError",
            "UnknownLexerModeError", "IncrementalLexingUnsupportedError",
            "IncrementalAfterTokenizeError", "TokenizeAfterIncrementalError",
            "HookAfterIncrementalError",
        ):
            assert name in lexer.__all__ and hasattr(lexer, name), name


# ---------------------------------------------------------------------------
# 2. Determinism: snapshots and restores
# ---------------------------------------------------------------------------


class TestSnapshotRestore:
    def test_restoring_any_snapshot_reproduces_the_rest_of_the_stream(self) -> None:
        for text, source in TestEquivalence.CASES:
            check_restores_everywhere(g(text), source)
        check_restores_everywhere(
            real("ecmascript/es2025.tokens"),
            "x = a / b; y = /re/g; `t${a}u` 'oops",
        )

    def test_random_restore_points(self) -> None:
        rng = random.Random(7)
        grammar = g(SLASH_TRANSITIONS)
        lx = GrammarLexer("a / b = /re/ c / d = e / f / g", grammar)
        snaps: list[LexerSnapshot] = []
        stream: list[Token] = []
        while True:
            snaps.append(lx.snapshot())
            token = lx.next_token()
            stream.append(token)
            if token.type == TokenType.EOF:
                break
        for _ in range(200):
            i = rng.randrange(len(snaps))
            lx.restore(snaps[i])
            steps = rng.randint(0, len(stream) - i)
            got = [lx.next_token() for _ in range(steps)]
            assert fingerprints(got) == fingerprints(stream[i : i + steps])

    def test_a_snapshot_carries_modes_brackets_and_position(self) -> None:
        lx = GrammarLexer("a ((b (c\n", g(NESTED))
        names_seen = [type_name(lx.next_token()) for _ in range(5)]
        assert names_seen == ["NAME", "LPAREN", "LPAREN", "NAME", "LPAREN"]
        snap = lx.snapshot()
        assert (snap.offset, snap.line, snap.column) == (7, 1, 8)
        assert snap.mode == "inner" and lx._modes.depth == 4
        assert lx.bracket_depth("paren") == 3
        assert snap.stopped is False
        assert "offset=7" in repr(snap) and "depth=4" in repr(snap)
        pull_until_eof(lx)
        lx.restore(snap)
        assert lx._modes.depth == 4 and lx._modes.group == "inner"
        assert lx.bracket_depth("paren") == 3 and lx.offset == 7
        assert lx._last_emitted_token is not None
        assert lx._last_emitted_token.value == "("
        assert fingerprint(lx.next_token()) == (
            "TokenType", TokenType.NAME, "c", 1, 8, None,
        )

    def test_a_snapshot_restores_the_skip_flag(self) -> None:
        grammar = g(
            'NAME = /[a-z]+/\nQ = "!"\nskip:\n  WS = / +/\n'
            "transitions:\n  on Q -> disable-skip\n"
        )
        lx = GrammarLexer("a ! b", grammar)
        before = lx.snapshot()
        lx.next_token()
        lx.next_token()  # Q disables skipping: " b" no longer lexes
        after = lx.snapshot()
        assert lx._skip_enabled is False
        assert type_name(lx.next_token()) == LEX_ERROR_TYPE_NAME
        lx.restore(before)
        assert lx._skip_enabled is True
        lx.restore(after)
        assert lx._skip_enabled is False

    def test_a_copied_snapshot_restores_like_the_original(self) -> None:
        lx = GrammarLexer("a / b", g(SLASH))
        lx.next_token()
        snap = lx.snapshot()
        assert copy.copy(snap) is snap
        assert copy.deepcopy(snap) is snap
        want = pull_until_eof(lx)
        lx.restore(copy.copy(snap))
        assert fingerprints(pull_until_eof(lx)) == fingerprints(want)

    def test_a_snapshot_is_immutable(self) -> None:
        lx = GrammarLexer("a b c", g(PLAIN))
        snap = lx.snapshot()
        with raises(AttributeError, match="immutable"):
            snap._pos = 99  # type: ignore[misc]
        with raises(AttributeError, match="immutable"):
            del snap._pos
        with raises(TypeError, match="only from GrammarLexer.snapshot"):
            LexerSnapshot()
        with raises(TypeError, match="cannot be pickled"):
            pickle.dumps(snap)
        pull_until_eof(lx)
        assert (snap.offset, snap.line, snap.column, snap.stopped) == (0, 1, 1, False)

    def test_another_lexers_snapshot_is_refused(self) -> None:
        grammar = g(PLAIN)
        one = GrammarLexer("aaa bbb", grammar)
        two = GrammarLexer("x", grammar)
        one.next_token()
        foreign = one.snapshot()
        two.next_token()
        before = state(two)
        with raises(ForeignSnapshotError, match="not issued by this lexer"):
            two.restore(foreign)
        assert state(two) == before

        class Spoof:
            __class__ = LexerSnapshot  # isinstance() would be fooled

            _owner = two

        spoof = Spoof()
        assert isinstance(spoof, LexerSnapshot)
        for bogus in (spoof, None, "snapshot", 0):
            with raises(ForeignSnapshotError):
                two.restore(bogus)  # type: ignore[arg-type]
        assert state(two) == before
        assert issubclass(ForeignSnapshotError, ValueError)
        assert issubclass(ForeignSnapshotError, IncrementalLexingError)

    def test_a_foreign_snapshot_as_the_first_call_starts_nothing(self) -> None:
        # The owner check runs before the API starts: a refused restore()
        # neither runs the pre-tokenize hooks nor commits the lexer to the
        # incremental API, so tokenize() still works afterwards.
        grammar = g(PLAIN)
        one = GrammarLexer("aaa", grammar)
        foreign = one.snapshot()
        calls: list[str] = []
        two = GrammarLexer("x", grammar)
        two.add_pre_tokenize(lambda src: calls.append(src) or src)
        with raises(ForeignSnapshotError):
            two.restore(foreign)
        assert calls == []
        assert [t.value for t in two.tokenize()][:1] == ["x"]
        assert calls == ["x"]

    def test_a_pre_tokenize_hook_added_after_the_start_is_refused(self) -> None:
        # The hooks run once, when the API starts. A later hook could never
        # run, so the source would be lexed without a transform the caller
        # asked for: refuse it instead of ignoring it.
        grammar = g(PLAIN)
        lx = GrammarLexer("aaa bbb", grammar)
        lx.snapshot()
        with raises(HookAfterIncrementalError, match="already lexing"):
            lx.add_pre_tokenize(lambda src: src.upper())
        assert lx.next_token().value == "aaa"
        assert issubclass(HookAfterIncrementalError, IncrementalLexingError)
        assert issubclass(HookAfterIncrementalError, RuntimeError)
        # Before the start, adding hooks is fine and they run.
        early = GrammarLexer("aaa", grammar)
        early.add_pre_tokenize(lambda src: src + " bbb")
        assert [early.next_token().value for _ in range(2)] == ["aaa", "bbb"]


# ---------------------------------------------------------------------------
# 3. Containment: a mode override applies to one token
# ---------------------------------------------------------------------------


class TestModeOverride:
    def test_lexes_slash_as_division_only_when_asked(self) -> None:
        lx = GrammarLexer("a / b / c", g(SLASH))
        assert lx.next_token().value == "a"
        snap = lx.snapshot()
        guess = lx.next_token()
        assert (type_name(guess), guess.value) == ("REGEX", "/ b /")
        lx.restore(snap)
        div = lx.next_token("div")
        assert (type_name(div), div.value, div.column) == ("SLASH", "/", 3)
        # The override did not stick: the group stack never moved.
        assert lx._modes.group == "default"
        rest = [(type_name(t), t.value) for t in pull_until_eof(lx)]
        assert rest == [("NAME", "b"), ("SLASH", "/"), ("NAME", "c"), ("EOF", "")]

    def test_transitions_run_after_an_overridden_token(self) -> None:
        lx = GrammarLexer("x = /a/", g(SLASH_TRANSITIONS))
        # Override with ``div`` (a flat mode that inherits NAME): NAME still
        # matches, and its transition sets the real stack to ``div``.
        assert lx.next_token("div").value == "x"
        assert lx._modes.group == "div"
        # Override with ``default``: EQUALS switches the real stack back.
        assert lx.next_token("default").value == "="
        assert lx._modes.group == "default"
        regex = lx.next_token()
        assert (type_name(regex), regex.value) == ("REGEX", "/a/")

    def test_an_override_does_not_leak_into_the_next_token(self) -> None:
        lx = GrammarLexer("/a/ /b/", g(SLASH))
        assert type_name(lx.next_token("div")) == "SLASH"
        assert lx._modes.group == "default"
        # The next call, without an override, is back in the active group.
        nxt = lx.next_token()
        assert (type_name(nxt), nxt.value) == ("NAME", "a")

    def test_rereads_a_real_grammar_in_another_mode(self) -> None:
        # es2025 guesses REGEX after ``}``; the parser re-reads it as a
        # division when the ``}`` closed an expression.
        lx = GrammarLexer("({} / 2 / 1)", real("ecmascript/es2025.tokens"))
        for want in ("(", "{", "}"):
            assert lx.next_token().value == want
        snap = lx.snapshot()
        guess = lx.next_token()
        assert (type_name(guess), guess.value) == ("REGEX", "/ 2 /")
        lx.restore(snap)
        div = lx.next_token("div")
        assert (type_name(div), div.value) == ("SLASH", "/")
        values = [t.value for t in pull_until_eof(lx)]
        assert values == ["2", "/", "1", ")", ""]

    def test_an_unknown_mode_is_refused(self) -> None:
        lx = GrammarLexer("a b", g(SLASH))
        lx.next_token()
        before = state(lx)
        for mode in ("nope", "", "__class__", "DIV"):
            with raises(UnknownLexerModeError, match="unknown lexer mode"):
                lx.next_token(mode)
            assert state(lx) == before
        try:
            lx.next_token("nope")
        except UnknownLexerModeError as exc:
            assert exc.mode == "nope"
            assert "'default'" in str(exc) and "'div'" in str(exc)
        with raises(TypeError, match="must be a str or None"):
            lx.next_token(3)  # type: ignore[arg-type]
        assert state(lx) == before
        # Refused on the very first call, it starts nothing: the
        # pre-tokenize hooks have not run and tokenize() is still allowed.
        fresh = GrammarLexer("A", g(SLASH))
        fresh.add_pre_tokenize(str.lower)
        with raises(UnknownLexerModeError):
            fresh.next_token("nope")
        assert fresh._incremental is False and fresh._source == "A"
        assert [t.value for t in fresh.tokenize()] == ["a", ""]
        # An unknown mode is refused even after a LEX_ERROR stopped the
        # stream, so the stopped state never hides it.
        stopper = GrammarLexer("?", g(SLASH))
        assert type_name(stopper.next_token()) == LEX_ERROR_TYPE_NAME
        with raises(UnknownLexerModeError):
            stopper.next_token("nope")
        assert stopper.next_token("div").type == TokenType.EOF


# ---------------------------------------------------------------------------
# 4. Deferred errors and the stopped stream
# ---------------------------------------------------------------------------


class TestLexError:
    def test_an_unmatched_char_becomes_one_lex_error_and_ends_the_stream(
        self,
    ) -> None:
        lx = GrammarLexer("a (\n@ b c", g(SKIPPY))
        got = [lx.next_token() for _ in range(5)]
        assert fingerprints(got[3:]) == [
            ("str", "LEX_ERROR", "@", 2, 1, None),
            ("TokenType", TokenType.EOF, "", 2, 2, None),
        ]
        # It is the lookbehind token, but moves no bracket depth.
        assert lx._last_emitted_token == got[3]
        assert lx.bracket_depth("paren") == 1
        for mode in (None, "default"):
            for _ in range(3):
                eof = lx.next_token(mode)
                assert (eof.type, eof.line, eof.column) == (TokenType.EOF, 2, 2)

    def test_a_lex_error_takes_one_whole_code_point(self) -> None:
        lx = GrammarLexer("ab \U0001f600 c", g(PLAIN))
        lx.next_token()
        bad = lx.next_token()
        assert (bad.type, bad.value, bad.column) == ("LEX_ERROR", "\U0001f600", 4)
        assert (lx.offset, lx.next_token().column) == (4, 5)

    def test_a_lex_error_fires_no_transition(self) -> None:
        grammar = g(
            'NAME = /[a-z]+/\nskip:\n  WS = / +/\ngroup other:\n  NAME = /[a-z]+/\n'
            "transitions:\n  on LEX_ERROR -> set-mode other\n"
        )
        lx = GrammarLexer("a ?", grammar)
        lx.next_token()
        assert type_name(lx.next_token()) == "LEX_ERROR"
        assert lx._modes.group == "default"

    def test_a_reserved_word_becomes_one_lex_error_token(self) -> None:
        lx = GrammarLexer("x = class.y", g(SKIPPY))
        got = pull_until_eof(lx)
        assert fingerprints(got[2:]) == [
            ("str", "LEX_ERROR", "class", 1, 5, None),
            ("TokenType", TokenType.EOF, "", 1, 10, None),
        ]
        # Case-insensitive grammars compare the uppercased word.
        lx = GrammarLexer("a DrOp b", g(CASE_INSENSITIVE))
        got = pull_until_eof(lx)
        assert [(type_name(t), t.value) for t in got] == [
            ("NAME", "a"), ("LEX_ERROR", "drop"), ("EOF", ""),
        ]

    def test_tokenize_still_raises_where_pulling_defers(self) -> None:
        with raises(LexerError, match="Reserved keyword 'class'"):
            GrammarLexer("x = class", g(SKIPPY)).tokenize()
        with raises(LexerError, match="Unexpected character: '@'"):
            GrammarLexer("x @", g(SKIPPY)).tokenize()

    def test_restoring_before_a_lex_error_lexes_on(self) -> None:
        lx = GrammarLexer("a ? b", g(SLASH))
        lx.next_token()
        before = lx.snapshot()
        assert type_name(lx.next_token()) == LEX_ERROR_TYPE_NAME
        after = lx.snapshot()
        assert after.stopped and not before.stopped
        assert lx.next_token().type == TokenType.EOF
        # A snapshot taken after the error keeps the stream stopped...
        lx.restore(after)
        assert lx.next_token().type == TokenType.EOF
        # ...one taken before clears it, and lexing goes on from there.
        lx.restore(before)
        assert lx._stopped is False
        assert type_name(lx.next_token()) == LEX_ERROR_TYPE_NAME

    def test_a_stopped_lexer_scans_nothing(self) -> None:
        lx = GrammarLexer("'" + "\\'" * 50, g(QUOTES))
        assert type_name(lx.next_token()) == LEX_ERROR_TYPE_NAME
        calls = []
        original = lx._standard_step

        def counting(*args: object) -> object:
            calls.append(args)
            return original(*args)  # type: ignore[arg-type]

        lx._standard_step = counting  # type: ignore[method-assign]
        for mode in (None, "default", None):
            assert lx.next_token(mode).type == TokenType.EOF
        assert calls == []

    def test_an_unterminated_literal_does_not_make_lexing_quadratic(self) -> None:
        # Each attempt to read ``'\'\'\...`` as a string scans to the end and
        # fails. If lexing went on after the LEX_ERROR, every one of the
        # n quotes would rescan the rest: O(n^2). Stopped, it is one scan.
        source = "'\\" * 50_000
        lx = GrammarLexer(source, g(QUOTES))
        started = time.perf_counter()
        got = [lx.next_token() for _ in range(1_000)]
        elapsed = time.perf_counter() - started
        assert type_name(got[0]) == LEX_ERROR_TYPE_NAME
        assert all(t.type == TokenType.EOF for t in got[1:])
        assert elapsed < 5.0, f"1,000 pulls took {elapsed:.2f}s"


# ---------------------------------------------------------------------------
# 5. Rollback
# ---------------------------------------------------------------------------


class TestRollback:
    def test_an_empty_match_is_refused_and_rolled_back(self) -> None:
        lx = GrammarLexer("ab ?", g(EMPTYISH))
        assert lx.next_token().value == "ab"
        before = state(lx)
        for _ in range(2):  # the same call fails the same way again
            with raises(LexerError, match="matched the empty string"):
                lx.next_token()
            assert state(lx) == before
        skip_empty = g('NAME = /[a-z]+/\nskip:\n  WS = / */\n')
        lx = GrammarLexer("a", skip_empty)
        with raises(LexerError, match="matched the empty string"):
            lx.next_token()
        assert lx.offset == 0

    def test_an_error_after_the_cursor_moved_puts_everything_back(self) -> None:
        lx = GrammarLexer("a (b", g(NESTED))
        lx.next_token()
        before = state(lx)

        def boom(_token: Token) -> None:
            raise RuntimeError("boom")

        lx._apply_transitions = boom  # type: ignore[method-assign]
        with raises(RuntimeError, match="boom"):
            lx.next_token()  # "(" was matched and consumed before the raise
        assert state(lx) == before
        del lx._apply_transitions
        assert lx.next_token().value == "("
        assert lx._modes.group == "inner"


# ---------------------------------------------------------------------------
# 6. O(1) snapshots
# ---------------------------------------------------------------------------


class TestSnapshotCost:
    def test_snapshots_share_the_group_stack(self) -> None:
        depth = 2_000
        lx = GrammarLexer("(" * depth + "a", g(NESTED))
        for _ in range(depth):
            lx.next_token()
        assert lx._modes.depth == depth + 1
        count = 20_000
        tracemalloc.start()
        try:
            base, _ = tracemalloc.get_traced_memory()
            snaps = [lx.snapshot() for _ in range(count)]
            used, _ = tracemalloc.get_traced_memory()
        finally:
            tracemalloc.stop()
        assert all(s._modes is lx._modes for s in snaps)
        per_snapshot = (used - base) / count
        # A copied 2,001-frame stack would cost kilobytes per snapshot.
        assert per_snapshot < 400, f"{per_snapshot:.0f} bytes per snapshot"

    def test_the_persistent_stack(self) -> None:
        floor = _ModeNode("default", None)
        top = _ModeNode("b", _ModeNode("a", floor))
        assert (top.group, top.depth, top.below.group) == ("b", 3, "a")
        assert top.below.below is floor and floor.depth == 1

    def test_depth_one_set_mode_reuses_one_frame_per_group(self) -> None:
        lx = GrammarLexer("a = b = c", g(SLASH_TRANSITIONS))
        lx.next_token()  # NAME: set-mode div
        div_frame = lx._modes
        lx.next_token()  # EQUALS: set-mode default
        default_frame = lx._modes
        lx.next_token()  # NAME: set-mode div again
        assert lx._modes is div_frame
        lx.next_token()
        assert lx._modes is default_frame

    def test_set_mode_below_the_top_shares_the_tail(self) -> None:
        grammar = g(
            'NAME = /[a-z]+/\nLP = "("\nRP = ")"\nskip:\n  WS = / +/\n'
            "group inner:\n  NAME = /[a-z]+/\n  RP = \")\"\n"
            "group other:\n  NAME = /[a-z]+/\n  RP = \")\"\n"
            "transitions:\n  on LP -> push inner\n"
            "  on NAME in inner -> set-mode other\n  on RP -> pop\n"
        )
        lx = GrammarLexer("(a)", grammar)
        lx.next_token()
        tail = lx._modes.below
        lx.next_token()
        assert lx._modes.group == "other" and lx._modes.below is tail


# ---------------------------------------------------------------------------
# 7. Refusals
# ---------------------------------------------------------------------------


class TestRefusals:
    def _assert_refused(self, lx: GrammarLexer) -> None:
        for call in (lx.next_token, lx.snapshot):
            with raises(IncrementalLexingUnsupportedError, match="standard lexer"):
                call()
        with raises(IncrementalLexingUnsupportedError):
            lx.restore(None)  # type: ignore[arg-type]

    def test_whole_stream_configurations_are_refused(self) -> None:
        for rel in (
            "python/python3.6.tokens",  # indentation mode
            "starlark/starlark.tokens",  # indentation mode
            "haskell/haskell1.0.tokens",  # layout mode
        ):
            self._assert_refused(GrammarLexer("f x = 1\n", real(rel)))
        with_callback = GrammarLexer("a", g(PLAIN))
        with_callback.set_on_token(lambda token, ctx: None)
        self._assert_refused(with_callback)
        with_post = GrammarLexer("a", g(PLAIN))
        with_post.add_post_tokenize(lambda tokens: tokens)
        self._assert_refused(with_post)
        assert issubclass(IncrementalLexingUnsupportedError, RuntimeError)

    def test_late_registration_is_refused_on_the_next_call(self) -> None:
        lx = GrammarLexer("a b", g(PLAIN))
        lx.next_token()
        snap = lx.snapshot()
        lx.set_on_token(lambda token, ctx: None)
        before = state(lx)
        self._assert_refused(lx)
        with raises(IncrementalLexingUnsupportedError):
            lx.restore(snap)
        assert state(lx) == before
        lx.set_on_token(None)
        assert lx.next_token().value == "b"

    def test_tokenize_and_the_incremental_api_exclude_each_other(self) -> None:
        grammar = g(PLAIN)
        started = GrammarLexer("a b", grammar)
        started.snapshot()
        with raises(TokenizeAfterIncrementalError, match="one token at a time"):
            started.tokenize()
        assert started.next_token().value == "a"

        tokenized = GrammarLexer("a b", grammar)
        tokenized.tokenize()
        for call in (tokenized.next_token, tokenized.snapshot):
            with raises(IncrementalAfterTokenizeError, match="already ran"):
                call()
        with raises(IncrementalAfterTokenizeError):
            tokenized.restore(None)  # type: ignore[arg-type]

        failed = GrammarLexer("a ?", grammar)
        with raises(LexerError):
            failed.tokenize()
        with raises(IncrementalAfterTokenizeError):
            failed.next_token()

    def test_pre_tokenize_hooks_run_exactly_once(self) -> None:
        calls: list[str] = []

        def upper_to_lower(text: str) -> str:
            calls.append(text)
            return text.lower()

        lx = GrammarLexer("AB CD", g(PLAIN))
        lx.add_pre_tokenize(upper_to_lower)
        lx.add_pre_tokenize(lambda text: text + " ef")
        snap = lx.snapshot()
        values = [t.value for t in pull_until_eof(lx)]
        lx.restore(snap)
        lx.next_token()
        assert values == ["ab", "cd", "ef", ""]
        assert calls == ["AB CD"]

    def test_a_raising_pre_tokenize_hook_starts_nothing(self) -> None:
        def broken(_text: str) -> str:
            raise ValueError("hook failed")

        lx = GrammarLexer("ab", g(PLAIN))
        lx.add_pre_tokenize(lambda text: "zz")
        lx.add_pre_tokenize(broken)
        with raises(ValueError, match="hook failed"):
            lx.next_token()
        assert lx._incremental is False and lx._source == "ab"
        # Nothing started, so tokenize() is still allowed (and fails alike).
        with raises(ValueError, match="hook failed"):
            lx.tokenize()
