"""Tokens on demand, re-readable in another lexer mode (F12)
==========================================================

The classic pipeline lexes the whole file, then parses the token list. That
forces the lexer to guess, before the parser has seen anything, how to read
tokens whose meaning depends on the grammar's position. In ECMAScript ``/``
after ``)`` is usually division, but in ::

    if (ok) /re/.test(s)

it starts a regular expression. F12 lets the parser correct the guess
(``code/specs/F12-parser-driven-lexical-goals.md`` §3): a token source hands
the parser one token at a time, and when the grammar expects a token the
guess did not produce, the parser asks the source to read that token again
in another lexer mode.

The model
---------

The token stream is a pure function of the source text and an *override
map* from token index to lexer mode::

    token[i] = lex one token from the state after token[i-1],
               in mode override[i] (or the active mode when unset)

The buffer below is only a cache of that function, filled lazily as the
parser reads. Re-reading token ``i`` in mode ``M`` is three steps:

1. set ``override[i] = M`` and drop the overrides after ``i`` (they named
   tokens of the old stream, which no longer exists);
2. rewind the lexer to its state before token ``i``;
3. drop the cached tokens from ``i`` on; they refill lazily.

Undoing a re-read puts the old override entries back and does 2 and 3
again. Lexing is deterministic, so the old tokens come back exactly and are
never stored: an undo record holds only override entries::

    tokens     a  /b/  c  EOF          override {}
    relex 1    a  /    b  /  c  EOF    override {1: div}
    undo       a  /b/  c  EOF          override {}

Where the stream ends
---------------------

The stream ends at the first EOF *or LEX_ERROR*. Text the lexer cannot read
becomes a LEX_ERROR token, and the lexer then answers EOF forever (F12 phase
1). That EOF is not the end of the input, so this source never hands it out:
the LEX_ERROR is the last token, and since no grammar element consumes one,
a parse can never finish on the stopped EOF.

Memory and work
---------------

Rewinding needs the lexer's state from before token ``i``. Snapshots are
kept only for tokens that may be re-read (a kind named in some rule's
``from`` list) and for tokens that already were; with no relex rules the
lexer is never asked for one. Each reading of such a token is cached by
mode, with the lexer state after it (the *reading cache*), so retrying a
position never redoes the lexer's work there: a megabyte of whitespace
before the token is skipped once.

Everything the source does that grows with the input is counted in
``work_count``, for the parser's work budget: each token lexed costs one
plus the characters it consumed, each reading reused one, each override
entry moved one. A source cannot hide work from the budget.

Dependencies
------------

The source drives any lexer with ``snapshot``, ``restore``, ``next_token``
and ``offset`` (the ``ResumableLexer`` protocol); the shared
``lexer.GrammarLexer`` is one. Nothing here names a language.

One lexer, one source, from the start
-------------------------------------

The model above assumes the stream starts at the start of the input and
that only this source moves the lexer. A lexer handed over part-way through
(say, left there by an earlier parse that failed) would make every index
here name the wrong token, and a parse could succeed on a *suffix* of the
input: ``"evil admin 42 ok"`` accepted as ``42 ok``. A lexer shared by two
sources would have its state moved under each of them. So the constructor
refuses both (``LexerInUseError``): the lexer's offset must be 0, and the
lexer is *claimed*, once, for the life of the lexer object.

The claim stops a second source, but not the caller, who still holds the
lexer and could call ``next_token`` on it between ``with_lexer`` and
``parse()``, or during the parse. So the source also knows where the lexer
should be: an *expected offset*, 0 at the start, the token's end after
each token lexed, and the saved offset whenever it restores a state (every
saved state is stored with its offset). Before lexing from the lexer's
current state, or snapshotting it, the source checks the lexer is there,
and a lexer moved by anything else ends the parse (``TokenSourceError``,
which the parser reports as ``LexerFailedError``). The check is by offset:
a caller that moves the lexer and puts it back exactly changes nothing the
parse can see.

The claim is kept here, in a table keyed by the lexer's identity that holds
it only weakly, rather than as an attribute written onto the lexer: the
source never mutates an object it was lent, and a lexer cannot make itself
look unclaimed by overriding attribute access. The table grants nothing; it
can only refuse. Its one requirement is that the lexer support weak
references, which every ordinary Python class does.

A source that failed stays failed
---------------------------------

An error part-way through an operation can leave the lexer, the buffer
and the overrides out of step: a lexer that raises in the middle of a peek
would otherwise leave the lexer at the peeked token, and the next read
would repeat part of the input (the TypeScript port's review, #22384). So
the first error any public method raises is kept, and every later call
raises ``TokenSourceError`` naming it. A peek also puts the lexer back in a
``finally``, so even the failing call leaves it where it was.
"""

from __future__ import annotations

import threading
import weakref
from bisect import bisect_left
from collections.abc import Callable, Iterable
from dataclasses import dataclass
from typing import Protocol

from lexer import Token, TokenType

# The type name of a token the lexer could not read (``lexer``'s
# ``LEX_ERROR_TYPE_NAME``; a test pins the two together).
LEX_ERROR_TYPE_NAME = "LEX_ERROR"


class ResumableLexer[S](Protocol):
    """The lexer contract a lazy ``GrammarParser`` needs (F12).

    A narrow interface, so the parser never depends on a concrete lexer and
    tests can inject anything else. ``lexer.GrammarLexer`` satisfies it with
    ``S = LexerSnapshot``.
    """

    def snapshot(self) -> S:
        """Record everything the next token depends on."""
        ...

    def restore(self, state: S) -> None:
        """Return to a state ``snapshot()`` produced."""
        ...

    def next_token(self, mode: str | None = None) -> Token:
        """Lex one token, in ``mode`` instead of the active one if given."""
        ...

    @property
    def offset(self) -> int:
        """The source position the next token starts from.

        Lexing must not move it backwards: the token source charges each
        token by how far it moved. That charge is the true cost only if
        lexing a token after a ``restore`` does no more hidden work than
        lexing it the first time did, so an implementation must not repeat
        a long scan on a rewind (``GrammarLexer`` caches each scan's outcome
        by position and pattern group; see its ``scan_count``).
        """
        ...


class TokenSourceError(Exception):
    """The lexer failed, or broke the ``ResumableLexer`` contract.

    The parser turns it into ``LexerFailedError``. It is deliberately not a
    ``GrammarParseError``: a lexer failure must end the parse, never be
    mistaken for "this rule did not match".
    """


class LexerInUseError(ValueError):
    """The lexer given to a ``LexerTokenSource`` (or to
    ``GrammarParser.with_lexer``) is not fresh: it is not at the start of
    its input, or another token source has already claimed it.

    Raised by the constructor, before anything is lexed. Build a new lexer
    for each lazy parse.
    """


# Lexers claimed by a token source, by identity, held weakly: an entry goes
# away with its lexer, so an id is never mistaken for a dead lexer's. See
# "One lexer, one source" above. The lock makes check-and-claim one step
# when sources are built on several threads.
_CLAIMED: weakref.WeakValueDictionary[int, object] = weakref.WeakValueDictionary()
_CLAIM_LOCK = threading.Lock()


def _claim(lexer: object) -> None:
    """Claim ``lexer`` for one token source, or raise ``LexerInUseError``."""
    with _CLAIM_LOCK:
        if _CLAIMED.get(id(lexer)) is lexer:
            raise LexerInUseError(
                "the lexer is already used by another token source; "
                "build a new lexer for each lazy parse"
            )
        try:
            _CLAIMED[id(lexer)] = lexer
        except TypeError as exc:  # no weak references (``__slots__``)
            raise LexerInUseError(
                f"the lexer cannot be claimed: {exc}"
            ) from exc


@dataclass(frozen=True)
class RelexUndo:
    """What undoing one accepted re-read needs.

    Attributes:
        index: The token index that was re-read.
        saved: The override entries ``(index, mode)`` that were live at or
            after ``index`` before the re-read, in index order.
    """

    index: int
    saved: tuple[tuple[int, str], ...]


# ---------------------------------------------------------------------------
# Token kinds
# ---------------------------------------------------------------------------


def token_type_name(token: Token) -> str:
    """The token's type as a string, for enum and string types alike."""
    return token.type if isinstance(token.type, str) else token.type.name


def is_lex_error(token: Token) -> bool:
    """True if ``token`` is a LEX_ERROR, which no element may consume."""
    return token_type_name(token) == LEX_ERROR_TYPE_NAME


def is_eof(token: Token) -> bool:
    """True if ``token`` is an end of input (by type name)."""
    return token_type_name(token) == "EOF"


def token_has_type(token: Token, name: str) -> bool:
    """Whether ``token`` is a token of kind ``name``.

    Exactly the rule ``GrammarParser`` uses to match a token reference, and
    none of its side effects: the type name first, then the built-in
    ``TokenType`` of that name. A LEX_ERROR is never of any kind.
    """
    if is_lex_error(token):
        return False
    if token_type_name(token) == name:
        return True
    member = TokenType.__members__.get(name)
    return member is not None and token.type == member


# ---------------------------------------------------------------------------
# The source
# ---------------------------------------------------------------------------


class LexerTokenSource[S]:
    """The token source that lexes lazily with a ``ResumableLexer``.

    The parser reads ``tokens`` (the buffer) directly; only the methods
    below change it, always in place, so the parser's reference stays
    valid.

    Args:
        lexer: A lexer at the start of its input (``offset == 0``), used by
            nothing else. The source claims it for good, and checks before
            each lex that the lexer's offset is where it left it; a lexer
            moved by anything else is a ``TokenSourceError``.
        relexable: Token kinds a relex rule may re-read (the union of every
            rule's ``from`` list).

    Raises:
        LexerInUseError: The lexer is not at offset 0, or another source
            has already claimed it.
        TokenSourceError: The lexer failed while its offset was read.
    """

    def __init__(self, lexer: ResumableLexer[S], relexable: Iterable[str]) -> None:
        self._lexer = lexer
        # The first error a public method raised; see "A source that failed
        # stays failed" above.
        self._broken: BaseException | None = None
        # True while a public method runs, to refuse a call from inside one
        # (a lexer or hook that holds this source and calls back in).
        self._active = False
        # Fresh lexers only (see "One lexer, one source" above). The offset
        # is checked first, so a refused lexer is left unclaimed.
        at = self._offset()
        if at != 0:
            raise LexerInUseError(
                f"the lexer is not at the start of its input (offset {at}); "
                "build a new lexer for each lazy parse"
            )
        _claim(lexer)
        # Where the lexer should be; see "One lexer, one source" above.
        self._expected = 0
        # A set of names: whether a token may be re-read is one hashed
        # lookup of its kind, however many kinds the rules name.
        self._relexable = frozenset(relexable)
        # token[i] for i < len(tokens).
        self.tokens: list[Token] = []
        # The lexer state before token i, with its offset, for tokens that
        # may be re-read (or were); None elsewhere. Truncated with the
        # buffer.
        self._snapshots: list[tuple[S, int] | None] = []
        # The override map as two parallel lists sorted by token index, so
        # "the overrides from i on" is a binary search and a truncation, not
        # a scan. (A dict plus a scan made every re-read cost O(overrides):
        # quadratic on a file with one correction per statement.)
        self._override_at: list[int] = []
        self._override_mode: list[str] = []
        # readings[i]: the readings already lexed at index i, by mode:
        # mode -> (token, state after it, offset after it). A reading
        # depends only on the state before i, which changes only when an
        # override before i does, so they survive a truncation at i and are
        # dropped past it. Keyed by mode, finding one is a hashed probe: a
        # list searched by mode cost O(modes tried at i) per attempt,
        # uncharged, and a grammar can declare thousands of modes (the
        # second security review).
        self._readings: list[dict[str | None, tuple[Token, S, int]]] = []
        # Index of the token that ends the stream (EOF or LEX_ERROR), or -1.
        self._terminal = -1
        self._work = 0
        self._char_high = 0
        self._high_water = 0
        self._relexable_seen = 0

    # -- what the parser's limits are sized by -----------------------------

    def relexable_count(self) -> int:
        """Distinct token indexes seen whose kind may be re-read (sizes the
        attempt cap)."""
        return self._relexable_seen

    def tokens_seen(self) -> int:
        """One past the highest token index ever lexed (sizes the budget)."""
        return self._high_water

    def chars_seen(self) -> int:
        """The furthest source offset lexed (sizes the budget too)."""
        return self._char_high

    def work_count(self) -> int:
        """Work so far: tokens lexed plus the characters they consumed,
        readings reused and override entries moved."""
        return self._work

    # -- reading -------------------------------------------------------------

    def token_at(self, index: int) -> Token:
        """The token at ``index``, lexing up to it; past the end, the token
        that ended the stream (EOF or LEX_ERROR)."""
        return self._guard(self._token_at, index)

    def fill(self, index: int) -> None:
        """Lex until the buffer holds ``index`` or the stream has ended."""
        self._guard(self._fill, index)

    def peek_at(self, index: int, mode: str) -> Token | None:
        """What ``relex_at(index, mode)`` would produce, changing nothing.

        A parser tries a reading with this first and commits with
        ``relex_at`` only if it fits, so a reading that does not fit costs
        one token. None if token ``index`` cannot be re-read.
        """
        return self._guard(self._peek_at, index, mode)

    def relex_at(self, index: int, mode: str) -> RelexUndo | None:
        """Read token ``index`` again in ``mode``; later tokens refill
        lazily. None if it cannot be re-read."""
        return self._guard(self._relex_at, index, mode)

    def undo(self, record: RelexUndo) -> None:
        """Undo a ``relex_at``. Records must be undone newest first."""
        self._guard(self._undo, record)

    # -- internals -------------------------------------------------------------

    def _guard[R](self, operation: Callable[..., R], *args: object) -> R:
        """Run one public operation. After any error the source is broken
        for good: every later call raises ``TokenSourceError`` naming the
        first error.

        Every exception counts, ``RecursionError`` and ``KeyboardInterrupt``
        included: any of them can stop an operation half done. The first
        one itself propagates unchanged, and the buffer is emptied in place,
        so the parser, which reads ``tokens`` directly, falls through to
        ``fill`` and gets the error too.

        A call made while another one runs (a lexer that calls back into its
        own source) is refused and breaks the source: it would change the
        buffer under the outer call.
        """
        if self._broken is not None:
            first = self._broken
            raise TokenSourceError(
                "the token source failed earlier and cannot be used again "
                f"({type(first).__name__}: {first})"
            ) from first
        if self._active:
            reentrant = TokenSourceError(
                "the token source was called again while a call was running"
            )
            self._broken = reentrant
            del self.tokens[:]
            raise reentrant
        self._active = True
        try:
            result = operation(*args)
        except BaseException as exc:
            if self._broken is None:  # keep the first error
                self._broken = exc
            del self.tokens[:]
            raise
        finally:
            self._active = False
        if self._broken is not None:
            # Broken during this call, though it returned: a refused re-entry
            # that the lexer caught. What the call built is out of step.
            first = self._broken
            del self.tokens[:]
            raise TokenSourceError(
                "the token source failed during this call "
                f"({type(first).__name__}: {first})"
            ) from first
        return result

    def _token_at(self, index: int) -> Token:
        self._fill(index)
        return self.tokens[min(index, len(self.tokens) - 1)]

    def _fill(self, index: int) -> None:
        while len(self.tokens) <= index and self._terminal < 0:
            self._fill_one()

    def _peek_at(self, index: int, mode: str) -> Token | None:
        self._fill(index)
        before = self._snapshot_before(index)
        if before is None:
            return None
        # Lex the one token from the state before it, then put the lexer
        # back where filling left it (checked to be where it should be),
        # even if lexing raised.
        self._check_unmoved()
        resume = self._call(self._lexer.snapshot)
        resume_at = self._expected
        self._restore(*before)
        try:
            return self._lex(index, mode, cache=True)
        finally:
            self._restore(resume, resume_at)

    def _relex_at(self, index: int, mode: str) -> RelexUndo | None:
        self._fill(index)
        if self._snapshot_before(index) is None:
            return None
        saved = self._cut_overrides_from(index)
        # Every override at or after index is gone, so appending keeps the
        # lists sorted.
        self._override_at.append(index)
        self._override_mode.append(mode)
        self._truncate(index)
        self._fill(index)
        return RelexUndo(index=index, saved=saved)

    def _undo(self, record: RelexUndo) -> None:
        self._cut_overrides_from(record.index)
        self._work += len(record.saved)
        for at, mode in record.saved:
            self._override_at.append(at)
            self._override_mode.append(mode)
        self._truncate(record.index)

    @staticmethod
    def _call[R](fn: Callable[..., R], *args: object) -> R:
        """Call into the lexer; any failure becomes ``TokenSourceError``.

        ``RecursionError`` passes through unchanged, as it does from a
        parser over a token list.
        """
        try:
            return fn(*args)
        except RecursionError:
            raise
        except Exception as exc:
            raise TokenSourceError(f"{type(exc).__name__}: {exc}") from exc

    def _offset(self) -> int:
        """The lexer's offset, checked: a bad value would break the
        accounting."""
        at: object = self._call(getattr, self._lexer, "offset")
        if type(at) is not int or at < 0:
            raise TokenSourceError(
                f"ResumableLexer.offset returned {at!r}, not an int >= 0"
            )
        return at

    def _restore(self, state: S, at: int) -> None:
        """Put the lexer in a saved state; ``at`` is its offset there."""
        self._call(self._lexer.restore, state)
        self._expected = at

    def _check_unmoved(self) -> int:
        """The lexer's offset, which must be where this source left it.

        Raises:
            TokenSourceError: Something else moved the lexer.
        """
        at = self._offset()
        if at != self._expected:
            raise TokenSourceError(
                "the lexer was moved by something other than its token source "
                f"(offset {at}, expected {self._expected}); build a new lexer "
                "for each lazy parse and use it for nothing else"
            )
        return at

    def _is_relexable(self, token: Token) -> bool:
        """Whether a relex rule may re-read ``token``: one set lookup.

        The same answer as asking ``token_has_type(token, kind)`` for every
        relexable kind, at O(1) instead of O(kinds) per token lexed. A
        LEX_ERROR is of no kind. Any other token is of kind ``name`` exactly
        when its type name is ``name``: a string type is its own name, and
        ``TokenType`` is a plain ``Enum`` with no aliases, so the only member
        a token can equal is the one its ``.name`` gives (a test pins that).
        """
        return not is_lex_error(token) and token_type_name(token) in self._relexable

    def _lex(self, at: int, mode: str | None, cache: bool) -> Token:
        """Lex token ``at`` in ``mode`` from the lexer's current state, which
        must be the state before token ``at``.

        A cached reading costs one unit; lexing costs one unit plus the
        characters consumed. Readings of tokens that may be re-read, and
        every reading when ``cache`` is set, are cached.
        """
        if at < len(self._readings):
            known = self._readings[at].get(mode)
            if known is not None:
                token, after, after_at = known
                self._restore(after, after_at)
                self._work += 1
                return token
        start = self._check_unmoved()
        token = self._call(self._lexer.next_token, mode)
        end = self._offset()
        if end < start:
            raise TokenSourceError(
                f"ResumableLexer.offset moved backwards while lexing ({start} -> {end})"
            )
        # Charged by characters consumed. A scan that read further and
        # failed is not visible here; GrammarLexer's scan cache makes it a
        # one-off per position and pattern group (charging what a scan
        # examined is spec F13).
        self._work += 1 + (end - start)
        self._expected = end
        if end > self._char_high:
            self._char_high = end
        if cache or self._is_relexable(token):
            after = self._call(self._lexer.snapshot)
            while len(self._readings) <= at:
                self._readings.append({})
            self._readings[at][mode] = (token, after, end)
        return token

    def _fill_one(self) -> None:
        """Lex one more token onto the buffer."""
        at = len(self.tokens)
        mode = self._mode_at(at)
        # The state before the token, kept only if it may be re-read: with
        # no relex rules nothing ever is, and the lexer is never asked.
        keep = bool(self._relexable) or mode is not None
        before: tuple[S, int] | None = None
        if keep:
            # A state is saved only once the lexer is checked to be where
            # this source left it; _lex checks again before lexing.
            at_start = self._check_unmoved()
            before = (self._call(self._lexer.snapshot), at_start)
        token = self._lex(at, mode, cache=mode is not None)
        relexable = self._is_relexable(token)
        if relexable or mode is not None:
            while len(self._snapshots) <= at:
                self._snapshots.append(None)
            self._snapshots[at] = before
        if at >= self._high_water:
            self._high_water = at + 1
            if relexable:
                self._relexable_seen += 1
        # EOF ends the stream, and so does a LEX_ERROR: what the lexer
        # returns after one is a stopped EOF, not the end of the input.
        if is_eof(token) or is_lex_error(token):
            self._terminal = at
        self.tokens.append(token)

    def _snapshot_before(self, index: int) -> tuple[S, int] | None:
        """The state before a token that may be re-read, with its offset,
        or None."""
        if index < len(self.tokens) and index < len(self._snapshots):
            return self._snapshots[index]
        return None

    def _truncate(self, index: int) -> None:
        """Rewind to the state before token ``index`` and drop the tokens
        from there on. Readings at ``index`` stay valid; those past it do
        not."""
        self._fill(index)
        before = self._snapshot_before(index)
        if before is None:  # pragma: no cover - only via a broken invariant
            raise TokenSourceError("relex: no lexer state before the token")
        self._restore(*before)
        del self.tokens[index:]
        del self._snapshots[index:]
        del self._readings[index + 1 :]
        if self._terminal >= index:
            self._terminal = -1

    def _mode_at(self, index: int) -> str | None:
        """The mode token ``index`` is read in: its override, or None."""
        k = bisect_left(self._override_at, index)
        if k < len(self._override_at) and self._override_at[k] == index:
            return self._override_mode[k]
        return None

    def _cut_overrides_from(self, index: int) -> tuple[tuple[int, str], ...]:
        """Remove and return the overrides at ``index`` and after, in order.

        Charged one unit per entry: uncharged, a walk that tried a re-read
        at every token below n live overrides cost O(n²) (the TypeScript
        port's fourth security review).
        """
        k = bisect_left(self._override_at, index)
        cut = tuple(zip(self._override_at[k:], self._override_mode[k:], strict=True))
        del self._override_at[k:]
        del self._override_mode[k:]
        self._work += len(cut)
        return cut
