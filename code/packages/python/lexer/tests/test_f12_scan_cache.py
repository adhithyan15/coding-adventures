"""The F12 scan cache: rewinding never repeats a pattern scan.

``GrammarLexer.scan_count`` is deterministic, so these tests count scans
instead of timing them. They follow the Go port's ``f12_scan_cache_test.go``
case by case.
"""

from __future__ import annotations

from grammar_tools import parse_token_grammar

from lexer import GrammarLexer, LexerError, LexerSnapshot, TokenType

# QS reads a whole run of letters looking for a closing quote before it
# fails, behind a one-character token Q. ``k`` pushes a group the grammar
# never declares.
QUOTE_TOKENS = (
    'K = /k/\nX = /x/\nQS = /"[a-z]*"/\nQ = /"/\nNAME = /[a-z]+/\nBANG = /!/\n'
    "skip:\n  WS = /[ ]+/\ngroup m:\n  Y = /x/\n"
    "transitions:\n  on K -> push zz\n"
)


def _lexer(source: str, tokens: str = QUOTE_TOKENS) -> GrammarLexer:
    return GrammarLexer(source, parse_token_grammar(tokens))


def _type(token: object) -> str:
    kind = token.type  # type: ignore[attr-defined]
    return kind if isinstance(kind, str) else kind.name


def _pull(lx: GrammarLexer) -> list[str]:
    out: list[str] = []
    while True:
        token = lx.next_token()
        out.append(_type(token))
        if token.type == TokenType.EOF:
            return out


def test_rewinding_never_rescans() -> None:
    lx = _lexer('x x "' + "a" * 5000 + "! x")
    start = lx.snapshot()
    first = _pull(lx)
    scans = lx.scan_count
    assert scans > 0
    # Rewind to every token boundary, many times: the same tokens come back
    # and not one scan runs again.
    lx.restore(start)
    marks: list[LexerSnapshot] = []
    while True:
        marks.append(lx.snapshot())
        if lx.next_token().type == TokenType.EOF:
            break
    for _ in range(50):
        for i in range(len(marks) - 1, -1, -1):
            lx.restore(marks[i])
            assert _pull(lx) == first[i:]
    assert lx.scan_count == scans


def test_one_scan_per_position_and_mode() -> None:
    lx = _lexer('x "aa! x')
    s = lx.snapshot()
    lx.next_token()
    # x: one skip scan at 0 (no blank there), one token scan in default.
    assert lx.scan_count == 2
    lx.restore(s)
    assert _type(lx.next_token("m")) == "Y"
    # The skip scan at 0 is reused; the token scan in m is new.
    assert lx.scan_count == 3
    lx.restore(s)
    lx.next_token("m")
    lx.restore(s)
    lx.next_token()
    assert lx.scan_count == 3


def test_an_undeclared_mode_shares_the_default_entries() -> None:
    # An undeclared group scans the default patterns, so it shares the
    # default's cache entries: no group name bypasses the cache.
    lx = _lexer('k "' + "a" * 100 + "!")
    assert _type(lx.next_token()) == "K"
    assert lx._modes.group == "zz"
    s = lx.snapshot()
    lx.next_token()  # the quote, scanned in zz, which is the default list
    scans = lx.scan_count
    lx.restore(s)
    assert _type(lx.next_token("default")) == "Q"
    assert lx.scan_count == scans


def test_tokenize_does_not_use_the_cache() -> None:
    lx = _lexer('x "aa! x')
    lx.tokenize()
    assert lx._scans is None and lx.scan_count == 0


def test_errors_replay_from_the_cache() -> None:
    # A rule that matches the empty string, and a skip pattern that does,
    # are refused again from the cache, with the same message.
    for tokens in ("A = /a*/\nB = /b/\n", "B = /b/\nskip:\n  E = /c*/\n"):
        lx = _lexer("b", tokens)
        errors = []
        for _ in range(3):
            s = lx.snapshot()
            try:
                lx.next_token()
            except LexerError as exc:
                errors.append(str(exc))
            lx.restore(s)
        assert len(set(errors)) == 1 and "matched the empty string" in errors[0]
        assert lx.scan_count <= 2


def test_error_patterns_are_cached_too() -> None:
    tokens = "A = /a/\nerrors:\n  BAD = /\"[a-z]*/\n"
    lx = _lexer('a"' + "z" * 300, tokens)
    s = lx.snapshot()
    want = [(_type(t), t.value) for t in (lx.next_token(), lx.next_token())]
    assert want == [("A", "a"), ("BAD", '"' + "z" * 300)]
    scans = lx.scan_count
    for _ in range(5):
        lx.restore(s)
        got = [(_type(t), t.value) for t in (lx.next_token(), lx.next_token())]
        assert got == want
    assert lx.scan_count == scans
    # Without error patterns, an unmatched character costs no error scan.
    lx = _lexer("?", "A = /a/\n")
    assert _type(lx.next_token()) == "LEX_ERROR"
    assert lx.scan_count == 1
