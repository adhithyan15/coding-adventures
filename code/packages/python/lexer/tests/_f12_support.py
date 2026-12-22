"""Shared helpers for the F12 (resumable lexing) test suites.
=============================================================

Two suites use these helpers:

- ``test_f12_incremental.py`` checks the one-token-at-a-time API on
  hand-written toy grammars and a few real ones;
- ``test_f12_alldiff.py`` checks it, and ``tokenize()`` itself, against the
  frozen pre-F12 oracle (``_legacy_grammar_lexer.py``) over every grammar
  under ``code/grammars``.

The central helper is ``check_pull_matches_tokenize``, the *equivalence
property* of F12 phase 1:

    Pulling ``next_token()`` until EOF yields exactly what the oracle's
    ``tokenize()`` yields. Where the oracle raises (text that matches
    nothing, or a reserved word), the pulled stream is the oracle's tokens
    up to the failure, then ONE LEX_ERROR token exactly where the oracle
    reported the error, then EOF.

Every expectation is derived from the oracle and its error message, never
from the code under test, so a bug in the new lexer cannot hide by agreeing
with itself.
"""

from __future__ import annotations

import ast
import random
import re
from pathlib import Path
from typing import TYPE_CHECKING

import _legacy_grammar_lexer as legacy

from lexer.grammar_lexer import (
    LEX_ERROR_TYPE_NAME,
    GrammarLexer,
    LexerSnapshot,
)
from lexer.tokenizer import LexerError, Token, TokenType

if TYPE_CHECKING:
    from grammar_tools import TokenGrammar

# code/grammars, relative to this file (tests -> lexer -> python -> packages
# -> code).
GRAMMARS_DIR = Path(__file__).resolve().parents[4] / "grammars"
PYTHON_PACKAGES_DIR = Path(__file__).resolve().parents[2]


# ---------------------------------------------------------------------------
# Token fingerprints
# ---------------------------------------------------------------------------
#
# ``Token`` is a dataclass, so ``==`` already compares every field. But
# ``TokenType.NAME == "NAME"`` is False while both print as NAME, so the
# fingerprint also records *which kind* of type a token carries. Two token
# lists are byte-identical exactly when their fingerprints are equal.


def fingerprint(token: Token) -> tuple[object, ...]:
    """Every observable field of a token, including the type's own type."""
    return (
        type(token.type).__name__,
        token.type,
        token.value,
        token.line,
        token.column,
        token.flags,
    )


def fingerprints(tokens: list[Token]) -> list[tuple[object, ...]]:
    """Fingerprint a whole token list."""
    return [fingerprint(t) for t in tokens]


def type_name(token: Token) -> str:
    """The token type as a string, for enum and string types alike."""
    return token.type if isinstance(token.type, str) else token.type.name


# ---------------------------------------------------------------------------
# Pulling
# ---------------------------------------------------------------------------


def pull_until_eof(lexer: GrammarLexer, mode: str | None = None) -> list[Token]:
    """Pull tokens until EOF (inclusive).

    Every call that does not return EOF consumes at least one character, so
    a correct lexer needs at most ``len(source) + 1`` calls; more means it
    is stuck, which is reported rather than looped on.
    """
    out: list[Token] = []
    limit = len(lexer._source) + 2
    for _ in range(limit):
        token = lexer.next_token(mode)
        out.append(token)
        if token.type == TokenType.EOF:
            return out
    raise AssertionError(f"no EOF after {limit} next_token() calls")


# ---------------------------------------------------------------------------
# The oracle
# ---------------------------------------------------------------------------


class OracleResult:
    """What the frozen pre-F12 ``tokenize()`` did with one input.

    Attributes:
        tokens: The token list, or None if tokenize() raised.
        error: The LexerError it raised, or None.
        partial: The tokens it had produced when it raised (white-box: read
            through the oracle's one instrumentation line).
    """

    def __init__(
        self,
        tokens: list[Token] | None,
        error: LexerError | None,
        partial: list[Token],
    ) -> None:
        self.tokens = tokens
        self.error = error
        self.partial = partial


def run_oracle(grammar: TokenGrammar, source: str) -> OracleResult:
    """Tokenize ``source`` with the frozen oracle."""
    lx = legacy.GrammarLexer(source, grammar)
    try:
        return OracleResult(lx.tokenize(), None, [])
    except LexerError as exc:
        return OracleResult(None, exc, list(getattr(lx, "_oracle_partial", [])))


def error_signature(exc: BaseException) -> tuple[object, ...]:
    """Everything a caller can observe about a raised exception."""
    return (
        type(exc).__name__,
        str(exc),
        getattr(exc, "line", None),
        getattr(exc, "column", None),
    )


def check_tokenize_matches_oracle(
    grammar: TokenGrammar, source: str, oracle: OracleResult | None = None,
) -> None:
    """``tokenize()`` must be byte-identical to the oracle's, or raise the
    identical error."""
    if oracle is None:
        oracle = run_oracle(grammar, source)
    try:
        got = GrammarLexer(source, grammar).tokenize()
    except LexerError as exc:
        assert oracle.error is not None, (
            f"tokenize() raised {exc} where the oracle succeeded"
        )
        assert error_signature(exc) == error_signature(oracle.error), (
            f"tokenize() raised {error_signature(exc)}, "
            f"oracle raised {error_signature(oracle.error)}"
        )
        return
    assert oracle.tokens is not None, (
        f"tokenize() succeeded where the oracle raised {oracle.error}"
    )
    assert fingerprints(got) == fingerprints(oracle.tokens), (
        f"tokenize() differs from the oracle:\n new    {got}\n oracle {oracle.tokens}"
    )


_RESERVED_RE = re.compile(
    r"^Reserved keyword '(.*)' cannot be used as an identifier$", re.DOTALL
)
_UNEXPECTED_RE = re.compile(r"^Unexpected character: (.*)$", re.DOTALL)


def expected_lex_error_text(error: LexerError) -> str:
    """The text a LEX_ERROR must carry, read from the oracle's message:
    the whole reserved word, or the one character it stopped at."""
    reserved = _RESERVED_RE.match(error.message)
    if reserved:
        return reserved.group(1)
    unexpected = _UNEXPECTED_RE.match(error.message)
    assert unexpected, f"unexpected oracle error message: {error.message!r}"
    text = ast.literal_eval(unexpected.group(1))
    assert isinstance(text, str)
    return text


def position_after(line: int, column: int, text: str) -> tuple[int, int]:
    """The (line, column) the lexer's ``_advance`` reaches after ``text``."""
    for char in text:
        if char == "\n":
            line, column = line + 1, 1
        else:
            column += 1
    return line, column


def check_pull_matches_tokenize(
    grammar: TokenGrammar, source: str, oracle: OracleResult | None = None,
) -> None:
    """The F12 equivalence property (see the module docstring)."""
    if oracle is None:
        oracle = run_oracle(grammar, source)
    pulled = pull_until_eof(GrammarLexer(source, grammar))
    if oracle.error is None:
        assert oracle.tokens is not None
        assert fingerprints(pulled) == fingerprints(oracle.tokens), (
            f"pulled tokens differ:\n pulled {pulled}\n oracle {oracle.tokens}"
        )
        return
    partial = oracle.partial
    assert len(pulled) == len(partial) + 2, (
        f"want {len(partial)} tokens + LEX_ERROR + EOF, pulled {pulled} "
        f"(oracle: {oracle.error})"
    )
    assert fingerprints(pulled[: len(partial)]) == fingerprints(partial), (
        f"tokens before the LEX_ERROR differ:\n pulled {pulled}\n oracle {partial}"
    )
    bad, eof = pulled[len(partial)], pulled[len(partial) + 1]
    want_text = expected_lex_error_text(oracle.error)
    assert fingerprint(bad) == (
        "str", LEX_ERROR_TYPE_NAME, want_text,
        oracle.error.line, oracle.error.column, None,
    ), f"want LEX_ERROR {want_text!r} at {oracle.error}, got {bad}"
    end_line, end_column = position_after(bad.line, bad.column, bad.value)
    assert fingerprint(eof) == (
        "TokenType", TokenType.EOF, "", end_line, end_column, None,
    ), f"the stream did not end just after the LEX_ERROR: {eof}"


def check_restores_everywhere(
    grammar: TokenGrammar,
    source: str,
    rng: random.Random | None = None,
    picks: int = 3,
) -> int:
    """Snapshot before every token, then restore some snapshots (all of them,
    last to first, or ``picks`` random ones) and check that the stream from
    each is the same again. Returns the number of restores checked."""
    lx = GrammarLexer(source, grammar)
    snaps: list[LexerSnapshot] = []
    first: list[Token] = []
    for _ in range(len(lx._source) + 2):
        snaps.append(lx.snapshot())
        token = lx.next_token()
        first.append(token)
        if token.type == TokenType.EOF:
            break
    order = list(range(len(snaps) - 1, -1, -1))
    if rng is not None:
        rng.shuffle(order)
        order = order[:picks]
    for index in order:
        lx.restore(snaps[index])
        rest = pull_until_eof(lx)
        assert fingerprints(rest) == fingerprints(first[index:]), (
            f"from token {index}:\n got  {rest}\n want {first[index:]}"
        )
    return len(order)


# ---------------------------------------------------------------------------
# Inputs
# ---------------------------------------------------------------------------

# Printable punctuation, digits and letters, plus the characters a lexer is
# most likely to treat inconsistently: control and Unicode whitespace
# (form feed, vertical tab, NUL, DEL, no-break space, line separator, BOM),
# accented, CJK and astral characters.
_MUTATION_ALPHABET = (
    " \t\n\r/\\'\"`{}()[]<>$#@!?%^&*-+=|~,.;:0123456789aZ_"
    "\f\v\x00\x7f\u00a0\u2028\ufeff\u00e9\u4e2d\U0001f600"
)


def mutate(rng: random.Random, source: str) -> str:
    """Return ``source`` with a few random edits: insertions, deletions,
    duplications and truncation. Mutations reach the failure paths (a
    stray character, an unterminated literal) that valid inputs never do."""
    chars = list(source)
    for _ in range(rng.randint(1, 4)):
        choice = rng.randrange(4)
        at = rng.randint(0, len(chars))
        if choice == 0:
            chars.insert(at, rng.choice(_MUTATION_ALPHABET))
        elif choice == 1 and chars:
            del chars[min(at, len(chars) - 1)]
        elif choice == 2 and chars:
            end = min(len(chars), at + rng.randint(1, 8))
            chars[at:at] = chars[at:end]
        else:
            chars = chars[: max(at, 1)]
    return "".join(chars)


def harvest_corpus(limit_chars: int = 600) -> dict[str, list[str]]:
    """Source files from every ``code/grammars/<lang>/corpus`` tree, keyed
    by ``<lang>``, each cut to ``limit_chars`` characters. Metadata files
    (``.json``, ``.expect``, ``.cite``) are not source and are left out."""
    found: dict[str, list[str]] = {}
    if not GRAMMARS_DIR.is_dir():
        return found
    for path in sorted(GRAMMARS_DIR.glob("*/corpus/**/*")):
        if not path.is_file() or path.suffix in (".json", ".expect", ".cite"):
            continue
        try:
            text = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            continue
        lang = path.relative_to(GRAMMARS_DIR).parts[0]
        found.setdefault(lang, []).append(text[:limit_chars])
    return found


def harvest_test_strings(max_len: int = 400) -> dict[str, list[str]]:
    """String literals from the tests of every Python ``*-lexer`` package,
    keyed by the package name without ``-lexer`` (``javascript``, ``css``,
    ...). Those tests feed their language's lexer real snippets, which makes
    them good, language-shaped inputs for the grammar of the same name."""
    found: dict[str, list[str]] = {}
    for tests_dir in sorted(PYTHON_PACKAGES_DIR.glob("*-lexer/tests")):
        lang = tests_dir.parent.name.removesuffix("-lexer")
        seen: set[str] = set()
        for path in sorted(tests_dir.glob("*.py")):
            try:
                tree = ast.parse(path.read_text(encoding="utf-8"))
            except (OSError, SyntaxError, UnicodeDecodeError, ValueError):
                continue
            for node in ast.walk(tree):
                if (
                    isinstance(node, ast.Constant)
                    and isinstance(node.value, str)
                    and 2 <= len(node.value) <= max_len
                    and node.value not in seen
                ):
                    seen.add(node.value)
        if seen:
            found[lang] = sorted(seen)
    return found
