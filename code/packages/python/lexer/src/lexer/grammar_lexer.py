"""
Grammar-Driven Lexer — Tokenization from .tokens Files
=======================================================

The hand-written ``Lexer`` in ``tokenizer.py`` hardcodes which characters map
to which tokens. That works well for a single language, but what if you want
to tokenize Python *and* Ruby *and* JavaScript with the same codebase? You
would need to rewrite the character-dispatching logic for each language.

This module takes a different approach, inspired by classic tools like
`Lex <https://en.wikipedia.org/wiki/Lex_(software)>`_ and
`Flex <https://en.wikipedia.org/wiki/Flex_(lexical_analyser_generator)>`_.
Instead of hardcoding patterns in Python, we read token definitions from a
``.tokens`` file (parsed by the ``grammar_tools`` package) and use those
definitions to drive tokenization at runtime.

How It Works — The Big Picture
------------------------------

A ``.tokens`` file looks like this::

    NAME   = /[a-zA-Z_][a-zA-Z0-9_]*/
    NUMBER = /[0-9]+/
    PLUS   = "+"
    MINUS  = "-"

    keywords:
      if
      else

Each line defines a token: a name and a pattern. The pattern is either a
regex (``/.../.``) or a literal string (``"..."``). The ``grammar_tools``
package parses this file into a ``TokenGrammar`` object — a structured list
of ``TokenDefinition`` objects plus a keyword list.

The ``GrammarLexer`` takes that ``TokenGrammar`` and does the following:

1. **Compile** each token definition into a Python ``re.Pattern`` object.
   Literal patterns are escaped so that characters like ``+`` and ``*`` are
   treated as literal characters, not regex operators.

2. **At each position** in the source code, try each compiled pattern in
   order (first match wins). This is the "priority" mechanism — if two
   patterns could match at the same position, the one that appears first
   in the ``.tokens`` file wins.

3. **Emit a Token** with the matched type and value, using the same
   ``Token`` dataclass as the hand-written lexer. The token type is either
   a ``TokenType`` enum member (for backward compatibility with simple
   grammars) or a string (for extended grammars with custom token names
   like Starlark's 45+ token types).

Extended Format Support
-----------------------

Beyond simple token definitions, this lexer handles four extensions from
the ``.tokens`` format:

1. **Skip patterns** (``skip:`` section): Patterns that are matched and
   consumed without producing tokens. Used for comments and inline
   whitespace. These replace the hardcoded whitespace-skipping logic
   when present.

2. **Type aliases** (``-> TYPE`` suffix): When a token definition has an
   alias (e.g., ``STRING_DQ = /.../ -> STRING``), the emitted token uses
   the alias as its type. This lets the grammar reference ``STRING``
   while the tokens file handles the lexical complexity.

3. **Reserved keywords** (``reserved:`` section): Identifiers that are
   syntax errors. When the lexer matches a NAME and its value is in the
   reserved set, it raises a ``LexerError`` immediately.

4. **Indentation mode** (``mode: indentation``): Python-style significant
   whitespace. The lexer maintains an indentation stack and emits synthetic
   INDENT, DEDENT, and NEWLINE tokens. Brackets suppress indentation
   processing (implicit line joining).

Why Two Lexers?
---------------

The hand-written ``Lexer`` is the **reference implementation** — clear,
well-documented, and easy to step through in a debugger. The
``GrammarLexer`` is the **grammar-driven alternative** — flexible,
language-agnostic, and data-driven. Having both lets us:

- Verify correctness by comparing their outputs
- Demonstrate two fundamentally different approaches to the same problem
- Use the hand-written lexer for teaching and the grammar-driven one
  for production grammar work

One Token at a Time (F12)
-------------------------

``tokenize()`` lexes the whole source up front. For grammars in the standard
mode, ``GrammarLexer`` can also hand out tokens one by one with
``next_token(mode=None)``, record its state with ``snapshot()`` and go back
with ``restore()``. A parser uses that to re-read a token in another mode
when its first guess was wrong. Text that does not lex becomes a
``LEX_ERROR`` token instead of an exception, and ends the stream. See the
"F12" sections below for the details.
"""

from __future__ import annotations

import re
from collections.abc import Callable

from grammar_tools import TokenGrammar

from lexer.tokenizer import TOKEN_CONTEXT_KEYWORD, LexerError, Token, TokenType

# ---------------------------------------------------------------------------
# F12 — Resumable Lexing: Shared Vocabulary
# ---------------------------------------------------------------------------
#
# ``tokenize()`` lexes the whole file before the parser starts, so a wrong
# first guess about a context-dependent token (is ``/`` a regex or a
# division?) is baked into the stream. F12
# (``code/specs/F12-parser-driven-lexical-goals.md``) lets the *parser*
# correct the guess: its token source records a snapshot before a token, and
# when the grammar expects a different reading it restores the snapshot and
# lexes that one token in another mode::
#
#     source   a / b / c
#              ^ s = lx.snapshot(); lx.next_token()      -> NAME a
#                ^ t = lx.snapshot(); lx.next_token()    -> REGEX "/ b /" (guess)
#              lx.restore(t); lx.next_token("div")       -> SLASH "/"
#
# Phase 1 (this code) is the lexer half only: ``snapshot()``, ``restore()``,
# ``next_token(mode)``, ``offset`` and deferred LEX_ERROR tokens. The parser
# half (relex rules, the lazy token source) is phase 2.

LEX_ERROR_TYPE_NAME = "LEX_ERROR"
"""The ``type`` of the token ``next_token()`` returns for text it cannot lex.

It is a plain string type (like every custom grammar token name), so code
that compares ``token.type`` with ``TokenType`` members can never mistake it
for a NAME. Its value is the raw text: one character that no pattern of the
active group matches, or a whole reserved word. No consumer may treat it as
a real token: ``lang_parser.GrammarParser`` refuses it in every literal
match and every token reference (even one spelled ``LEX_ERROR``), so a parse
fails only if it actually needs that text.
"""

# Outcomes of ``GrammarLexer._standard_step`` (see its docstring).
_STEP_CONTINUE = 0
_STEP_UNMATCHED = 1
_STEP_RESERVED = 2


class IncrementalLexingError(Exception):
    """Base class of the errors the F12 one-token-at-a-time API raises.

    These are *usage* errors (a refused configuration, a snapshot from the
    wrong lexer, an unknown mode), never errors in the source text: text
    that does not lex becomes a LEX_ERROR token instead. Whenever
    ``next_token()``, ``snapshot()`` or ``restore()`` raises, the lexer is
    left exactly as it was before the call.
    """


class IncrementalLexingUnsupportedError(IncrementalLexingError, RuntimeError):
    """The lexer is configured for whole-stream processing.

    Indentation mode (INDENT/DEDENT bookkeeping across lines), layout mode
    (a post-pass over the finished token list), on-token callbacks (which
    emit, suppress and look behind) and post-tokenize hooks (which rewrite
    the whole token list) cannot be reproduced one token at a time, so the
    F12 API refuses them rather than lex differently from ``tokenize()``.
    """


class IncrementalAfterTokenizeError(IncrementalLexingError, RuntimeError):
    """``tokenize()`` already ran on this lexer; one lexer lexes one way."""


class TokenizeAfterIncrementalError(IncrementalLexingError, RuntimeError):
    """``tokenize()`` was called after the one-token-at-a-time API started."""


class HookAfterIncrementalError(IncrementalLexingError, RuntimeError):
    """A pre-tokenize hook was added after the one-token-at-a-time API
    started.

    The pre-tokenize hooks run once, on the first ``next_token()``,
    ``snapshot()`` or ``restore()``. A hook added later could never run, so
    the source would be lexed without a transform the caller asked for
    (a redaction, say). Refusing it fails closed, as the per-call checks do
    for late callbacks and post-tokenize hooks.
    """


class ForeignSnapshotError(IncrementalLexingError, ValueError):
    """``restore()`` was given something this lexer did not issue.

    A snapshot holds positions in one lexer's source, so another lexer's
    snapshot (or any other object) is refused before anything is read.
    """


class UnknownLexerModeError(IncrementalLexingError, ValueError):
    """``next_token(mode)`` named a mode (pattern group) the grammar lacks.

    Attributes:
        mode: The name that was asked for.
    """

    def __init__(self, mode: str, known: list[str]) -> None:
        self.mode = mode
        super().__init__(
            f"next_token(): unknown lexer mode {mode!r}; "
            f"this grammar defines {known}"
        )


# ---------------------------------------------------------------------------
# F12 — The Scan Cache
# ---------------------------------------------------------------------------
#
# A pattern can read far past the text it finally matches. With
#
#     QS = /"[a-z]*"/
#     Q  = /"/
#
# the input ``"aaaa…a!`` makes QS read the whole run of ``a``s looking for a
# closing quote, fail, and then Q matches one character. ``tokenize()`` does
# that once per position, so it costs what the source costs. The F12 parser
# does not: each time it re-reads a token in another mode, or undoes a
# re-read, it rewinds the lexer (``restore``) and lexes the tokens after it
# again, and its token source can only charge what it can see, the
# characters a token consumed (one, here), not what the regular expression
# read. Re-lexing that ``"`` once per re-read attempt would make a parse
# quadratic while every limit the parser keeps saw almost nothing.
#
# So the one-token-at-a-time path remembers what each scan found. Which
# pattern matches at a position, and how long the match is, depends only on
#
# - the working source from that position on, which is fixed once the
#   pre-tokenize hooks have run (they run when the incremental API starts,
#   before the first scan, and a later hook is refused), and
# - the pattern list tried: the active group after the F12 mode override.
#   A known group's list is fixed when the lexer is built; every unknown
#   name falls back to the default patterns (``_patterns_for_group``), so it
#   is filed under ``"default"`` and no name can bypass the cache.
#
# So (position, group) is a complete key, and the value is "pattern P
# matched this text" or "nothing matched". Skip patterns and error patterns
# get their own maps keyed by position alone (an unterminated ``/* …`` skip
# pattern scans to the end of the input too). Everything that is cheap and
# stateful (keyword and reserved-word resolution, quote stripping, flags,
# bracket depths, transitions, line and column) still runs for every token,
# so a cached scan gives exactly the token a fresh one would::
#
#     position:  0   2   4             5006
#     text:      x   x   "aaaa…aaaa!   x
#     cache:     (0,default) -> X "x"  (4,default) -> Q '"'  <- scanned once
#
# Each (position, group) is scanned at most once however often the parser
# rewinds. That is not a bound of one ``tokenize()``'s work: the parser peeks
# a mode at positions ``tokenize()`` would never scan in that mode, and a
# scan that reads far and fails is charged only for what its token consumed
# (spec F13, issue #21944, tracks charging what a scan examined).
#
# The cache is not part of a snapshot: it is a pure function of the source,
# so it stays valid across ``restore``. ``tokenize()`` never builds or
# consults it. Memory is one small entry per position and group lexed.


class _ScanCache:
    """What every scan of the one-token-at-a-time path found (see above).

    Attributes:
        tokens: ``(position, group) -> (definition name, text)`` or None.
        skips: ``position -> length skipped`` or None (no skip pattern).
        errors: ``position -> (error name, text)`` or None.
        runs: The scans actually run (cache misses), for
            ``GrammarLexer.scan_count``.
    """

    __slots__ = ("errors", "runs", "skips", "tokens")

    def __init__(self) -> None:
        self.tokens: dict[tuple[int, str], tuple[str, str] | None] = {}
        self.skips: dict[int, int | None] = {}
        self.errors: dict[int, tuple[str, str] | None] = {}
        self.runs = 0


class _ModeNode:
    """One frame of the persistent (structure-sharing) group stack.

    The group stack used to be a ``list[str]`` that pushes and pops edited
    in place. A parser may hold one snapshot per token, and copying a list
    per snapshot costs O(depth) each — O(tokens × depth) memory over a
    parse of deeply nested input. So the stack is a linked list of
    immutable frames instead::

        push "tag":   [tag] -> [default]          new frame on top
        set "div":    [div] -> [default]          new frame, same tail
        pop:          [default]                   just the old tail

    A frame is never changed after it is built, so a snapshot keeps a
    reference to the top frame (O(1)) and shares everything below it with
    the lexer and with every other snapshot.

    Attributes:
        group: The pattern group this frame makes active.
        below: The frame underneath, or None at the floor.
        depth: The number of frames from here to the floor (>= 1).
    """

    __slots__ = ("group", "below", "depth")

    def __init__(self, group: str, below: _ModeNode | None) -> None:
        self.group = group
        self.below = below
        self.depth = 1 if below is None else below.depth + 1


class LexerSnapshot:
    """Everything the next token depends on, from ``GrammarLexer.snapshot()``.

    ==============  ===================================================
    part            fields
    ==============  ===================================================
    cursor          position, line, column
    modes           the group stack (one shared frame), the skip flag
    lookbehind      the last emitted token, the three bracket depths
    stream end      whether a LEX_ERROR has ended the stream
    owner           the lexer that issued it
    ==============  ===================================================

    Every part is a fixed-size value or a reference to an immutable frame,
    so taking one is O(1) in time and memory however deep the stack is.

    A snapshot is opaque and immutable: it cannot be built by calling the
    class, and its attributes cannot be set or deleted. Copying returns the
    same object. It is meaningful only to the lexer that issued it
    (positions belong to one source); ``restore()`` refuses any other
    lexer's. It keeps that lexer alive while it is referenced.
    """

    __slots__ = (
        "_owner", "_pos", "_line", "_column", "_modes", "_skip_enabled",
        "_last_emitted", "_brackets", "_stopped",
    )

    _owner: GrammarLexer
    _pos: int
    _line: int
    _column: int
    _modes: _ModeNode
    _skip_enabled: bool
    _last_emitted: Token | None
    _brackets: tuple[int, int, int]
    _stopped: bool

    def __init__(self) -> None:
        raise TypeError(
            "LexerSnapshot objects come only from GrammarLexer.snapshot()"
        )

    def __setattr__(self, name: str, value: object) -> None:
        raise AttributeError("LexerSnapshot is immutable")

    def __delattr__(self, name: str) -> None:
        raise AttributeError("LexerSnapshot is immutable")

    def __copy__(self) -> LexerSnapshot:
        # Immutable: a copy may as well be the object itself.
        return self

    def __deepcopy__(self, memo: dict[int, object]) -> LexerSnapshot:
        return self

    def __reduce__(self) -> tuple[object, ...]:
        raise TypeError(
            "a LexerSnapshot belongs to one live lexer and cannot be pickled"
        )

    @property
    def offset(self) -> int:
        """The cursor position the snapshot recorded: a character index into
        the lexer's working source (where the next token, or the trivia
        before it, starts)."""
        return self._pos

    @property
    def line(self) -> int:
        """The 1-based line of the recorded cursor."""
        return self._line

    @property
    def column(self) -> int:
        """The 1-based column of the recorded cursor."""
        return self._column

    @property
    def mode(self) -> str:
        """The active group (top of the group stack) at the snapshot."""
        return self._modes.group

    @property
    def stopped(self) -> bool:
        """True if a LEX_ERROR had ended the stream when this was taken."""
        return self._stopped

    def __repr__(self) -> str:
        return (
            f"LexerSnapshot(offset={self._pos}, {self._line}:{self._column}, "
            f"mode={self._modes.group!r}, depth={self._modes.depth}, "
            f"stopped={self._stopped})"
        )


# ---------------------------------------------------------------------------
# Lexer Context — Callback Interface for Group Transitions
# ---------------------------------------------------------------------------


class LexerContext:
    """Interface that on-token callbacks use to control the lexer.

    When a callback is registered via ``GrammarLexer.set_on_token()``, it
    receives a ``LexerContext`` on every token match. The context provides
    controlled access to the group stack, token emission, and skip control.

    Methods that modify state (push/pop/emit/suppress) take effect after
    the callback returns — they do not interrupt the current match.

    Example — XML lexer callback::

        def xml_hook(token, ctx):
            if token.type == "OPEN_TAG_START":
                ctx.push_group("tag")
            elif token.type in ("TAG_CLOSE", "SELF_CLOSE"):
                ctx.pop_group()
    """

    def __init__(
        self,
        lexer: GrammarLexer,
        source: str,
        pos_after_token: int,
        previous_token: Token | None = None,
        current_token_line: int = 1,
    ) -> None:
        self._lexer = lexer
        self._source = source
        self._pos_after = pos_after_token
        self._suppressed = False
        self._emitted: list[Token] = []
        self._group_actions: list[tuple[str, str]] = []
        self._skip_enabled: bool | None = None  # None = no change
        self._previous_token = previous_token
        self._current_token_line = current_token_line

    def push_group(self, group_name: str) -> None:
        """Push a pattern group onto the stack.

        The pushed group becomes active for the next token match.
        Raises ValueError if the group name is not defined in the grammar.
        """
        if group_name not in self._lexer._group_patterns:
            raise ValueError(
                f"Unknown pattern group: {group_name!r}. "
                f"Available groups: {sorted(self._lexer._group_patterns.keys())}"
            )
        self._group_actions.append(("push", group_name))

    def pop_group(self) -> None:
        """Pop the current group from the stack.

        If only the default group remains, this is a no-op. The default
        group is the floor and cannot be popped.
        """
        self._group_actions.append(("pop", ""))

    def active_group(self) -> str:
        """Return the name of the currently active group."""
        return self._lexer._modes.group

    def group_stack_depth(self) -> int:
        """Return the depth of the group stack (always >= 1)."""
        return self._lexer._modes.depth

    def emit(self, token: Token) -> None:
        """Inject a synthetic token after the current one.

        Emitted tokens do NOT trigger the callback (prevents infinite
        loops). Multiple emit() calls produce tokens in call order.
        """
        self._emitted.append(token)

    def suppress(self) -> None:
        """Suppress the current token — do not include it in output."""
        self._suppressed = True

    def peek(self, offset: int = 1) -> str:
        """Peek at a source character past the current token.

        Args:
            offset: Number of characters ahead (1 = immediately after token).

        Returns:
            The character, or '' if past EOF.
        """
        idx = self._pos_after + offset - 1
        if 0 <= idx < len(self._source):
            return self._source[idx]
        return ""

    def peek_str(self, length: int) -> str:
        """Peek at the next ``length`` characters past the current token."""
        return self._source[self._pos_after:self._pos_after + length]

    def set_skip_enabled(self, enabled: bool) -> None:
        """Toggle skip pattern processing.

        When disabled, skip patterns (whitespace, comments) are not tried.
        Useful for groups where whitespace is significant (e.g., CDATA).
        """
        self._skip_enabled = enabled

    # -- Extension: Token Lookbehind ------------------------------------------

    def previous_token(self) -> Token | None:
        """Return the most recently emitted token, or None at start of input.

        "Emitted" means the token actually made it into the output list —
        suppressed tokens are not counted. This provides **lookbehind**
        capability for context-sensitive decisions.

        For example, in JavaScript ``/`` is a regex literal after ``=``,
        ``(`` or ``,`` but a division operator after ``)``, ``]``,
        identifiers, or numbers. The callback can check
        ``ctx.previous_token()`` to decide which interpretation to use.

        Returns:
            The last token in the output list, or None if no tokens
            have been emitted yet.
        """
        return self._previous_token

    # -- Extension: Bracket Depth Tracking ------------------------------------

    def bracket_depth(self, kind: str | None = None) -> int:
        """Return the current nesting depth for a specific bracket type,
        or the total depth across all types if no argument is given.

        Depth starts at 0 and increments on each opener (``(``, ``[``,
        ``{``), decrements on each closer (``)``, ``]``, ``}``). The count
        never goes below 0 — unmatched closers are clamped.

        This is essential for template literal interpolation in languages
        like JavaScript, Kotlin, and Ruby, where ``}`` at brace-depth 0
        closes the interpolation rather than being part of a nested
        expression.

        Args:
            kind: Optional bracket type to query — one of ``"paren"``,
                ``"bracket"``, or ``"brace"``. If None, returns the sum
                of all three depths.
        """
        return self._lexer.bracket_depth(kind)

    # -- Extension: Newline Detection -----------------------------------------

    def preceded_by_newline(self) -> bool:
        """Return True if a newline appeared between the previous token
        and the current token (i.e., they are on different lines).

        This is used by languages with automatic semicolon insertion
        (JavaScript, Go) to detect line breaks that trigger implicit
        statement termination.

        Returns False if there is no previous token (start of input).
        """
        if self._previous_token is None:
            return False
        return self._previous_token.line < self._current_token_line


# ---------------------------------------------------------------------------
# The Grammar-Driven Lexer
# ---------------------------------------------------------------------------


class GrammarLexer:
    """A lexer driven by a ``TokenGrammar`` (parsed from a ``.tokens`` file).

    Instead of hardcoded character-matching logic, this lexer:

    1. Compiles each token definition's pattern into a regex
    2. At each position, tries each regex in definition order (first match wins)
    3. Emits a ``Token`` with the matched type and value

    This is fundamentally different from the hand-written ``Lexer``:

    - **Hand-written**: dispatch on first character, custom read methods
    - **Grammar-driven**: regex matching in priority order

    Both produce ``Token`` objects, so the parser does not care which lexer
    generated them.

    Usage::

        from grammar_tools import parse_token_grammar
        from lexer import GrammarLexer

        grammar = parse_token_grammar(open("python.tokens").read())
        tokens = GrammarLexer("x = 1 + 2", grammar).tokenize()

    Attributes:
        _source: The complete source code string being tokenized.
        _grammar: The ``TokenGrammar`` that defines which tokens to recognize.
        _pos: The current position (index) in the source string.
        _line: The current line number (1-based), for error reporting.
        _column: The current column number (1-based), for error reporting.
        _keyword_set: A pre-computed frozenset of keywords for O(1) lookup.
        _reserved_set: Reserved keywords that cause lex errors.
        _patterns: Compiled regex patterns paired with their definition names
            and aliases, in the order they should be tried.
        _skip_patterns: Compiled patterns for text that should be consumed
            silently (no token emitted). Used for comments and whitespace.
        _alias_map: Maps definition names to their aliases. When a token
            matches a definition with an alias, the alias is used as the
            emitted token type.
        _indentation_mode: Whether Python-style INDENT/DEDENT tracking is on.
    """

    def __init__(self, source: str, grammar: TokenGrammar) -> None:
        """Initialize the grammar-driven lexer.

        Args:
            source: The raw source code text to tokenize.
            grammar: A ``TokenGrammar`` object (typically parsed from a
                ``.tokens`` file using ``grammar_tools.parse_token_grammar``).
        """
        # For case-insensitive languages, lowercase the source text so that
        # regex patterns match regardless of input casing. We keep the original
        # source so that string literal values can preserve their original case
        # (e.g., 'Ada' should tokenize as STRING("Ada"), not STRING("ada")).
        # Keywords are uppercased explicitly via value.upper() in token emission.
        self._original_source = source
        self._source = (
            source.lower() if (grammar.case_insensitive or not grammar.case_sensitive)
            else source
        )
        self._grammar = grammar
        self._pos = 0
        self._line = 1
        self._column = 1

        # Case-insensitive mode — when True, keyword matching ignores case.
        # Enabled via ``# @case_insensitive true`` in the .tokens file.
        # When active:
        #   - keywords are stored in uppercase in the keyword/reserved sets
        #   - NAME values are compared via value.upper() against those sets
        #   - matched keyword tokens have their value normalized to uppercase
        self._case_insensitive = grammar.case_insensitive

        # Pre-compute keyword set for fast membership testing.
        # When the lexer matches a NAME token, it checks this set to decide
        # whether the value should be reclassified as a KEYWORD.
        # In case-insensitive mode, every keyword is stored as uppercase so
        # that ``value.upper()`` lookups will find a match regardless of the
        # original casing in the source (e.g., "SELECT", "select", "Select"
        # all map to the same uppercase entry).
        if self._case_insensitive:
            self._keyword_set = frozenset(kw.upper() for kw in grammar.keywords)
        else:
            self._keyword_set = frozenset(grammar.keywords)

        # Reserved keywords cause immediate lex errors. In Starlark, words
        # like "class" and "import" are reserved — using them is a syntax
        # error at lex time rather than a confusing parse error later.
        # Apply the same uppercase normalisation in case-insensitive mode so
        # that reserved-word detection is also case-insensitive.
        if self._case_insensitive:
            self._reserved_set = frozenset(
                kw.upper() for kw in grammar.reserved_keywords
            )
        else:
            self._reserved_set = frozenset(grammar.reserved_keywords)

        # Indentation mode flag. When active, the lexer maintains an
        # indentation stack and emits INDENT/DEDENT/NEWLINE tokens.
        self._indentation_mode = grammar.mode == "indentation"
        self._layout_mode = grammar.mode == "layout"
        self._layout_keyword_set: frozenset[str] = frozenset(
            getattr(grammar, "layout_keywords", []) or []
        )

        # Whether the grammar has skip patterns defined. When skip patterns
        # exist, they replace the default whitespace-skipping behavior.
        self._has_skip_patterns = len(grammar.skip_definitions) > 0

        # Escape mode controls STRING token processing.
        # None = standard (strip quotes + process escapes).
        # "none" = strip quotes only, no escape processing.
        self._escape_mode = grammar.escape_mode

        # Case sensitivity mode. When False, the lexer lowercases input
        # before matching and promotes NAME → KEYWORD for lowercased values
        # that match keywords. Used by case-insensitive languages like VHDL.
        self._case_sensitive = grammar.case_sensitive

        # Build alias map: definition name → alias name.
        # For example, STRING_DQ → STRING. When we match STRING_DQ, we
        # emit the token type as STRING (the alias).
        self._alias_map: dict[str, str] = {}
        for defn in grammar.definitions:
            if defn.alias:
                self._alias_map[defn.name] = defn.alias

        # Compile token patterns into regex objects.
        # -------------------------------------------
        # Order matters — patterns are tried in the order they appear in the
        # .tokens file. This is the "first match wins" rule from Lex/Flex.
        self._patterns: list[tuple[str, re.Pattern[str]]] = []
        for defn in grammar.definitions:
            if defn.is_regex:
                pattern = re.compile(defn.pattern)
            else:
                pattern = re.compile(re.escape(defn.pattern))
            self._patterns.append((defn.name, pattern))

        # Compile skip patterns (comments, whitespace, etc.).
        # These are tried before token patterns at each position.
        self._skip_patterns: list[re.Pattern[str]] = []
        for defn in grammar.skip_definitions:
            if defn.is_regex:
                self._skip_patterns.append(re.compile(defn.pattern))
            else:
                self._skip_patterns.append(re.compile(re.escape(defn.pattern)))

        # Compile error patterns (error recovery tokens).
        # These are tried as a last resort when no normal token matches.
        # Error tokens allow graceful degradation for malformed inputs —
        # for example, CSS emits BAD_STRING for unclosed strings instead
        # of crashing with a LexerError.
        self._error_patterns: list[tuple[str, re.Pattern[str]]] = []
        for defn in grammar.error_definitions:
            if defn.is_regex:
                pattern = re.compile(defn.pattern)
            else:
                pattern = re.compile(re.escape(defn.pattern))
            self._error_patterns.append((defn.name, pattern))

        # --- Pattern groups ---
        # Compile per-group patterns. The "default" group uses the
        # top-level definitions. Named groups use their own definitions.
        # When no groups are defined, _group_patterns has only "default".
        self._group_patterns: dict[str, list[tuple[str, re.Pattern[str]]]] = {
            "default": list(self._patterns),
        }
        for group_name, group in grammar.groups.items():
            compiled: list[tuple[str, re.Pattern[str]]] = []
            for defn in group.definitions:
                if defn.is_regex:
                    pat = re.compile(defn.pattern)
                else:
                    pat = re.compile(re.escape(defn.pattern))
                compiled.append((defn.name, pat))
                # Register aliases from group definitions
                if defn.alias:
                    self._alias_map[defn.name] = defn.alias
            self._group_patterns[group_name] = compiled

        # --- F10: declarative lexer mode transitions ---
        # A ``.tokens`` grammar may declare a ``transitions:`` table plus a
        # ``start_mode:``. The table is pure data (``ModeTransition`` /
        # ``TransitionAction``); the lexer interprets it after every token
        # (see ``_apply_transitions``) to switch the active mode — enabling
        # context-sensitive lexing (JavaScript regex-vs-division) WITHOUT a
        # hand-written ``on-token`` callback. Empty table ⇒ behaviour identical
        # to F04 (every helper early-returns / stays inert).
        self._transitions = list(getattr(grammar, "transitions", []) or [])

        # The mode the lexer starts in. Defaults to "default" (the base group).
        # If a grammar names a mode with no group, fall back to "default" so
        # tokenization never crashes on a malformed compiled artifact (the
        # validator rejects this upstream; this is defence in depth).
        start_mode = getattr(grammar, "start_mode", None)
        if start_mode and (
            start_mode in self._group_patterns or start_mode == "default"
        ):
            self._start_mode = start_mode
        else:
            self._start_mode = "default"

        # A group reached via ``set-mode`` is a FLAT MODE that inherits the
        # default group's patterns (its own patterns win on priority); a group
        # reached only via ``push`` stays EXCLUSIVE (F04 nested-region
        # semantics). ``push`` wins the classification when a group is both.
        # Derived once from the table so ``_try_match_token_in_group`` can fall
        # through to the default patterns for flat modes.
        set_mode_targets: set[str] = set()
        push_targets: set[str] = set()
        for rule in self._transitions:
            for action in rule.actions:
                if action.kind == "set_mode" and action.target:
                    set_mode_targets.add(action.target)
                elif action.kind == "push" and action.target:
                    push_targets.add(action.target)
        self._inheriting_modes: frozenset[str] = frozenset(
            m for m in set_mode_targets if m != "default" and m not in push_targets
        )

        # The group stack. Bottom is the configured start mode (F10); "default"
        # for grammars without a ``start_mode:``. Top is the active group whose
        # patterns are tried during token matching.
        #
        # F12: the stack is a *persistent* linked list of ``_ModeNode`` frames
        # rather than a mutable Python list. A push builds a new top frame
        # that points at the old one; a pop just steps down; a ``set-mode``
        # builds a new top over the same frames below. Nothing is ever
        # changed in place, so a snapshot can keep a reference to the top
        # frame instead of copying the stack (see ``snapshot()``). Depth-1
        # frames are cached per group in ``_mode_roots``, so the commonest
        # F10 switch (``set-mode`` at depth 1) allocates nothing after the
        # first time.
        self._mode_roots: dict[str, _ModeNode] = {}
        self._modes: _ModeNode = self._root_mode(self._start_mode)

        # On-token callback — None means no callback (zero overhead).
        self._on_token: (
            Callable[[Token, LexerContext], None] | None
        ) = None

        # Skip enabled flag — can be toggled by callbacks for groups
        # where whitespace is significant (e.g., CDATA, comments).
        self._skip_enabled: bool = True

        # -- Extension: Token lookbehind --
        # The most recently emitted token, for lookbehind in callbacks.
        # Updated after each token push (including callback-emitted tokens).
        # Reset to None on each tokenize() call.
        self._last_emitted_token: Token | None = None

        # -- Extension: Bracket depth tracking --
        # Per-type bracket nesting depth counters. Tracks ``()``, ``[]``,
        # and ``{}`` independently. Updated after each token match in both
        # standard and indentation modes. Exposed to callbacks via
        # ``LexerContext.bracket_depth()``.
        self._bracket_depths: dict[str, int] = {
            "paren": 0,
            "bracket": 0,
            "brace": 0,
        }

        # -- Extension: Context keywords --
        # Pre-computed set of context-sensitive keywords for O(1) lookup.
        # Words in this set are emitted as NAME with TOKEN_CONTEXT_KEYWORD flag.
        self._context_keyword_set: frozenset[str] = frozenset(
            grammar.context_keywords
            if hasattr(grammar, 'context_keywords') and grammar.context_keywords
            else []
        )

        # Transform hooks — pluggable pipeline stages for language-specific
        # processing. Hooks compose left-to-right: if three pre_tokenize hooks
        # A, B, C are registered, source flows through A → B → C.
        # When no hooks are registered, zero overhead — the existing tokenize()
        # path executes unchanged.
        self._pre_tokenize_hooks: list[Callable[[str], str]] = []
        self._post_tokenize_hooks: list[Callable[[list[Token]], list[Token]]] = []

        # -- F12: resumable, one-token-at-a-time lexing --
        # ``_incremental`` becomes True on the first ``next_token()``,
        # ``snapshot()`` or ``restore()``; ``_tokenized`` on the first
        # ``tokenize()``. One lexer lexes one way, so each refuses the other.
        # ``_stopped`` is set by a LEX_ERROR token: from then on every
        # ``next_token()`` returns EOF without scanning, until a restore.
        self._incremental = False
        self._tokenized = False
        self._stopped = False
        # The scan cache (see "The Scan Cache" above); built when the
        # incremental API starts, never by tokenize().
        self._scans: _ScanCache | None = None

    def set_on_token(
        self,
        callback: Callable[[Token, LexerContext], None] | None,
    ) -> None:
        """Register a callback that fires on every token match.

        The callback receives the matched token and a ``LexerContext``.
        It can use the context to push/pop groups, emit extra tokens,
        or suppress the current token.

        Only one callback can be registered. Pass None to clear.

        The callback is NOT invoked for:
        - Skip pattern matches (they produce no tokens)
        - Tokens emitted via ``context.emit()`` (prevents infinite loops)
        - The EOF token
        """
        self._on_token = callback

    def add_pre_tokenize(self, hook: Callable[[str], str]) -> None:
        """Register a text transform to run before tokenization.

        The hook receives the raw source string and returns a (possibly
        modified) source string. Multiple hooks compose left-to-right:
        source flows through A → B → C before tokenization.

        Use cases:
        - COBOL/FORTRAN column stripping
        - C #include file insertion
        - Line continuation / splicing

        Args:
            hook: A function str → str.

        Raises:
            HookAfterIncrementalError: The one-token-at-a-time API has
                already started, so its hooks have already run and this one
                never could.
        """
        if self._incremental:
            raise HookAfterIncrementalError(
                "add_pre_tokenize(): this lexer is already lexing one token at "
                "a time, and its pre-tokenize hooks have run; register hooks "
                "before the first next_token/snapshot/restore"
            )
        self._pre_tokenize_hooks.append(hook)

    def add_post_tokenize(self, hook: Callable[[list[Token]], list[Token]]) -> None:
        """Register a token transform to run after tokenization.

        The hook receives the full token list (including EOF) and returns
        a (possibly modified) token list. Multiple hooks compose left-to-right.

        Use cases:
        - C #define macro expansion
        - Token filtering or reclassification
        - Inserting synthetic tokens

        Args:
            hook: A function list[Token] → list[Token].
        """
        self._post_tokenize_hooks.append(hook)

    # -- Extension: Bracket depth -----------------------------------------------

    def bracket_depth(self, kind: str | None = None) -> int:
        """Return the current nesting depth for a specific bracket type,
        or the total depth across all types if no argument is given.

        This is the public API used by LexerContext to expose bracket
        depth to callbacks. Language packages use this for template
        literal interpolation and similar nested constructs.

        Args:
            kind: One of ``"paren"``, ``"bracket"``, ``"brace"``, or
                None for the total across all types.
        """
        if kind is None:
            return sum(self._bracket_depths.values())
        return self._bracket_depths.get(kind, 0)

    def _update_bracket_depth(self, value: str) -> None:
        """Update bracket depth counters based on a token's text value.

        Called after each token match to track bracket nesting. Opening
        brackets increment the appropriate counter; closing brackets
        decrement it (clamped to 0 so unmatched closers don't go negative).

        Args:
            value: The matched token's text value.
        """
        if value == "(":
            self._bracket_depths["paren"] += 1
        elif value == ")":
            self._bracket_depths["paren"] = max(0, self._bracket_depths["paren"] - 1)
        elif value == "[":
            self._bracket_depths["bracket"] += 1
        elif value == "]":
            self._bracket_depths["bracket"] = max(
                0, self._bracket_depths["bracket"] - 1
            )
        elif value == "{":
            self._bracket_depths["brace"] += 1
        elif value == "}":
            self._bracket_depths["brace"] = max(0, self._bracket_depths["brace"] - 1)

    # -- F12: resumable, one-token-at-a-time lexing ---------------------------
    #
    # ``next_token(mode)`` lexes exactly one token. Each call runs
    # ``_standard_step`` — the very code ``tokenize()`` loops over — until a
    # token comes out, so pulling tokens until EOF gives exactly
    # ``tokenize()``'s tokens, flags and all. The one difference is what a
    # step that matches nothing means. ``tokenize()`` raises; here the text
    # becomes a LEX_ERROR token (one character, or a whole reserved word),
    # because a wrong guess can run into text that lexes only under the right
    # reading: ``/'/`` read as a division opens a string that never closes.
    # The parser fails only if it needs that token, and no grammar element
    # ever consumes one.
    #
    # A LEX_ERROR ends the stream. Every later call, in any mode, returns EOF
    # at the position just after it, without scanning, until a restore::
    #
    #     ' \ ' \ ' \ ...      LEX_ERROR "'"   EOF   EOF   EOF ...
    #
    # Nothing after a LEX_ERROR is reachable without a restore (no rule can
    # consume one), and lexing on would be quadratic: in ``'\'\'\...`` every
    # failed string attempt scans to the end of the source and each LEX_ERROR
    # moves on by one character. The stopped flag is part of the snapshot: a
    # snapshot taken after the error restores it; one taken before clears it.
    #
    # Errors roll back. A usage error (unknown mode, refused configuration)
    # or a refused empty match is never deferred, and it leaves the lexer
    # exactly as it was before the call, so asking again gives the same
    # error rather than the token after the failure.
    #
    # Standard mode only: indentation and layout modes, on-token callbacks
    # and post-tokenize hooks work on the whole stream, so they are refused
    # (checked on every call, because a callback or hook can be registered
    # after lexing started). Pre-tokenize hooks run once, on the first call.

    @property
    def offset(self) -> int:
        """The cursor position: a character index into the working source.

        The working source is the text after the pre-tokenize hooks (which
        the F12 API applies on its first call), lowercased when the grammar
        is case-insensitive. It is where the next token, or the trivia
        before it, starts. Python strings index by code point, so this is a
        character offset, not a byte offset.
        """
        return self._pos

    def snapshot(self) -> LexerSnapshot:
        """Record every piece of state the next token depends on (F12).

        Restoring the snapshot and lexing again gives the same tokens,
        because lexing is deterministic. O(1) in time and memory: the group
        stack is shared, not copied (see ``_ModeNode``).

        Raises:
            IncrementalLexingUnsupportedError: Indentation or layout mode,
                an on-token callback, or post-tokenize hooks.
            IncrementalAfterTokenizeError: ``tokenize()`` already ran.
        """
        self._start_incremental()
        return self._capture()

    def restore(self, snapshot: LexerSnapshot) -> None:
        """Return to a state that ``snapshot()`` recorded on this lexer.

        The snapshot is unchanged and can be restored again. Restoring one
        taken before a LEX_ERROR lexes on from there; one taken after it
        keeps returning EOF.

        Raises:
            ForeignSnapshotError: ``snapshot`` is not a LexerSnapshot this
                lexer issued. Nothing changes.
            IncrementalLexingUnsupportedError: As for ``snapshot()``.
            IncrementalAfterTokenizeError: As for ``snapshot()``.
        """
        # Order matters. The configuration refusals come first; they only
        # read. Then the owner check, before the API starts, so a foreign
        # snapshot changes nothing: it neither runs the pre-tokenize hooks
        # nor commits the lexer to the incremental API. (A snapshot this
        # lexer issued means the API has already started, so
        # _start_incremental() is then a no-op.) ``type(...) is`` rather
        # than isinstance(): isinstance() consults a spoofable ``__class__``.
        self._refuse_incremental()
        if type(snapshot) is not LexerSnapshot or snapshot._owner is not self:
            raise ForeignSnapshotError(
                "restore(): the snapshot was not issued by this lexer"
            )
        self._start_incremental()
        self._reinstate(snapshot)

    def next_token(self, mode: str | None = None) -> Token:
        """Lex exactly one token and return it (F12).

        At the end of the source this returns EOF, and again on every later
        call.

        Args:
            mode: If given, the pattern group used for this one token
                instead of the active group. The F10 transitions then run on
                the real group stack as usual, so the override never leaks
                into the following tokens. ``None`` lexes exactly as
                ``tokenize()`` does.

        Returns:
            The next token. Text that no pattern matches comes back as a
            token of type ``LEX_ERROR_TYPE_NAME`` rather than an exception:
            one character, or the whole word for a reserved keyword. It
            moves no bracket depth and fires no transition, and it ends the
            stream: every later call returns EOF just after it until
            ``restore()``.

        Raises:
            IncrementalLexingUnsupportedError: Indentation or layout mode,
                an on-token callback, or post-tokenize hooks.
            IncrementalAfterTokenizeError: ``tokenize()`` already ran.
            UnknownLexerModeError: ``mode`` is not a group of this grammar
                (checked even after a LEX_ERROR, so it is never hidden).
            TypeError: ``mode`` is neither None nor a string.
            LexerError: A pattern matched the empty string here, which would
                make every later call return the same token forever.

            On any error the lexer is left as it was before the call.
        """
        # Validate everything before changing anything: the refusals, then
        # the mode, and only then (on the first call) the pre-tokenize hooks.
        self._refuse_incremental()
        if mode is not None:
            if not isinstance(mode, str):
                raise TypeError(
                    f"next_token(): mode must be a str or None, "
                    f"not {type(mode).__name__}"
                )
            if mode not in self._group_patterns:
                raise UnknownLexerModeError(mode, sorted(self._group_patterns))
        self._start_incremental()
        # A LEX_ERROR ended the stream: EOF where it stopped, scanning nothing.
        if self._stopped:
            return self._eof_token()
        # Fail closed: a failed call must not be stepped over by asking
        # again, so any exception puts back the entry state (O(1) to take).
        entry = self._capture()
        try:
            return self._lex_one(mode)
        except BaseException:
            self._reinstate(entry)
            raise

    def _lex_one(self, override: str | None) -> Token:
        """The body of ``next_token()``: step until a token comes out, a
        step matches nothing, or the source ends."""
        out: list[Token] = []
        while self._pos < len(self._source):
            start = self._pos
            outcome, text = self._standard_step(out, override)
            if outcome != _STEP_CONTINUE:
                # Unmatched: the one character ``text``. Reserved: the whole
                # word, so its tail never reads as a NAME of its own.
                return self._lex_error_token(text)
            if self._pos == start:
                # A skip, token or error pattern matched the empty string.
                # tokenize() would loop here forever (or, if the empty token
                # switches modes, go on); one call at a time it would hand
                # back the same token on every call. Refuse it.
                raise LexerError(
                    "A pattern matched the empty string; the "
                    "one-token-at-a-time API needs every token to consume "
                    "at least one character",
                    line=self._line,
                    column=self._column,
                )
            if out:
                # Without a callback a step appends at most one token; a
                # step that consumed trivia appends none, so we go on.
                return out[0]
        return self._eof_token()

    def _lex_error_token(self, text: str) -> Token:
        """Consume ``text`` as one LEX_ERROR token and end the stream.

        It becomes the lookbehind token like any emitted token, but it
        changes no bracket depth and fires no transition: it has no meaning
        to react to.
        """
        token = Token(
            type=LEX_ERROR_TYPE_NAME,
            value=text,
            line=self._line,
            column=self._column,
        )
        for _ in range(len(text)):
            self._advance()
        self._last_emitted_token = token
        # The stream ends here; see "A LEX_ERROR ends the stream" above.
        self._stopped = True
        return token

    def _eof_token(self) -> Token:
        """The EOF token at the cursor, exactly as tokenize() builds it."""
        return Token(
            type=TokenType.EOF,
            value="",
            line=self._line,
            column=self._column,
        )

    def _capture(self) -> LexerSnapshot:
        """Build a snapshot of the current state. Every field is a
        fixed-size value or a reference to an immutable frame: O(1)."""
        snap = object.__new__(LexerSnapshot)
        put = object.__setattr__
        put(snap, "_owner", self)
        put(snap, "_pos", self._pos)
        put(snap, "_line", self._line)
        put(snap, "_column", self._column)
        put(snap, "_modes", self._modes)
        put(snap, "_skip_enabled", self._skip_enabled)
        put(snap, "_last_emitted", self._last_emitted_token)
        depths = self._bracket_depths
        put(snap, "_brackets", (
            depths["paren"], depths["bracket"], depths["brace"],
        ))
        put(snap, "_stopped", self._stopped)
        return snap

    def _reinstate(self, snap: LexerSnapshot) -> None:
        """Put back the state a snapshot holds (its owner already checked)."""
        self._pos = snap._pos
        self._line = snap._line
        self._column = snap._column
        self._modes = snap._modes
        self._skip_enabled = snap._skip_enabled
        self._last_emitted_token = snap._last_emitted
        paren, bracket, brace = snap._brackets
        self._bracket_depths = {
            "paren": paren, "bracket": bracket, "brace": brace,
        }
        self._stopped = snap._stopped

    def _refuse_incremental(self) -> None:
        """Raise if this lexer cannot lex one token at a time. Changes
        nothing.

        The configuration is checked on every call, because a callback or a
        post-tokenize hook can be registered after lexing started.
        """
        if (
            self._indentation_mode
            or self._layout_mode
            or self._on_token is not None
            or self._post_tokenize_hooks
        ):
            raise IncrementalLexingUnsupportedError(
                "next_token/snapshot/restore support the standard lexer only: "
                "indentation and layout modes, on-token callbacks and "
                "post-tokenize hooks need tokenize()"
            )
        if self._tokenized and not self._incremental:
            raise IncrementalAfterTokenizeError(
                "next_token/snapshot/restore: this lexer already ran "
                "tokenize(); create a new GrammarLexer"
            )

    def _start_incremental(self) -> None:
        """Run the refusals of ``_refuse_incremental``; on first use, apply
        the pre-tokenize hooks and mark the API as started."""
        self._refuse_incremental()
        if self._incremental:
            return
        # All hooks or none: they run on a local copy that replaces the
        # source only once every hook has returned, so a hook that raises
        # leaves the source as it was and the API not started.
        source = self._source
        for hook in self._pre_tokenize_hooks:
            source = hook(source)
        self._source = source
        self._scans = _ScanCache()
        self._incremental = True

    # -- Main tokenization entry point ----------------------------------------

    def tokenize(self) -> list[Token]:
        """Tokenize the source code using the grammar's token definitions.

        The tokenization pipeline has three stages:

        1. **Pre-tokenize hooks** — transform the source text before lexing.
           Each hook receives a string and returns a string. Multiple hooks
           compose left-to-right (A → B → C).

        2. **Core tokenization** — the existing grammar-driven lexer logic,
           dispatching to standard or indentation mode.

        3. **Post-tokenize hooks** — transform the token list after lexing.
           Each hook receives a token list and returns a token list.

        When no hooks are registered, this is equivalent to the original
        tokenize() — zero overhead.

        Returns:
            A list of ``Token`` objects, always ending with an EOF token.

        Raises:
            LexerError: If an unexpected character is encountered, a reserved
                keyword is used, or indentation is inconsistent.
            TokenizeAfterIncrementalError: If this lexer has already started
                lexing one token at a time (``next_token``, ``snapshot`` or
                ``restore``). One lexer lexes one way.
        """
        # F12: a lexer that has started the one-token-at-a-time API has
        # already run its pre-tokenize hooks and moved its cursor; running
        # tokenize() on top of that would lex a half-consumed source.
        if self._incremental:
            raise TokenizeAfterIncrementalError(
                "tokenize(): this lexer is already lexing one token at a time "
                "(next_token/snapshot/restore); create a new GrammarLexer"
            )
        self._tokenized = True

        # Stage 1: Pre-tokenize hooks transform the source text.
        # Common use cases: COBOL column stripping, C #include resolution,
        # line continuation splicing. Each hook is str → str.
        if self._pre_tokenize_hooks:
            source = self._source
            for hook in self._pre_tokenize_hooks:
                source = hook(source)
            self._source = source

        # Stage 2: Core tokenization — dispatch to standard or indentation mode.
        if self._indentation_mode:
            tokens = self._tokenize_indentation()
        elif self._layout_mode:
            tokens = self._tokenize_layout()
        else:
            tokens = self._tokenize_standard()

        # Stage 3: Post-tokenize hooks transform the token list.
        # Common use cases: C #define expansion, token filtering,
        # conditional compilation. Each hook is list[Token] → list[Token].
        if self._post_tokenize_hooks:
            for hook in self._post_tokenize_hooks:
                tokens = hook(tokens)

        return tokens

    # -- Standard (non-indentation) tokenization ------------------------------

    def _tokenize_standard(self) -> list[Token]:
        """Tokenize without indentation tracking.

        The algorithm:

        1. While there are characters left:
           a. If skip patterns exist and skip is enabled, try them.
           b. If no skip patterns, use default whitespace skip.
           c. If the current character is a newline, emit NEWLINE.
           d. Try active group's token patterns (first match wins).
           e. If callback registered, invoke it and process actions.
           f. If nothing matches, try error patterns as fallback.
           g. If still nothing, raise LexerError.
        2. Append EOF.

        When pattern groups are active, the lexer uses the top of the group stack
        to determine which set of patterns to try. When a callback is
        registered via ``set_on_token()``, it fires after each token match
        and can push/pop groups, emit extra tokens, or suppress the
        current token.
        """
        tokens: list[Token] = []

        # F12: the loop body lives in ``_standard_step`` so that tokenize()
        # and ``next_token()`` run the very same code and cannot drift apart.
        # A step either makes progress (consumes trivia, or appends a token)
        # or reports why it could not; tokenize() turns those reports into
        # the same LexerErrors it has always raised, while ``next_token()``
        # turns them into LEX_ERROR tokens.
        while self._pos < len(self._source):
            outcome, text = self._standard_step(tokens, None)
            if outcome == _STEP_RESERVED:
                raise self._reserved_error(text)
            if outcome == _STEP_UNMATCHED:
                raise LexerError(
                    f"Unexpected character: {text!r}",
                    line=self._line,
                    column=self._column,
                )

        # --- Append EOF sentinel ---
        tokens.append(Token(
            type=TokenType.EOF,
            value="",
            line=self._line,
            column=self._column,
        ))

        # Reset state for reuse (in case tokenize is called again).
        # F10: reset to the configured start mode, not the bare "default".
        self._modes = self._root_mode(self._start_mode)
        self._skip_enabled = True
        self._last_emitted_token = None
        self._bracket_depths = {"paren": 0, "bracket": 0, "brace": 0}

        return tokens

    def _standard_step(
        self, tokens: list[Token], override: str | None,
    ) -> tuple[int, str]:
        """Run ONE iteration of the standard tokenizer loop (shared by F12).

        This is the body that ``_tokenize_standard`` used to inline, moved
        verbatim into its own method so that ``tokenize()`` and the F12
        ``next_token()`` run identical code. One step does exactly one of:

        ====================  ==========================================
        what happened         effect / return value
        ====================  ==========================================
        skip pattern matched  text consumed, nothing appended, CONTINUE
        default whitespace    one char consumed, CONTINUE
        bare newline          NEWLINE appended, CONTINUE
        token matched         token appended (callback/transitions run),
                              CONTINUE
        error pattern         error token appended, CONTINUE
        reserved word         NOTHING consumed, (RESERVED, the word)
        nothing matched       NOTHING consumed, (UNMATCHED, the char)
        ====================  ==========================================

        The two failure outcomes leave the cursor where it was, so each
        caller can decide what failure means: ``tokenize()`` raises the
        LexerError it always raised; ``next_token()`` emits a LEX_ERROR token.

        Args:
            tokens: The output list; matched tokens are appended to it.
                Without an on-token callback at most one token is appended.
            override: F12 only. A group name whose patterns replace the
                active group's for this step; ``None`` (what ``tokenize()``
                always passes) means "use the top of the group stack".

        Returns:
            ``(_STEP_CONTINUE, "")``, ``(_STEP_RESERVED, word)`` or
            ``(_STEP_UNMATCHED, char)``.
        """
        char = self._source[self._pos]

        # --- Skip patterns (grammar-defined) ---
        # When the grammar has skip patterns AND skip is enabled, they
        # take over whitespace handling. The callback can disable skip
        # processing for groups where whitespace is significant (CDATA).
        if self._has_skip_patterns:
            if self._skip_enabled and (
                self._try_skip() if self._scans is None
                else self._try_skip_cached(self._scans)
            ):
                return _STEP_CONTINUE, ""
        else:
            # --- Default whitespace skip ---
            # Without skip patterns, use the hardcoded behavior: skip
            # spaces, tabs, carriage returns silently.
            if char in " \t\r":
                self._advance()
                return _STEP_CONTINUE, ""

        # --- Newlines become NEWLINE tokens ---
        # Newlines are structural — they mark line boundaries.
        if char == "\n":
            tokens.append(Token(
                type=TokenType.NEWLINE,
                value="\\n",
                line=self._line,
                column=self._column,
            ))
            self._advance()
            return _STEP_CONTINUE, ""

        # --- Try active group's token patterns (first match wins) ---
        # The active group is the top of the group stack. When no
        # groups are defined, this is always "default" (the top-level
        # definitions), preserving backward compatibility. F12: an
        # ``override`` replaces the active group for this one step only;
        # the stack itself is untouched.
        active_group = override if override is not None else self._modes.group
        if self._scans is None:
            hit = self._first_match(self._patterns_for_group(active_group))
        else:
            hit = self._first_match_cached(self._scans, active_group)
        if hit is not None:
            token_name, value = hit
            # A reserved word is reported, not raised, so the caller picks
            # the consequence (see the table above). Nothing is consumed.
            if self._is_reserved(token_name, value):
                return _STEP_RESERVED, value
            token = self._build_token(token_name, value)

            # --- Context keyword flagging ---
            # If the matched token is a NAME whose value is in the
            # context keyword set, flag it with TOKEN_CONTEXT_KEYWORD.
            # This lets the parser decide whether it's a keyword or
            # identifier based on syntactic position.
            if (
                self._context_keyword_set
                and token.type in ("NAME", TokenType.NAME)
                and token.value in self._context_keyword_set
            ):
                token = Token(
                    type=token.type,
                    value=token.value,
                    line=token.line,
                    column=token.column,
                    flags=(token.flags or 0) | TOKEN_CONTEXT_KEYWORD,
                )

            # --- Update bracket depth ---
            self._update_bracket_depth(token.value)

            # --- Invoke on-token callback ---
            # The callback can push/pop groups, emit extra tokens,
            # suppress the current token, or toggle skip processing.
            # Emitted tokens do NOT re-trigger the callback. (F12 refuses
            # callbacks, so only tokenize() ever reaches this branch.)
            if self._on_token is not None:
                ctx = LexerContext(
                    self,
                    self._source,
                    self._pos,
                    previous_token=self._last_emitted_token,
                    current_token_line=token.line,
                )
                self._on_token(token, ctx)

                # Apply suppression: if the callback suppressed this
                # token, don't add it to the output.
                if not ctx._suppressed:
                    tokens.append(token)
                    self._last_emitted_token = token

                # Append any tokens emitted by the callback.
                for emitted in ctx._emitted:
                    tokens.append(emitted)
                    self._last_emitted_token = emitted

                # Apply group stack actions in order. Pushing builds a new
                # top frame; popping steps down (never below the floor).
                for action, group_name in ctx._group_actions:
                    if action == "push":
                        self._modes = _ModeNode(group_name, self._modes)
                    elif action == "pop" and self._modes.below is not None:
                        self._modes = self._modes.below

                # Apply skip toggle if the callback changed it.
                if ctx._skip_enabled is not None:
                    self._skip_enabled = ctx._skip_enabled

                # F10: the declarative table is the default; a registered
                # callback runs first (above) and the table refines, so the
                # resulting mode governs the NEXT token match.
                self._apply_transitions(token)
            else:
                # F10: consult the declarative table so the new mode governs
                # the NEXT match. No-op when the grammar has no transitions.
                self._apply_transitions(token)
                tokens.append(token)
                self._last_emitted_token = token
            return _STEP_CONTINUE, ""

        # --- Try error patterns as fallback ---
        # Error patterns allow graceful degradation: instead of crashing,
        # the lexer emits an error token (e.g., BAD_STRING for unclosed
        # strings). The parser can then handle or report these tokens.
        error_token = (
            self._try_match_error_token() if self._scans is None
            else self._try_match_error_token_cached(self._scans)
        )
        if error_token is not None:
            tokens.append(error_token)
            return _STEP_CONTINUE, ""

        return _STEP_UNMATCHED, char

    # -- Indentation mode tokenization ----------------------------------------
    #
    # Indentation-sensitive languages like Python and Starlark use whitespace
    # to delimit blocks. Instead of braces or ``end`` keywords, the amount
    # of leading whitespace on each line determines the block structure.
    #
    # The algorithm is based on CPython's tokenizer (documented in PEP 7 and
    # the Python Language Reference, section 2.1.8). It works as follows:
    #
    # 1. Maintain an **indent stack** — a stack of indentation levels. It
    #    starts with [0] (no indentation).
    #
    # 2. At the beginning of each **logical line**:
    #    a. Count the number of leading spaces.
    #    b. If it's greater than the top of the stack → push and emit INDENT.
    #    c. If it's less → pop until we find a matching level, emitting DEDENT
    #       for each pop. If no level matches, it's an indentation error.
    #    d. If it's equal → same block, nothing to emit.
    #
    # 3. **Implicit line joining**: Inside brackets (parentheses, square
    #    brackets, curly braces), newlines are ignored. This means:
    #      f(1,
    #        2,
    #        3)
    #    is a single logical line. We track bracket depth to know when to
    #    suppress NEWLINE/INDENT/DEDENT.
    #
    # 4. **Blank lines** (lines containing only whitespace or comments) do
    #    not emit NEWLINE tokens and don't affect indentation.
    #
    # 5. At **EOF**, emit DEDENTs for every remaining indent level on the
    #    stack (plus a final NEWLINE if the file didn't end with one).

    def _tokenize_indentation(self) -> list[Token]:
        """Tokenize with Python-style indentation tracking.

        This method implements the full indentation algorithm described above.
        It processes the source line-by-line conceptually, but character-by-
        character in practice.

        Returns:
            A list of tokens with synthetic INDENT/DEDENT/NEWLINE tokens.
        """
        tokens: list[Token] = []

        # The indent stack tracks nesting levels. Each entry is the number
        # of spaces at that indentation level. Starts at 0 (top-level).
        indent_stack: list[int] = [0]

        # Bracket depth for implicit line joining. When > 0, newlines are
        # silently consumed and indentation changes are ignored.
        bracket_depth = 0

        # Track whether we're at the start of a logical line (need to
        # process indentation).
        at_line_start = True

        while self._pos < len(self._source):
            # --- Beginning of a logical line: process indentation ---
            if at_line_start and bracket_depth == 0:
                indent_tokens = self._process_line_start(indent_stack)
                if indent_tokens is None:
                    # Blank/comment-only line — was consumed, continue
                    continue
                tokens.extend(indent_tokens)
                at_line_start = False
                continue

            char = self._source[self._pos]

            # --- Skip patterns (comments, inline whitespace) ---
            if self._try_skip():
                continue

            # --- Newline handling ---
            if char == "\n":
                if bracket_depth > 0:
                    # Inside brackets: implicit line joining.
                    # Consume the newline silently — no NEWLINE token.
                    self._advance()
                else:
                    # End of a logical line: emit NEWLINE.
                    tokens.append(Token(
                        type="NEWLINE",
                        value="\\n",
                        line=self._line,
                        column=self._column,
                    ))
                    self._advance()
                    at_line_start = True
                continue

            # --- Track bracket depth for implicit line joining ---
            # Opening brackets increase depth; closing brackets decrease it.
            # This is how Python allows multi-line expressions inside brackets:
            #   x = (1 +
            #        2 +
            #        3)
            if char in "([{":
                bracket_depth += 1
            elif char in ")]}":
                bracket_depth = max(0, bracket_depth - 1)

            # --- Try each token pattern ---
            token = self._try_match_token()
            if token is not None:
                tokens.append(token)
                continue

            # --- Try error patterns as fallback ---
            error_token = self._try_match_error_token()
            if error_token is not None:
                tokens.append(error_token)
                continue

            raise LexerError(
                f"Unexpected character: {char!r}",
                line=self._line,
                column=self._column,
            )

        # --- EOF cleanup ---
        # If we didn't end with a newline, emit one.
        if tokens and tokens[-1].type != "NEWLINE":
            tokens.append(Token(
                type="NEWLINE",
                value="\\n",
                line=self._line,
                column=self._column,
            ))

        # Emit DEDENTs for each remaining indentation level.
        while len(indent_stack) > 1:
            indent_stack.pop()
            tokens.append(Token(
                type="DEDENT",
                value="",
                line=self._line,
                column=self._column,
            ))

        # Append EOF.
        tokens.append(Token(
            type="EOF",
            value="",
            line=self._line,
            column=self._column,
        ))

        return tokens

    def _tokenize_layout(self) -> list[Token]:
        return self._apply_layout(self._tokenize_standard())

    def _apply_layout(self, tokens: list[Token]) -> list[Token]:
        result: list[Token] = []
        layout_stack: list[int] = []
        pending_layouts = 0
        suppress_depth = 0

        for index, token in enumerate(tokens):
            type_name = token.type if isinstance(token.type, str) else token.type.name

            if type_name == "NEWLINE":
                result.append(token)
                next_token = self._next_layout_token(tokens, index + 1)
                if suppress_depth == 0 and next_token is not None:
                    while layout_stack and next_token.column < layout_stack[-1]:
                        result.append(self._virtual_layout_token(
                            "VIRTUAL_RBRACE", "}", next_token
                        ))
                        layout_stack.pop()

                    next_type = (
                        next_token.type
                        if isinstance(next_token.type, str)
                        else next_token.type.value
                    )
                    if (
                        layout_stack
                        and next_type != "EOF"
                        and next_token.value != "}"
                        and next_token.column == layout_stack[-1]
                    ):
                        result.append(self._virtual_layout_token(
                            "VIRTUAL_SEMICOLON", ";", next_token
                        ))
                continue

            if type_name == "EOF":
                while layout_stack:
                    result.append(
                        self._virtual_layout_token("VIRTUAL_RBRACE", "}", token)
                    )
                    layout_stack.pop()
                result.append(token)
                continue

            if pending_layouts > 0:
                if token.value == "{":
                    pending_layouts -= 1
                else:
                    for _ in range(pending_layouts):
                        layout_stack.append(token.column)
                        result.append(
                            self._virtual_layout_token("VIRTUAL_LBRACE", "{", token)
                        )
                    pending_layouts = 0

            result.append(token)

            if not self._is_virtual_layout_token(token):
                if token.value in ("(", "[", "{"):
                    suppress_depth += 1
                elif token.value in (")", "]", "}") and suppress_depth > 0:
                    suppress_depth -= 1

            if self._is_layout_keyword(token):
                pending_layouts += 1

        return result

    def _next_layout_token(self, tokens: list[Token], start_index: int) -> Token | None:
        for token in tokens[start_index:]:
            type_name = token.type if isinstance(token.type, str) else token.type.name
            if type_name != "NEWLINE":
                return token
        return None

    def _virtual_layout_token(self, type_name: str, value: str, anchor: Token) -> Token:
        return Token(
            type=type_name, value=value, line=anchor.line, column=anchor.column
        )

    def _is_virtual_layout_token(self, token: Token) -> bool:
        type_name = token.type if isinstance(token.type, str) else token.type.name
        return type_name.startswith("VIRTUAL_")

    def _is_layout_keyword(self, token: Token) -> bool:
        if not self._layout_keyword_set:
            return False
        value = token.value or ""
        return (
            value in self._layout_keyword_set
            or value.lower() in self._layout_keyword_set
        )

    def _process_line_start(
        self, indent_stack: list[int],
    ) -> list[Token] | None:
        """Process the beginning of a logical line for indentation.

        Counts leading spaces, skips blank/comment-only lines, and emits
        INDENT or DEDENT tokens as needed.

        Args:
            indent_stack: The current indentation stack (modified in place).

        Returns:
            A list of INDENT/DEDENT tokens to emit, or None if the line
            was blank/comment-only and was fully consumed.
        """
        # Count leading spaces. Tabs are not allowed in leading whitespace
        # for indentation-sensitive languages (they cause ambiguity).
        indent = 0
        while self._pos < len(self._source):
            char = self._source[self._pos]
            if char == " ":
                indent += 1
                self._advance()
            elif char == "\t":
                raise LexerError(
                    "Tab character in leading whitespace is not allowed "
                    "in indentation mode (use spaces)",
                    line=self._line,
                    column=self._column,
                )
            else:
                break

        # Check if this is a blank line or a comment-only line.
        # These don't affect indentation and don't emit NEWLINE.
        if self._pos >= len(self._source):
            return []  # EOF after whitespace
        char = self._source[self._pos]
        if char == "\n":
            # Blank line — consume and continue
            self._advance()
            return None
        if char == "#":
            # Comment-only line — consume everything up to newline
            while self._pos < len(self._source) and self._source[self._pos] != "\n":
                self._advance()
            if self._pos < len(self._source):
                self._advance()  # consume the \n
            return None

        # This is a real line with content. Compare indentation to the stack.
        tokens: list[Token] = []
        current_indent = indent_stack[-1]

        if indent > current_indent:
            # Deeper indentation → new block. Push and emit INDENT.
            indent_stack.append(indent)
            tokens.append(Token(
                type="INDENT",
                value="",
                line=self._line,
                column=1,
            ))
        elif indent < current_indent:
            # Shallower indentation → closing one or more blocks.
            # Pop the stack until we find the matching level.
            while indent_stack[-1] > indent:
                indent_stack.pop()
                tokens.append(Token(
                    type="DEDENT",
                    value="",
                    line=self._line,
                    column=1,
                ))
            # After popping, the top of the stack must equal the current
            # indent. If not, the indentation is inconsistent.
            if indent_stack[-1] != indent:
                raise LexerError(
                    f"Indentation level {indent} does not match any "
                    f"outer indentation level (stack: {indent_stack})",
                    line=self._line,
                    column=1,
                )

        return tokens

    # -- Shared helpers -------------------------------------------------------

    def _try_skip(self) -> bool:
        """Try to match and consume a skip pattern at the current position.

        Skip patterns are defined in the ``skip:`` section of a .tokens file.
        They match text that should be consumed without emitting a token —
        typically comments and inline whitespace.

        Returns:
            True if a skip pattern matched (text was consumed), False otherwise.
        """
        remaining = self._source[self._pos:]
        for pattern in self._skip_patterns:
            match = pattern.match(remaining)
            if match:
                for _ in range(len(match.group(0))):
                    self._advance()
                return True
        return False

    def _try_match_token(self) -> Token | None:
        """Try to match a token pattern at the current position.

        Uses the default group's patterns (``self._patterns``). This method
        is used by the indentation tokenizer which does not support groups.

        Returns:
            A Token if a pattern matched, None otherwise.
        """
        return self._try_match_token_in_group("default")

    def _try_match_token_in_group(self, group_name: str) -> Token | None:
        """Try to match a token pattern from a specific group.

        Tries each compiled pattern in the named group in priority order
        (first match wins). Handles keyword detection, reserved word
        checking, aliases, and string escape processing.

        F12 split this method into three reusable pieces, so the standard
        step can look at a match *before* committing to it (a reserved word
        must be reported, not raised, on the one-token-at-a-time path)::

            _patterns_for_group(group)   which patterns, in which order
            _first_match(patterns)       (definition name, text) or None
            _build_token(name, text)     the Token, cursor advanced

        Args:
            group_name: The pattern group to use (e.g., "default", "tag").

        Returns:
            A Token if a pattern matched, None otherwise.

        Raises:
            LexerError: If the match is a reserved keyword.
        """
        hit = self._first_match(self._patterns_for_group(group_name))
        if hit is None:
            return None
        return self._build_token(*hit)

    def _patterns_for_group(
        self, group_name: str,
    ) -> list[tuple[str, re.Pattern[str]]]:
        """Return the patterns to try, in priority order, for a group.

        An unknown group name falls back to the default patterns (defence in
        depth; the grammar validator rejects such names upstream).
        """
        patterns = self._group_patterns.get(group_name, self._patterns)

        # F10: a flat mode (a ``set-mode`` target) inherits the default group's
        # patterns. Its own patterns take priority (tried first below); the rest
        # fall through by appending the default patterns. Nested ``push`` regions
        # are NOT in ``_inheriting_modes`` and so stay exclusive (F04 / XML).
        if (
            group_name != "default"
            and group_name in self._inheriting_modes
        ):
            patterns = list(patterns) + self._group_patterns["default"]
        return patterns

    def _first_match(
        self, patterns: list[tuple[str, re.Pattern[str]]],
    ) -> tuple[str, str] | None:
        """Return ``(definition name, matched text)`` of the first pattern that
        matches at the cursor, or None. Consumes nothing.

        Matching runs against the remaining source as a fresh string, so
        ``^`` anchors and lookbehinds see the cursor as the start of input,
        exactly as they always have.
        """
        remaining = self._source[self._pos:]
        for token_name, pattern in patterns:
            match = pattern.match(remaining)
            if match:
                return token_name, match.group(0)
        return None

    def _build_token(self, token_name: str, value: str) -> Token:
        """Turn a match into a Token and advance the cursor past it.

        Raises:
            LexerError: If ``value`` is a reserved keyword (via
                ``_resolve_token_type``). Nothing is consumed in that case.
        """
        original_value = self._original_source[
            self._pos : self._pos + len(value)
        ]
        start_line = self._line
        start_column = self._column

        # Determine the token type for this match.
        token_type = self._resolve_token_type(token_name, value)

        # Handle STRING tokens: strip quotes and process escapes.
        # We check the effective type (after alias resolution) so
        # that STRING_DQ -> STRING still gets escape processing.
        #
        # Escape mode controls what happens to STRING values:
        # - None (default): strip quotes AND process escape sequences
        # - "none": strip quotes only, leave escapes as-is
        #
        # IMPORTANT: use the original (non-lowercased) source for
        # the string body so that 'Ada' tokenizes as STRING("Ada"),
        # not STRING("ada"). The lowercased source is only for
        # pattern matching; string content should be case-preserved.
        effective_name = self._alias_map.get(token_name, token_name)
        if effective_name == "STRING" or token_name == "STRING":
            inner = original_value[1:-1]
            if self._escape_mode != "none":
                inner = self._process_escapes(inner)
            token = Token(
                type=token_type,
                value=inner,
                line=start_line,
                column=start_column,
            )
        else:
            # In case-insensitive mode, KEYWORD values are normalised
            # to uppercase so that "select", "SELECT", and "Select"
            # all produce a KEYWORD token with value "SELECT".
            # ``@case_insensitive true`` grammars preserve the
            # original spelling for non-keyword tokens, while
            # legacy ``case_sensitive=False`` grammars keep the
            # historic lowercased value emission.
            emit_value = (
                original_value if self._case_insensitive else value
            )
            if self._case_insensitive and token_type in (
                TokenType.KEYWORD, "KEYWORD"
            ):
                emit_value = value.upper()
            token = Token(
                type=token_type,
                value=emit_value,
                line=start_line,
                column=start_column,
            )

        # Advance position by the number of characters matched.
        for _ in range(len(value)):
            self._advance()

        return token

    def _try_match_error_token(self) -> Token | None:
        """Try to match an error pattern at the current position.

        Error patterns are a fallback — they are only tried when no normal
        token pattern matches. This allows graceful degradation for malformed
        inputs. For example, CSS can emit a ``BAD_STRING`` token for an
        unclosed string instead of crashing with a ``LexerError``.

        Error tokens are emitted with the pattern name as the token type
        (e.g., ``"BAD_STRING"``). Downstream consumers can check for these
        error token types and report or recover accordingly.

        Returns:
            A Token if an error pattern matched, None otherwise.
        """
        remaining = self._source[self._pos:]

        for error_name, pattern in self._error_patterns:
            match = pattern.match(remaining)
            if match:
                value = match.group(0)
                start_line = self._line
                start_column = self._column

                token = Token(
                    type=error_name,
                    value=value,
                    line=start_line,
                    column=start_column,
                )

                for _ in range(len(value)):
                    self._advance()

                return token

        return None

    # -- F12: the scan cache ----------------------------------------------------
    #
    # The cached twins of ``_try_skip``, ``_first_match`` and
    # ``_try_match_error_token``. Each looks the scan up first and runs it
    # only on a miss; what happens after the scan (advancing the cursor,
    # building the token) is the same as in the uncached method.

    def _try_skip_cached(self, scans: _ScanCache) -> bool:
        """``_try_skip`` through the scan cache."""
        pos = self._pos
        if pos in scans.skips:
            length = scans.skips[pos]
        else:
            scans.runs += 1
            length = None
            remaining = self._source[pos:]
            for pattern in self._skip_patterns:
                match = pattern.match(remaining)
                if match:
                    length = len(match.group(0))
                    break
            scans.skips[pos] = length
        if length is None:
            return False
        for _ in range(length):
            self._advance()
        return True

    def _first_match_cached(
        self, scans: _ScanCache, group: str,
    ) -> tuple[str, str] | None:
        """``_first_match(_patterns_for_group(group))`` through the cache.

        An unknown group scans the default patterns (see
        ``_patterns_for_group``), so it is filed under ``"default"``.
        """
        key = (
            self._pos,
            group if group in self._group_patterns else "default",
        )
        if key in scans.tokens:
            return scans.tokens[key]
        scans.runs += 1
        hit = self._first_match(self._patterns_for_group(group))
        scans.tokens[key] = hit
        return hit

    def _try_match_error_token_cached(self, scans: _ScanCache) -> Token | None:
        """``_try_match_error_token`` through the scan cache."""
        if not self._error_patterns:
            return None  # nothing to scan, so nothing to count
        pos = self._pos
        if pos in scans.errors:
            hit = scans.errors[pos]
        else:
            scans.runs += 1
            hit = None
            remaining = self._source[pos:]
            for error_name, pattern in self._error_patterns:
                match = pattern.match(remaining)
                if match:
                    hit = (error_name, match.group(0))
                    break
            scans.errors[pos] = hit
        if hit is None:
            return None
        error_name, value = hit
        token = Token(
            type=error_name, value=value, line=self._line, column=self._column,
        )
        for _ in range(len(value)):
            self._advance()
        return token

    @property
    def scan_count(self) -> int:
        """The pattern scans the one-token-at-a-time API has actually run.

        One per position and pattern list it lexed at (skip and error scans
        included), however often ``restore`` rewound over them; see "The
        Scan Cache" above. 0 for a lexer that only ran ``tokenize()``, which
        never uses the cache. It is deterministic, so tests can assert that
        re-reading never rescans where a timing assertion would be flaky.
        """
        return 0 if self._scans is None else self._scans.runs

    # -- F10: declarative mode transitions ------------------------------------

    @staticmethod
    def _transition_key(token: Token) -> str:
        """Return the grammar token NAME used to match transition rules (F10).

        Token identity in a ``.tokens`` grammar is UPPER_SNAKE (``NAME``,
        ``SLASH``, ``RPAREN``, ``KEYWORD``, ...). A matched token's ``type`` is
        either a string (custom token names and promoted ``KEYWORD``) — returned
        verbatim — or a ``TokenType`` enum member whose ``.name`` is already the
        UPPER_SNAKE grammar name (unlike Rust's CamelCase variants, so no
        inverse table is needed here).
        """
        ttype = token.type
        if isinstance(ttype, str):
            return ttype
        # TokenType enum member — its name is the UPPER_SNAKE grammar key.
        return ttype.name

    def _apply_transitions(self, token: Token) -> None:
        """Apply the declarative mode-transition table after ``token`` is emitted.

        The first rule whose trigger token-name, optional ``in MODE`` guard, and
        optional keyword-value guard all match wins; its actions mutate the
        active-mode register (top of the group stack) and/or the skip flag:

        - ``set_mode`` — replace the active mode in place (flat toggle, no depth
          change). This is how JS regex-vs-division position is tracked.
        - ``push`` / ``pop`` — F04 nested-region save/restore (templates).
        - ``enable_skip`` / ``disable_skip`` — toggle skip processing.

        No-op when the table is empty (behaviour identical to F04).
        """
        if not self._transitions:
            return
        key = self._transition_key(token)
        active = self._modes.group

        matched_actions = None
        for rule in self._transitions:
            if key not in rule.on_tokens:
                continue
            if rule.in_mode is not None and rule.in_mode != active:
                continue
            if rule.on_value is not None and rule.on_value != token.value:
                continue
            matched_actions = rule.actions
            break

        if matched_actions is None:
            return
        for action in matched_actions:
            # The group stack is persistent (see ``_ModeNode``): every action
            # builds or selects a frame, never edits one in place.
            if action.kind == "set_mode":
                if action.target is not None:
                    self._modes = self._replace_top_mode(action.target)
            elif action.kind == "push":
                if action.target is not None:
                    self._modes = _ModeNode(action.target, self._modes)
            elif action.kind == "pop":
                if self._modes.below is not None:
                    self._modes = self._modes.below
            elif action.kind == "enable_skip":
                self._skip_enabled = True
            elif action.kind == "disable_skip":
                self._skip_enabled = False

    def _root_mode(self, group: str) -> _ModeNode:
        """Return the shared depth-1 stack frame for ``group``.

        Frames are immutable, so one frame per group serves every lexer
        state that has only that group on its stack.
        """
        node = self._mode_roots.get(group)
        if node is None:
            node = _ModeNode(group, None)
            self._mode_roots[group] = node
        return node

    def _replace_top_mode(self, group: str) -> _ModeNode:
        """Return a stack equal to the current one with its top replaced
        by ``group`` (an F10 ``set-mode``), sharing every frame below."""
        below = self._modes.below
        if below is None:
            return self._root_mode(group)
        return _ModeNode(group, below)

    def _advance(self) -> None:
        """Move position forward by one character, tracking line and column.

        When we encounter a newline character, we increment the line counter
        and reset the column to 1. For all other characters, we just increment
        the column.
        """
        if self._pos < len(self._source):
            if self._source[self._pos] == "\n":
                self._line += 1
                self._column = 1
            else:
                self._column += 1
            self._pos += 1

    def _resolve_token_type(
        self, token_name: str, value: str,
    ) -> TokenType | str:
        """Map a token definition name to a token type for emission.

        The resolution order:

        1. **Reserved keyword check**: If the effective type is NAME and the
           value is a reserved keyword, raise a LexerError immediately.

        2. **Keyword detection**: If the effective type is NAME and the value
           is a keyword, return KEYWORD (or the string "KEYWORD" in extended
           mode).

        3. **Alias resolution**: If the definition has an alias, use the alias
           name as the token type (e.g., STRING_DQ → STRING).

        4. **Enum mapping**: Try to find a matching TokenType enum member.
           This provides backward compatibility with simple grammars.

        5. **String fallback**: If no enum member exists, use the token name
           as a string. This handles Starlark's 45+ custom token names.

        Args:
            token_name: The definition name from the grammar
                (e.g., ``"NAME"``, ``"STRING_DQ"``, ``"FLOOR_DIV"``).
            value: The actual matched text from the source code.

        Returns:
            A TokenType enum member or a string token type name.
        """
        # Resolve alias: STRING_DQ → STRING, FLOOR_DIV_EQUALS → FLOOR_DIV_EQUALS
        effective_name = self._alias_map.get(token_name, token_name)

        # Reserved keyword check — error on reserved identifiers.
        # In Starlark, "class", "import", etc. are reserved. Using them
        # is a lex error rather than a confusing parse error.
        # In case-insensitive mode, compare the uppercased value so that
        # "CLASS", "class", and "Class" all trigger the same error.
        if self._is_reserved(token_name, value):
            raise self._reserved_error(value)
        lookup_value = value.upper() if self._case_insensitive else value

        # Keyword detection — reclassify NAME → KEYWORD when the value
        # matches a known keyword.
        # In case-insensitive mode we test against the uppercase lookup value
        # (the set already stores entries in uppercase, see __init__).
        if effective_name == "NAME" and lookup_value in self._keyword_set:
            try:
                return TokenType.KEYWORD
            except (KeyError, AttributeError):
                return "KEYWORD"

        # Try to map to a TokenType enum member (backward compatibility).
        try:
            return TokenType[effective_name]
        except KeyError:
            # No enum member — use the string name. This is the normal
            # path for extended grammars (Starlark, etc.) that define
            # token names beyond the basic TokenType enum.
            return effective_name

    def _is_reserved(self, token_name: str, value: str) -> bool:
        """Return True if this match is a reserved keyword (a lex error).

        Only a match whose effective type (after alias resolution) is NAME
        can be reserved. Case-insensitive grammars compare the uppercased
        value, because ``_reserved_set`` stores uppercase entries there.
        """
        effective_name = self._alias_map.get(token_name, token_name)
        lookup_value = value.upper() if self._case_insensitive else value
        return effective_name == "NAME" and lookup_value in self._reserved_set

    def _reserved_error(self, value: str) -> LexerError:
        """Build the LexerError that tokenize() raises for a reserved word.

        The position is the cursor, which still sits at the start of the
        word: nothing is consumed before a reserved word is reported.
        """
        return LexerError(
            f"Reserved keyword '{value}' cannot be used as an identifier",
            line=self._line,
            column=self._column,
        )

    @staticmethod
    def _process_escapes(s: str) -> str:
        r"""Process escape sequences in a string value.

        This handles the same escape sequences as the hand-written lexer:

        - ``\n`` becomes a newline character
        - ``\t`` becomes a tab character
        - ``\\`` becomes a literal backslash
        - ``\"`` becomes a literal double quote
        - Any other ``\X`` becomes just ``X`` (unknown escapes pass through)

        This ensures that ``GrammarLexer`` produces identical string values
        to the hand-written ``Lexer``.

        Args:
            s: The raw string content (after removing surrounding quotes).

        Returns:
            The string with escape sequences resolved.
        """
        result: list[str] = []
        i = 0
        while i < len(s):
            if s[i] == "\\" and i + 1 < len(s):
                next_char = s[i + 1]

                # Standard escape sequences. This map covers all escapes
                # defined by JSON (RFC 8259 section 7) and most programming
                # languages. Previously only \n, \t, \\, and \" were handled;
                # \b, \f, \r, and \/ were added for JSON support.
                escape_map = {
                    "n": "\n",      # line feed
                    "t": "\t",      # tab
                    "r": "\r",      # carriage return
                    "b": "\b",      # backspace
                    "f": "\f",      # form feed
                    "\\": "\\",     # literal backslash
                    '"': '"',       # literal double quote
                    "/": "/",       # solidus (JSON allows \/ as an escape)
                }

                if next_char in escape_map:
                    result.append(escape_map[next_char])
                    i += 2
                elif next_char == "u" and i + 5 < len(s):
                    # Unicode escape: \uXXXX where XXXX is exactly 4 hex digits.
                    # This is required by JSON (RFC 8259) and supported by most
                    # programming languages. We validate that the 4 characters
                    # after \u are valid hex digits, then convert to the
                    # corresponding Unicode character.
                    hex_str = s[i + 2 : i + 6]
                    if len(hex_str) == 4 and all(
                        c in "0123456789abcdefABCDEF" for c in hex_str
                    ):
                        result.append(chr(int(hex_str, 16)))
                        i += 6
                    else:
                        # Invalid hex digits — pass through as-is.
                        result.append(next_char)
                        i += 2
                else:
                    # Unknown escape — pass through the escaped character.
                    result.append(next_char)
                    i += 2
            else:
                result.append(s[i])
                i += 1
        return "".join(result)
