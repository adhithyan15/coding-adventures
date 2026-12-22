"""Re-lexing on mismatch: the bookkeeping of a lazy parse (F12)
=============================================================

A parser built with ``GrammarParser.with_lexer`` pulls tokens from a lexer
as it goes (``token_source.py``). When the grammar expects token ``T``,
finds ``U``, and a relex rule says ``T from U in mode M``, the parser reads
that token again in mode ``M``; if that gives a ``T`` the parse goes on, and
the tokens after it are re-read as the parser reaches them
(``code/specs/F12-parser-driven-lexical-goals.md``).

This module holds the state that keeps that sound. The parser's lazy
methods (in ``grammar_parser.py``) drive it.

Three pieces of bookkeeping
---------------------------

::

    undo log   every accepted re-read, newest last. An element that fails
               undoes the re-reads made while it was tried, newest first;
               so does every lookahead, a separator whose element does not
               follow, and a left-recursion growth attempt that does not
               grow.
    memo       each finished entry records the highest token index its
               computation looked at (its *examined* mark), lookahead
               included. Accepting a re-read of token p moves the entries
               that looked at p or later into the undo record (the stash);
               undoing it drops the entries computed from the new tokens and
               puts the stashed ones back, because the old tokens are back
               exactly. Entries still being computed (left-recursion guards
               and growing seeds) are never moved: the recursion relies on
               them.
    work       one counter for everything done after the first re-read,
               capped by the budget below; past it the parse fails closed.

Why buckets
-----------

Each re-read must cost what it changes, not what exists. Finished entries
are therefore filed in *buckets* by their examined mark, and accepting a
re-read of token p visits only the buckets at or past p::

    examined:  0    1    2      3    4
    bucket:    {a}  {}   {b,c}  {}   {d}      take_from(3) visits 4, 3

(A scan of the whole memo per re-read made valid input with one correction
per statement quadratic: 16 s for 16,000 statements in the TypeScript
port's first draft.) A bucket may hold stale references, to entries since
removed or filed again elsewhere; they are skipped, and visiting them is
charged.

Two limits
----------

Going over either fails the parse closed with a parse error, never a guess::

    attempts   RELEX_CAP_FACTOR × (relexable tokens seen) + RELEX_CAP_BASE
    work       RELEX_WORK_FACTOR × rules × (tokens seen)
                 + RELEX_CHAR_FACTOR × (characters seen) + RELEX_WORK_BASE

Once anything was re-read, every element match, memo hit, skipped newline,
token lexed (plus its characters), reading reused, override moved, memo
bucket visited, memo entry moved, stale-seed check and node-position walk
step is charged. Charging every step, not the steps one review found
expensive, is what bounds paths nobody has found yet. Work before the first
re-read is not charged: it is the ordinary packrat parse every token-list
parser does too.

Lookahead
---------

A lookahead's re-reads are undone with it, so ``&(X)`` succeeds when the
token COULD be re-read as X, even if the stream the parse keeps does not
have X there; ``!(X)`` fails in the same case. Grammar authors should not
use a positive lookahead as a guard that a security decision depends on.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any

from lang_parser.token_source import LexerTokenSource, RelexUndo

# Re-read attempts are capped at RELEX_CAP_FACTOR × (relexable tokens seen)
# + RELEX_CAP_BASE (spec F12 §7).
RELEX_CAP_FACTOR = 4
RELEX_CAP_BASE = 64

# The work budget is RELEX_WORK_FACTOR × rules × (tokens seen) +
# RELEX_CHAR_FACTOR × (characters seen) + RELEX_WORK_BASE (spec F12 §7).
# Ordinary code costs a small multiple of rules × tokens, so the factor
# leaves a wide margin; the character term keeps a file with one huge
# comment parseable now that re-lexing is charged by the character.
RELEX_WORK_FACTOR = 16
RELEX_CHAR_FACTOR = 8
RELEX_WORK_BASE = 1 << 20


@dataclass(frozen=True)
class RelexStats:
    """The F12 accounting of a lazy parse.

    All zero for a parser over a token list. Deterministic, so tests assert
    on it instead of on wall-clock time.

    Attributes:
        attempts: Re-read attempts (each peek counts, fitting or not).
        work: Work charged since the first attempt (0 if there was none).
        budget: The work budget at the input size seen.
    """

    attempts: int = 0
    work: int = 0
    budget: int = 0


# A memo key, as the parser's memo dict uses it: (rule name, start index).
MemoKey = tuple[str, int]
# A memo value: (children or None for a failure, end index).
MemoValue = tuple[Any, int]


@dataclass
class RelexEntry:
    """One accepted re-read: how to undo it in the source, and the memo
    entries it made stale, to put back when it is undone.

    Each stashed item is ``(key, value, examined)``.
    """

    undo: RelexUndo
    stash: list[tuple[MemoKey, MemoValue, int]]


class LazyState:
    """Everything a lazy parse adds to ``GrammarParser``.

    The memo itself stays the parser's ``(rule, pos) -> (children, end)``
    dict; this object keeps the side tables that say which entries are
    finished, how far each looked, and how to undo re-reads.

    Invariant: a memo key is in ``state`` exactly when its entry is
    finished. A key in the memo but not in ``state`` is still being computed
    (a left-recursion guard or a growing seed) and is never moved.
    """

    def __init__(
        self,
        source: LexerTokenSource[Any],
        alts: dict[str, dict[str, str]],
        rule_count: int,
    ) -> None:
        self.source = source
        # target kind -> {from kind: mode}: one hashed lookup per mismatch.
        self.alts = alts
        self.rule_count = max(rule_count, 1)
        # key -> examined mark, for finished entries.
        self.state: dict[MemoKey, int] = {}
        # buckets[e]: references (key) filed with examined mark e. A
        # reference is live only while state[key] == e.
        self.buckets: list[list[MemoKey]] = []
        # For a left-recursive rule still growing: key -> (mark, log length
        # when marked). See note_hit and stale_seed.
        self.seed: dict[MemoKey, tuple[int, int]] = {}
        self.log: list[RelexEntry] = []
        self.attempts = 0
        # work: the parser's own work since the first re-read;
        # work_before: the source's work before it, which the budget
        # leaves out.
        self.work = 0
        self.work_before = 0
        # The highest token index the computation in progress looked at.
        self.cur = 0
        # Test knob (see GrammarParser._relex_conservative_memo).
        self.conservative = False

    # -- the two limits --------------------------------------------------------

    def spent(self) -> int:
        """The work charged since the first re-read."""
        return self.work + (self.source.work_count() - self.work_before)

    def budget(self) -> int:
        """The work budget at the input size seen so far."""
        return (
            RELEX_WORK_FACTOR * self.rule_count * self.source.tokens_seen()
            + RELEX_CHAR_FACTOR * self.source.chars_seen()
            + RELEX_WORK_BASE
        )

    def attempt_limit(self) -> int:
        """The re-read attempt cap at the input size seen so far."""
        return RELEX_CAP_FACTOR * self.source.relexable_count() + RELEX_CAP_BASE

    def stats(self) -> RelexStats:
        return RelexStats(
            attempts=self.attempts,
            work=self.spent() if self.attempts > 0 else 0,
            budget=self.budget(),
        )

    # -- filing and moving memo entries ----------------------------------------

    def file(self, key: MemoKey, examined: int) -> None:
        """Record a finished memo entry's examined mark and file it in its
        bucket."""
        self.state[key] = examined
        buckets = self.buckets
        while len(buckets) <= examined:
            buckets.append([])
        buckets[examined].append(key)

    def take_from(
        self, index: int, memo: dict[MemoKey, MemoValue]
    ) -> tuple[list[tuple[MemoKey, MemoValue, int]], int]:
        """Remove from the memo, and return, the finished entries that
        looked at ``index`` or later, with the work done (buckets and
        references visited).

        An entry is taken only from the bucket its state names, so a stale
        reference (to an entry removed since, or filed again elsewhere) is
        skipped.
        """
        taken: list[tuple[MemoKey, MemoValue, int]] = []
        work = 0
        state = self.state
        buckets = self.buckets
        for at in range(len(buckets) - 1, index - 1, -1):
            work += 1
            for key in buckets[at]:
                work += 1
                if state.get(key) == at:
                    del state[key]
                    taken.append((key, memo.pop(key), at))
        del buckets[index:]
        return taken, work

    def put_back(
        self, item: tuple[MemoKey, MemoValue, int], memo: dict[MemoKey, MemoValue]
    ) -> None:
        """Restore a stashed memo entry: the old tokens are back exactly, so
        its result is right again. Whatever the memo held for that key goes
        (rollback has already removed every entry computed from the undone
        tokens, so there should be nothing; this keeps one entry per key
        whatever happens)."""
        key, value, examined = item
        memo[key] = value
        self.file(key, examined)

    def wipe(self, memo: dict[MemoKey, MemoValue]) -> None:
        """Test knob only: drop EVERY finished memo entry, keeping those
        still being computed.

        Shares no code with take_from, put_back or the buckets. Always
        sound (a memo is only a cache), so a test can compare the precise
        invalidation with it: any difference in a parse's result is a memo
        entry kept or restored when it should not have been.
        """
        for key in list(memo):
            if key in self.state:
                del memo[key]
        self.state.clear()
        self.buckets.clear()

    # -- left-recursion seeds --------------------------------------------------

    def note_hit(self, key: MemoKey) -> None:
        """Record that a memo hit on ``key`` looked as far as the entry did.

        A key still in progress belongs to an ancestor rule. While that
        ancestor is a left-recursive rule growing its match, the key holds
        its current seed, and a hit returns the seed's tree: the caller now
        depends on every token the seed looked at, exactly as for a finished
        entry. That is easy to miss, because the ancestor's own mark covers
        those tokens too, but the caller's entry is filed on its own and can
        outlive the ancestor's attempt::

            a = & ( a ) b X | Y Z ;    b = a ;

        ``b``, first computed inside ``a``'s growth, hits ``a``'s seed
        ``Y Z`` and ends after ``Z``. Filed with a mark of its own start
        only, ``b`` would survive a later re-read of ``Z`` as ``Q``, and be
        replayed with a tree whose ``Z`` is now a ``Q``, which no rule
        derives. With the seed's mark (``mark_seed``), the re-read takes
        ``b`` too. (Before the first seed there is nothing to depend on: the
        hit fails whatever the tokens are.)
        """
        mark = self.state.get(key)
        if mark is None:
            seed = self.seed.get(key)
            mark = seed[0] if seed is not None else -1
        if mark > self.cur:
            self.cur = mark

    def mark_seed(self, key: MemoKey, mark: int) -> None:
        """Record how far the seed of a growing left-recursive rule looked,
        before a growth attempt re-runs the body."""
        self.seed[key] = (mark, len(self.log))

    def clear_seed(self, key: MemoKey) -> None:
        """The rule stopped growing; it has no seed any more."""
        self.seed.pop(key, None)

    def stale_seed(self, key: MemoKey) -> tuple[bool, int]:
        """Whether a hit on ``key`` would return a seed built from tokens
        re-read since, and the work done checking (one per log entry).

        ``key`` is a left-recursive rule growing its match, and the growth
        attempt in progress re-read a token the seed looked at. Its tree
        would then mix two readings of the stream::

            c = & ( c ) b Z | Y Z ;    b = & ( b ) c Q Q | Y Q ;

        On ``yzzz``, ``c``'s seed is ``Y Z``. Growing ``c`` calls ``b``,
        whose own seed ``Y Q`` re-reads that ``Z`` as ``Q``, and growing
        ``b`` then hits ``c``'s seed: ``c(Y, Z)`` over a token that is now a
        ``Q``, which ``c`` cannot derive. The seed cannot be recomputed in
        place (the growth loop holds its key), so the hit fails instead, as
        a hit on a rule's own start does before its first seed. Failing can
        only lose a parse, never accept a wrong tree; and the failure itself
        depends on the re-read, which the caller's mark (raised by
        ``note_hit``) records.

        Every element the growth attempt runs was entered after the seed was
        marked, so it can only undo re-reads above the logged length: the
        entries there are exactly the attempt's re-reads still in effect.
        """
        if key in self.state:
            return False, 0  # a finished entry: invalidation keeps it current
        seed = self.seed.get(key)
        if seed is None:
            return False, 0  # no seed yet: the hit fails whatever the tokens are
        mark, since = seed
        work = 0
        for entry in self.log[min(since, len(self.log)) :]:
            work += 1
            if entry.undo.index <= mark:
                return True, work
        return False, work
