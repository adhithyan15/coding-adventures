"""Grammar-Driven Parser — Parsing from .grammar Files
======================================================

Instead of hardcoding grammar rules as Python methods (one method per rule),
this parser reads grammar rules from a .grammar file and interprets them
at runtime. The same Python code can parse Python, Ruby, or any language —
just swap the .grammar file.

This is how tools like ANTLR and Yacc work: you define a grammar, the tool
generates (or interprets) a parser. We're doing the same thing at runtime.

=============================================================================
WHY A GRAMMAR-DRIVEN PARSER?
=============================================================================

The hand-written ``Parser`` in ``parser.py`` is great for learning — you can
see exactly how each grammar rule maps to a Python method. But it has a
limitation: the grammar is *baked into the code*. If you want to change the
grammar (add a new operator, a new statement type), you have to modify Python
code.

A grammar-driven parser separates the *grammar* from the *parsing engine*.
The grammar lives in a ``.grammar`` file (like ``python.grammar``), and the
parsing engine reads that file and follows its rules. To support a new
language, you write a new ``.grammar`` file — no Python changes needed.

This separation of concerns is the same principle behind:

- **ANTLR**: You write a ``.g4`` grammar file, ANTLR generates a parser.
- **Yacc/Bison**: You write a ``.y`` grammar file, the tool generates C code.
- **PEG parsers**: You write a PEG grammar, the runtime interprets it.

Our approach is closest to PEG (Parsing Expression Grammars) — we interpret
the grammar at runtime with backtracking, rather than generating code ahead
of time.

=============================================================================
HOW IT WORKS
=============================================================================

The ``GrammarParser`` receives two inputs:

1. A ``ParserGrammar`` — the parsed representation of a ``.grammar`` file,
   produced by ``grammar_tools.parse_parser_grammar()``. This contains a list
   of ``GrammarRule`` objects, each with a name and a body (a tree of EBNF
   elements like ``Sequence``, ``Alternation``, ``Repetition``, etc.).

2. A list of ``Token`` objects — the output of the lexer.

The parser walks the grammar rule tree, trying to match each element against
the token stream. The key insight is that each EBNF element type has a
natural interpretation:

- **RuleReference** (uppercase, e.g., ``NUMBER``): Match a token of that type.
- **RuleReference** (lowercase, e.g., ``expression``): Recursively parse that
  grammar rule.
- **Sequence** (``A B C``): Match A, then B, then C — all must succeed.
- **Alternation** (``A | B | C``): Try A first; if it fails, backtrack and
  try B; if B fails, try C.
- **Repetition** (``{ A }``): Match A zero or more times.
- **Optional** (``[ A ]``): Match A zero or one time.
- **Literal** (``"++"``): Match a token whose text value is exactly that string.
- **Group** (``( A )``): Just a parenthesized sub-expression.

=============================================================================
BACKTRACKING AND PACKRAT MEMOIZATION
=============================================================================

When an ``Alternation`` tries its first choice and it fails, the parser needs
to "undo" any tokens it consumed during that failed attempt. This is called
**backtracking**. We implement it by saving the position before each attempt
and restoring it on failure.

Backtracking makes the parser simple but potentially slow for ambiguous
grammars (exponential in the worst case). To prevent this, we use **packrat
memoization**: the first time we try to parse a given rule at a given
position, we cache the result. If we ever try the same (rule, position) pair
again, we return the cached result immediately.

This is the key insight behind `Packrat Parsing
<https://en.wikipedia.org/wiki/Parsing_expression_grammar#Packrat_parsing>`_:
memoization converts a potentially exponential backtracking parser into one
that runs in O(n × R) time, where n is the input length and R is the number
of grammar rules. The space cost is also O(n × R), but for the grammar
sizes we handle (< 100 rules), this is entirely acceptable.

=============================================================================
SIGNIFICANT NEWLINES
=============================================================================

Some grammars explicitly reference ``NEWLINE`` tokens (e.g., Starlark's
grammar uses NEWLINE as a statement terminator). In these grammars, newlines
are **significant** — the parser must not skip them.

Other grammars (like the simple ``python.grammar`` for expressions) don't
reference NEWLINE at all. In those grammars, newlines are **insignificant**
and the parser skips them automatically when matching token references.

The parser detects which mode to use by scanning the grammar rules for
NEWLINE references. If any rule mentions NEWLINE, newlines become significant.

=============================================================================
STRING-BASED TOKEN TYPES
=============================================================================

The grammar-driven lexer can emit tokens with either ``TokenType`` enum
values (for simple grammars) or string-based types (for extended grammars
like Starlark that define 45+ custom token names). The parser handles both
by comparing token types flexibly:

- If the token type is a ``TokenType`` enum member, compare by name.
- If the token type is a string, compare directly.

This means the parser works with both the hand-written lexer (enum types)
and the grammar-driven lexer (string or enum types) interchangeably.

=============================================================================
GENERIC AST NODES
=============================================================================

Unlike the hand-written parser (which produces specific nodes like
``NumberLiteral``, ``BinaryOp``, etc.), the grammar-driven parser produces
**generic** ``ASTNode`` objects. Each node records:

- ``rule_name``: Which grammar rule produced it (e.g., "expression", "factor").
- ``children``: The matched elements — a mix of sub-nodes and raw tokens.

This makes the grammar-driven parser language-agnostic. The same ``ASTNode``
type works for Python, Ruby, JavaScript, or any language whose grammar is
written in a ``.grammar`` file.

The trade-off is that consumers (like a bytecode compiler) need to inspect
``rule_name`` and walk ``children`` to extract meaning, rather than pattern-
matching on specific node types. An adapter layer can bridge this gap if
needed.
"""

from __future__ import annotations

from collections.abc import Callable, Iterable
from dataclasses import dataclass
from typing import Any

from grammar_tools import (
    MAX_RELEX_PAIRS,
    Alternation,
    GrammarRule,
    Group,
    Literal,
    NegativeLookahead,
    OneOrMoreRepetition,
    ParserGrammar,
    PositiveLookahead,
    RelexRule,
    Repetition,
    RuleReference,
    SeparatedRepetition,
    Sequence,
)
from grammar_tools import (
    Optional as OptionalElement,
)
from lexer import Token, TokenType

from lang_parser.relex import LazyState, RelexEntry, RelexStats
from lang_parser.token_source import (
    LexerTokenSource,
    ResumableLexer,
    TokenSourceError,
    is_eof,
    token_has_type,
)

# A grammar element is any node in the EBNF rule tree.
GrammarElement = (
    Sequence
    | Alternation
    | Repetition
    | OptionalElement
    | Group
    | RuleReference
    | Literal
    | PositiveLookahead
    | NegativeLookahead
    | OneOrMoreRepetition
    | SeparatedRepetition
)

# =============================================================================
# GENERIC AST NODES
# =============================================================================


@dataclass
class ASTNode:
    """A generic AST node produced by grammar-driven parsing.

    Every node in the grammar-driven AST is an instance of this class.
    The ``rule_name`` tells you *what* grammar rule created the node, and
    ``children`` contains the matched sub-structure.

    Position fields (``start_line``, ``start_column``, ``end_line``,
    ``end_column``) are computed from the first and last leaf tokens in
    the children tree. They are None for nodes with no token descendants
    (e.g., empty repetitions).

    Attributes:
        rule_name: Which grammar rule produced this node.
        children: The matched elements — a mix of ``ASTNode`` and ``Token``.
        start_line: 1-based line number of the first token in this node's span.
        start_column: 1-based column of the first token in this node's span.
        end_line: 1-based line number of the last token in this node's span.
        end_column: 1-based column of the last token in this node's span.
    """

    rule_name: str
    children: list[ASTNode | Token]
    start_line: int | None = None
    start_column: int | None = None
    end_line: int | None = None
    end_column: int | None = None

    @property
    def is_leaf(self) -> bool:
        """True if this node wraps a single token (no sub-structure)."""
        return len(self.children) == 1 and isinstance(self.children[0], Token)

    @property
    def token(self) -> Token | None:
        """The token if this is a leaf node, None otherwise."""
        if self.is_leaf and isinstance(self.children[0], Token):
            return self.children[0]
        return None


# =============================================================================
# PARSE ERROR
# =============================================================================


class GrammarParseError(Exception):
    """Error during grammar-driven parsing.

    Raised when the grammar-driven parser encounters a token that doesn't
    match any of the expected grammar alternatives.

    Attributes:
        token: The token where the error was detected, or None if at EOF.
    """

    def __init__(self, message: str, token: Token | None = None) -> None:
        self.token = token
        if token:
            super().__init__(
                f"Parse error at {token.line}:{token.column}: {message}"
            )
        else:
            super().__init__(f"Parse error: {message}")


# =============================================================================
# F12: THE REFUSALS OF A LAZY PARSE
# =============================================================================
#
# A parser built with ``GrammarParser.with_lexer`` can fail in ways a parser
# over a token list cannot: it re-reads tokens, so it can run out of its
# re-read allowance, and it drives a lexer, which can fail. Each refusal is a
# ``GrammarParseError`` subclass (so code that catches parse errors keeps
# working) whose message starts with a fixed text, the same text as the Go
# port's ``ErrRelexLimit`` and its neighbours:
#
#   error                     message starts with
#   ------------------------  ------------------------------------------------
#   RelexLimitError           re-lex limit exceeded; ...    (N attempts)
#   RelexBudgetError          re-lex work budget exceeded; ... (spent > budget)
#   LexerFailedError          the lexer failed: <the lexer's message>
#   LazyParserReusedError     this parser already ran; ...
#   LazyPreParseHooksError    pre-parse hooks need the whole token list; ...
#   InputDoesNotLexError      the input does not lex to its end
#
# The first two fail CLOSED: over a limit the parse stops with an error,
# never with a guess.

RELEX_LIMIT_MESSAGE = "re-lex limit exceeded; the input is too ambiguous to parse"
RELEX_BUDGET_MESSAGE = (
    "re-lex work budget exceeded; the input is too ambiguous to parse"
)
LEXER_FAILED_MESSAGE = "the lexer failed"
LAZY_PARSER_REUSED_MESSAGE = (
    "this parser already ran; build a new one with GrammarParser.with_lexer"
)
LAZY_PRE_PARSE_HOOKS_MESSAGE = (
    "pre-parse hooks need the whole token list; a parser built with "
    "GrammarParser.with_lexer reads tokens lazily"
)
INPUT_DOES_NOT_LEX_MESSAGE = "the input does not lex to its end"


class _LazyRefusal(GrammarParseError):
    """Base of the F12 refusals: a fixed message plus an optional detail.

    Attributes:
        detail: The part after the fixed text (an attempt count, the work
            spent against the budget, the lexer's message), or None.
    """

    base_message = ""

    def __init__(self, detail: str | None = None, token: Token | None = None) -> None:
        self.detail = detail
        message = self.base_message
        if detail is not None:
            message = self._with_detail(message, detail)
        super().__init__(message, token)

    @staticmethod
    def _with_detail(message: str, detail: str) -> str:
        return f"{message} ({detail})"


class RelexLimitError(_LazyRefusal):
    """More re-read attempts than the cap allows (detail: "N attempts")."""

    base_message = RELEX_LIMIT_MESSAGE


class RelexBudgetError(_LazyRefusal):
    """Re-reading cost more than the work budget (detail: "spent > budget")."""

    base_message = RELEX_BUDGET_MESSAGE


class LexerFailedError(_LazyRefusal):
    """The lexer raised, or broke its contract; its message follows."""

    base_message = LEXER_FAILED_MESSAGE

    @staticmethod
    def _with_detail(message: str, detail: str) -> str:
        return f"{message}: {detail}"


class LazyParserReusedError(_LazyRefusal):
    """``parse()`` called twice on a lazy parser, which reads its lexer once."""

    base_message = LAZY_PARSER_REUSED_MESSAGE


class LazyPreParseHooksError(_LazyRefusal):
    """Pre-parse hooks need the whole token list, which a lazy parse never has."""

    base_message = LAZY_PRE_PARSE_HOOKS_MESSAGE


class InputDoesNotLexError(_LazyRefusal):
    """The stream ended at text that does not lex, not at EOF."""

    base_message = INPUT_DOES_NOT_LEX_MESSAGE


class _Refused(Exception):
    """Carries a refusal out of the parse, past every rule.

    Deliberately NOT a ``GrammarParseError``: the rule-reference matcher
    catches those as "this rule did not match" and tries the next
    alternative, which would turn "stop, over the budget" into "keep
    going". ``parse()`` unwraps it.
    """

    def __init__(self, error: GrammarParseError) -> None:
        super().__init__(str(error))
        self.error = error


# =============================================================================
# HELPER: TOKEN TYPE NAME EXTRACTION
# =============================================================================


# =============================================================================
# F12: LEX_ERROR TOKENS ARE NEVER CONSUMED
# =============================================================================
#
# The grammar lexer's one-token-at-a-time API (``GrammarLexer.next_token``,
# F12) does not raise on text it cannot lex. It returns a token of type
# ``"LEX_ERROR"`` instead (one character, or a whole reserved word), so that
# a wrong guess about a context-dependent token fails the parse only if the
# parser actually needs that text. Every later token is EOF.
#
# That design is sound only if NO grammar element ever accepts a LEX_ERROR.
# Two elements could:
#
# - a **literal** (``"enum"``) matches by text alone, so with ``enum``
#   reserved, ``x.enum`` would parse with the error token standing in for
#   the keyword;
# - a **token reference** matches by type name, so a grammar that happens to
#   name a token ``LEX_ERROR`` would accept one.
#
# Both refuse it below. Since nothing can step over a LEX_ERROR, the EOF the
# lexer returns after it is unreachable, so it can never count as a
# successful end of input either: ``parse()`` stops in front of the
# LEX_ERROR and reports it.
#
# The value equals ``lexer.LEX_ERROR_TYPE_NAME``. It is spelled out here so
# that this module still imports against a lexer that predates F12; a test
# pins the two together.

LEX_ERROR_TYPE_NAME = "LEX_ERROR"


def _is_lex_error(token: Token) -> bool:
    """True if ``token`` is an F12 LEX_ERROR, which no element may consume."""
    return _token_type_name(token) == LEX_ERROR_TYPE_NAME


def _token_type_name(token: Token) -> str:
    """Extract the type name from a token, handling both enum and string types.

    When the lexer emits tokens with ``TokenType`` enum values, we extract
    the ``.name`` attribute (e.g., ``TokenType.NUMBER`` → ``"NUMBER"``).
    When the lexer emits tokens with string types (from extended grammars),
    we use the string directly (e.g., ``"INT"`` → ``"INT"``).

    Args:
        token: A token to extract the type name from.

    Returns:
        The type name as a string.
    """
    if isinstance(token.type, str):
        return token.type
    return token.type.name


# =============================================================================
# THE GRAMMAR-DRIVEN PARSER
# =============================================================================


class GrammarParser:
    """A parser driven by a ParserGrammar (parsed from a .grammar file).

    This parser interprets EBNF grammar rules at runtime, using backtracking
    with packrat memoization. It produces a tree of generic ``ASTNode``
    objects.

    ==========================================================================
    HOW TO USE
    ==========================================================================

    1. Parse a ``.grammar`` file using ``grammar_tools.parse_parser_grammar()``.
    2. Tokenize source code using ``lexer.Lexer`` or ``lexer.GrammarLexer``.
    3. Feed both to ``GrammarParser`` and call ``.parse()``.

    Example::

        from grammar_tools import parse_parser_grammar
        from lexer import Lexer

        grammar = parse_parser_grammar(open("python.grammar").read())
        tokens = Lexer("x = 1 + 2").tokenize()
        ast = GrammarParser(tokens, grammar).parse()

    Attributes:
        _tokens: The complete list of tokens from the lexer.
        _grammar: The parsed grammar (from a .grammar file).
        _pos: Current position in the token list.
        _rules: Lookup dict mapping rule names to GrammarRule objects.
        _newlines_significant: Whether NEWLINE tokens should be matched
            explicitly (True) or skipped automatically (False).
        _memo: Packrat memoization cache. Maps (rule_name, position) to
            (result, end_position) for O(1) re-parsing of the same rule
            at the same position.
        _furthest_pos: The furthest position reached during parsing. Used
            for error reporting — the furthest position is often the best
            indicator of where the actual error is.
        _furthest_expected: What was expected at the furthest position.
    """

    def __init__(self, tokens: list[Token], grammar: ParserGrammar) -> None:
        """Initialize the grammar-driven parser.

        Args:
            tokens: A list of Token objects from the lexer, typically ending
                with an EOF token.
            grammar: A ParserGrammar containing the rules to parse by.
        """
        self._tokens = tokens
        self._grammar = grammar
        self._pos = 0

        # Build a lookup dict: rule_name -> GrammarRule
        self._rules: dict[str, GrammarRule] = {
            rule.name: rule for rule in grammar.rules
        }

        # Detect whether newlines are significant in this grammar.
        # If any rule references NEWLINE as a token, newlines are significant
        # and the parser must not skip them. Otherwise, newlines are
        # insignificant whitespace (like in simple expression grammars).
        self._newlines_significant = self._grammar_references_newline()

        # Packrat memoization cache.
        # Key: (rule_name, position_before_parsing)
        # Value: (result_children_or_None, position_after_parsing)
        self._memo: dict[tuple[str, int], tuple[list[ASTNode | Token] | None, int]] = {}

        # Furthest failure tracking for better error messages.
        self._furthest_pos = 0
        self._furthest_expected: list[str] = []

        # Transform hooks — pluggable pipeline stages for language-specific
        # processing. See the lexer's hooks for the general pattern.
        self._pre_parse_hooks: list[Callable[[list[Token]], list[Token]]] = []
        self._post_parse_hooks: list[Callable[[ASTNode], ASTNode]] = []

        # F12: set by ``with_lexer`` for a parser that lexes as it goes;
        # None for a parser over a token list, whose code path never looks
        # at any of these.
        self._lazy: LazyState | None = None
        self._lazy_used = False
        # Test knob: drop every finished memo entry on each accepted re-read
        # and each undo, instead of the precise invalidation (see
        # ``LazyState.wipe``). Sound but slow; tests compare the two.
        self._relex_conservative_memo = False

    def add_pre_parse(self, hook: Callable[[list[Token]], list[Token]]) -> None:
        """Register a token transform to run before parsing.

        The hook receives the token list and returns a (possibly modified)
        token list. Runs after all lexer hooks have completed.

        Use cases:
        - Token-level disambiguation
        - Injecting synthetic tokens for parser guidance

        Args:
            hook: A function list[Token] → list[Token].
        """
        self._pre_parse_hooks.append(hook)

    def add_post_parse(self, hook: Callable[[ASTNode], ASTNode]) -> None:
        """Register an AST transform to run after parsing.

        The hook receives the root ASTNode and returns a (possibly modified)
        ASTNode. Multiple hooks compose left-to-right.

        Use cases:
        - Lisp defmacro expansion
        - Desugaring (syntactic sugar → core forms)
        - AST optimization passes

        Args:
            hook: A function ASTNode → ASTNode.
        """
        self._post_parse_hooks.append(hook)

    def _grammar_references_newline(self) -> bool:
        """Check if any grammar rule references the NEWLINE token.

        Walks all grammar rules looking for RuleReference(name="NEWLINE",
        is_token=True). If found, newlines are significant in this grammar
        and the parser should not skip them.

        Returns:
            True if any rule references NEWLINE, False otherwise.
        """
        for rule in self._grammar.rules:
            if self._element_references_newline(rule.body):
                return True
        return False

    def _element_references_newline(
        self,
        element: GrammarElement,
    ) -> bool:
        """Recursively check if a grammar element references NEWLINE."""
        if isinstance(element, RuleReference):
            return element.is_token and element.name == "NEWLINE"
        if isinstance(element, Sequence):
            return any(self._element_references_newline(e) for e in element.elements)
        if isinstance(element, Alternation):
            return any(self._element_references_newline(c) for c in element.choices)
        if isinstance(
            element,
            (
                Repetition,
                OptionalElement,
                Group,
                PositiveLookahead,
                NegativeLookahead,
                OneOrMoreRepetition,
            ),
        ):
            return self._element_references_newline(element.element)
        if isinstance(element, SeparatedRepetition):
            return (
                self._element_references_newline(element.element)
                or self._element_references_newline(element.separator)
            )
        return False

    def parse(self) -> ASTNode:
        """Parse the token stream using the first grammar rule as entry point.

        The parsing pipeline has three stages:

        1. **Pre-parse hooks** — transform the token list before parsing.
           Each hook receives a token list and returns a token list. Multiple
           hooks compose left-to-right (A → B → C).

        2. **Core parsing** — the existing grammar-driven recursive descent
           parser, using the first rule as the start symbol.

        3. **Post-parse hooks** — transform the AST after parsing.
           Each hook receives an ASTNode and returns an ASTNode.

        When no hooks are registered, this is equivalent to the original
        parse() — zero overhead.

        Returns:
            An ASTNode representing the complete parse tree.

        Raises:
            GrammarParseError: If the grammar has no rules, the input doesn't
                match, or there are unconsumed tokens.
        """
        # F12: a parser built with with_lexer has its own entry point.
        if self._lazy is not None:
            return self._parse_lazy()

        # Stage 1: Pre-parse hooks transform the token list.
        # Common use cases: token disambiguation, injecting synthetic tokens.
        # Each hook is list[Token] → list[Token].
        if self._pre_parse_hooks:
            tokens = self._tokens
            for hook in self._pre_parse_hooks:
                tokens = hook(tokens)
            self._tokens = tokens

        if not self._grammar.rules:
            raise GrammarParseError("Grammar has no rules")

        entry_rule = self._grammar.rules[0]
        result = self._parse_rule(entry_rule.name)

        # Skip trailing newlines (insignificant whitespace at end of file).
        while self._pos < len(self._tokens):
            tok = self._current()
            type_name = _token_type_name(tok)
            if type_name == "NEWLINE":
                self._pos += 1
            else:
                break

        # Verify we consumed all tokens (except EOF).
        if self._pos < len(self._tokens):
            tok = self._current()
            type_name = _token_type_name(tok)
            if type_name != "EOF":
                # Use furthest failure info for a better error message.
                if self._furthest_expected and self._furthest_pos > self._pos:
                    expected_str = " or ".join(self._furthest_expected[:5])
                    furthest_tok = (
                        self._tokens[self._furthest_pos]
                        if self._furthest_pos < len(self._tokens)
                        else tok
                    )
                    raise GrammarParseError(
                        f"Expected {expected_str}, got "
                        f"{furthest_tok.value!r}",
                        furthest_tok,
                    )
                raise GrammarParseError(
                    f"Unexpected token: {tok.value!r}",
                    tok,
                )

        # Stage 3: Post-parse hooks transform the AST.
        # Common use cases: Lisp defmacro expansion, desugaring,
        # AST optimization passes. Each hook is ASTNode → ASTNode.
        if self._post_parse_hooks:
            for hook in self._post_parse_hooks:
                result = hook(result)

        return result

    # =========================================================================
    # HELPERS
    # =========================================================================

    def _current(self) -> Token:
        """Get the current token without consuming it.

        If past the end of the token list, returns the last token (EOF).
        """
        if self._pos < len(self._tokens):
            return self._tokens[self._pos]
        return self._tokens[-1]  # EOF

    def _record_failure(self, expected: str) -> None:
        """Record an expected token/rule at the current position.

        If the current position is the furthest we've reached, update
        the furthest failure info. If it's further than the previous
        furthest, reset the expected list.

        This information is used for error messages: "Expected X or Y,
        got Z" is much more helpful than "Unexpected token: Z".
        """
        if self._pos > self._furthest_pos:
            self._furthest_pos = self._pos
            self._furthest_expected = [expected]
        elif self._pos == self._furthest_pos:
            if expected not in self._furthest_expected:
                self._furthest_expected.append(expected)

    # =========================================================================
    # RULE PARSING (with packrat memoization)
    # =========================================================================

    def _parse_rule(self, rule_name: str) -> ASTNode:
        """Parse a named grammar rule with memoization and left-recursion support.

        This method implements the seed-and-grow technique from Warth et al.,
        "Packrat Parsers Can Support Left Recursion" (2008). The algorithm
        handles left-recursive rules like:

            expression = expression PLUS term | term

        Without this technique, a left-recursive rule would cause infinite
        recursion: ``expression`` calls ``expression`` calls ``expression``...

        The seed-and-grow algorithm breaks the cycle in three steps:

        1. **Seed**: Before parsing the rule body, plant a failure entry in the
           memo cache. If the rule references itself at the same position, the
           memo check finds this failure entry and returns None, breaking the
           infinite recursion.

        2. **Initial parse**: Parse the rule body. The left-recursive alternative
           fails (hits the seed), but a non-recursive alternative may succeed.
           For ``expression = expression PLUS term | term``, the ``expression``
           alternative fails, but ``term`` succeeds.

        3. **Grow**: If the initial parse succeeded, iteratively re-parse the
           rule body with the previous successful result cached. Each iteration
           lets the left-recursive alternative consume more input:
           - First grow: ``expression`` (= term) ``PLUS term`` → succeeds
           - Second grow: ``expression`` (= term + term) ``PLUS term`` → succeeds
           - ...until no more input is consumed.

        Args:
            rule_name: The name of the grammar rule to parse.

        Returns:
            An ASTNode with ``rule_name`` and matched children.

        Raises:
            GrammarParseError: If the rule is undefined or doesn't match.
        """
        if rule_name not in self._rules:
            raise GrammarParseError(f"Undefined rule: {rule_name}")

        # Check memo cache.
        memo_key = (rule_name, self._pos)
        if memo_key in self._memo:
            cached_result, cached_end_pos = self._memo[memo_key]
            self._pos = cached_end_pos
            if cached_result is None:
                raise GrammarParseError(
                    f"Expected {rule_name}, got {self._current().value!r}",
                    self._current(),
                )
            return ASTNode(rule_name=rule_name, children=cached_result)

        start_pos = self._pos
        rule = self._rules[rule_name]

        # Left-recursion guard: seed the memo with a failure entry BEFORE
        # parsing the rule body. If the rule references itself (directly or
        # indirectly) at the same position, the memo check above will find
        # this failure entry and raise GrammarParseError, which the caller
        # in _match_element catches and treats as "no match" — breaking the
        # infinite recursion cycle.
        self._memo[memo_key] = (None, start_pos)

        children = self._match_element(rule.body)

        # Cache the result.
        self._memo[memo_key] = (children, self._pos)

        # If the initial parse succeeded, try to grow the match.
        # This is the iterative growth phase of the seed-and-grow algorithm.
        # Each iteration re-parses the rule body with the previous successful
        # result cached, allowing the left-recursive alternative to consume
        # more input.
        if children is not None:
            while True:
                prev_end = self._pos
                self._pos = start_pos
                self._memo[memo_key] = (children, prev_end)
                new_children = self._match_element(rule.body)
                if new_children is None or self._pos <= prev_end:
                    # Could not grow the match — restore the best result.
                    self._pos = prev_end
                    self._memo[memo_key] = (children, prev_end)
                    break
                children = new_children

        if children is None:
            self._pos = start_pos
            self._record_failure(rule_name)
            raise GrammarParseError(
                f"Expected {rule_name}, got {self._current().value!r}",
                self._current(),
            )

        # Compute position info from child tokens.
        pos = _compute_node_position(children)
        if pos:
            return ASTNode(rule_name=rule_name, children=children, **pos)
        return ASTNode(rule_name=rule_name, children=children)

    # =========================================================================
    # ELEMENT MATCHING — THE CORE OF THE GRAMMAR INTERPRETER
    # =========================================================================

    def _match_element(
        self,
        element: GrammarElement,
    ) -> list[ASTNode | Token] | None:
        """Try to match a grammar element against the token stream.

        This is a recursive interpreter for EBNF grammar elements. Position
        is restored on failure (backtracking).

        Args:
            element: A grammar element (Sequence, Alternation, etc.).

        Returns:
            A list of matched children on success, or None on failure.
        """
        save_pos = self._pos

        # -----------------------------------------------------------------
        # SEQUENCE: A B C — match all elements in order
        # -----------------------------------------------------------------
        if isinstance(element, Sequence):
            children: list[ASTNode | Token] = []
            for sub in element.elements:
                result = self._match_element(sub)
                if result is None:
                    self._pos = save_pos
                    return None
                children.extend(result)
            return children

        # -----------------------------------------------------------------
        # ALTERNATION: A | B | C — try each choice, first wins
        # -----------------------------------------------------------------
        elif isinstance(element, Alternation):
            for choice in element.choices:
                self._pos = save_pos
                result = self._match_element(choice)
                if result is not None:
                    return result
            self._pos = save_pos
            return None

        # -----------------------------------------------------------------
        # REPETITION: { A } — zero or more matches
        # -----------------------------------------------------------------
        elif isinstance(element, Repetition):
            children = []
            while True:
                save_rep = self._pos
                result = self._match_element(element.element)
                if result is None:
                    self._pos = save_rep
                    break
                children.extend(result)
            return children

        # -----------------------------------------------------------------
        # OPTIONAL: [ A ] — zero or one match
        # -----------------------------------------------------------------
        elif isinstance(element, OptionalElement):
            result = self._match_element(element.element)
            if result is None:
                return []
            return result

        # -----------------------------------------------------------------
        # GROUP: ( A ) — parenthesized sub-expression
        # -----------------------------------------------------------------
        elif isinstance(element, Group):
            return self._match_element(element.element)

        # -----------------------------------------------------------------
        # RULE REFERENCE — match a token type or parse a sub-rule
        # -----------------------------------------------------------------
        elif isinstance(element, RuleReference):
            if element.is_token:
                return self._match_token_reference(element)
            else:
                # lowercase: parse another grammar rule recursively.
                try:
                    node = self._parse_rule(element.name)
                    return [node]
                except GrammarParseError:
                    self._pos = save_pos
                    return None

        # -----------------------------------------------------------------
        # LITERAL — match a token by exact text value
        # -----------------------------------------------------------------
        elif isinstance(element, Literal):
            token = self._current()

            # Skip insignificant newlines before literal matching.
            if not self._newlines_significant:
                while _token_type_name(token) == "NEWLINE":
                    self._pos += 1
                    token = self._current()

            # F12: a LEX_ERROR carries the raw text, which can equal the
            # literal (a reserved word); it must still never match.
            if token.value == element.value and not _is_lex_error(token):
                self._pos += 1
                return [token]
            self._record_failure(f'"{element.value}"')
            return None

        # -----------------------------------------------------------------
        # POSITIVE LOOKAHEAD: &A — succeed if A matches, consume nothing
        # -----------------------------------------------------------------
        elif isinstance(element, PositiveLookahead):
            result = self._match_element(element.element)
            self._pos = save_pos
            return [] if result is not None else None

        # -----------------------------------------------------------------
        # NEGATIVE LOOKAHEAD: !A — succeed if A does NOT match, consume nothing
        # -----------------------------------------------------------------
        elif isinstance(element, NegativeLookahead):
            result = self._match_element(element.element)
            self._pos = save_pos
            return [] if result is None else None

        # -----------------------------------------------------------------
        # ONE-OR-MORE: { A }+ — match one required, then zero or more
        # -----------------------------------------------------------------
        elif isinstance(element, OneOrMoreRepetition):
            first = self._match_element(element.element)
            if first is None:
                self._pos = save_pos
                return None
            children = list(first)
            while True:
                save_rep = self._pos
                result = self._match_element(element.element)
                if result is None:
                    self._pos = save_rep
                    break
                children.extend(result)
            return children

        # -----------------------------------------------------------------
        # SEPARATED REPETITION: { A // B } — match A { B A }
        # -----------------------------------------------------------------
        elif isinstance(element, SeparatedRepetition):
            first = self._match_element(element.element)
            if first is None:
                self._pos = save_pos
                if element.at_least_one:
                    return None
                return []  # zero occurrences is valid
            children = list(first)
            while True:
                save_sep = self._pos
                sep = self._match_element(element.separator)
                if sep is None:
                    self._pos = save_sep
                    break
                nxt = self._match_element(element.element)
                if nxt is None:
                    self._pos = save_sep
                    break
                children.extend(sep)
                children.extend(nxt)
            return children

        return None  # pragma: no cover

    def _match_token_reference(
        self, element: RuleReference,
    ) -> list[Token] | None:
        """Match a token reference (UPPERCASE name) against the current token.

        Handles both ``TokenType`` enum values and string-based token types.
        Skips insignificant newlines when matching non-NEWLINE tokens.

        Args:
            element: A RuleReference with is_token=True.

        Returns:
            A list containing the matched token, or None on failure.
        """
        token = self._current()

        # Skip newlines when matching non-NEWLINE tokens, but only if
        # newlines are not significant in this grammar.
        if not self._newlines_significant and element.name != "NEWLINE":
            while _token_type_name(token) == "NEWLINE":
                self._pos += 1
                token = self._current()

        # F12: a LEX_ERROR is never consumed, not even by a reference that
        # names it (see "LEX_ERROR TOKENS ARE NEVER CONSUMED" above).
        if _is_lex_error(token):
            self._record_failure(element.name)
            return None

        # Get the type name of the current token.
        type_name = _token_type_name(token)

        # Direct string comparison — works for both enum and string types.
        # For enum types: token.type.name == element.name
        # For string types: token.type == element.name
        if type_name == element.name:
            self._pos += 1
            return [token]

        # If the grammar references a name that exists in TokenType, also
        # try matching by enum value (backward compatibility).
        try:
            expected_type = TokenType[element.name]
            if token.type == expected_type:
                self._pos += 1
                return [token]
        except KeyError:
            pass

        self._record_failure(element.name)
        return None

    # =========================================================================
    # F12: LAZY LEXING AND RE-READING
    # =========================================================================
    #
    # Everything below runs only for a parser built with ``with_lexer``. It
    # does not branch inside the methods above: ``with_lexer`` points the
    # instance's ``_current``, ``_parse_rule`` and ``_match_element`` at the
    # lazy twins below, so a parser over a token list runs exactly the code
    # it ran before F12 (the differential test holds it to that, byte for
    # byte), and a lazy parse uses the same number of Python frames per
    # grammar level, so deep input reaches the recursion limit at the same
    # depth either way.
    #
    # Each twin is its list-path original plus four things:
    #
    #   reading   every token read goes through _current_lazy, which lexes
    #             up to it and raises lz.cur, the furthest token the
    #             computation in progress looked at;
    #   memo      a rule records how far it looked (its examined mark) and
    #             files its entry under it, so a re-read of any token it
    #             looked at moves the entry out (see relex.py);
    #   undo      an element that fails undoes the re-reads made while it
    #             was tried, newest first; so do lookaheads, a separator
    #             whose element does not follow, and a left-recursion
    #             growth attempt that does not grow;
    #   work      every step is charged once anything was re-read.

    @classmethod
    def with_lexer(
        cls,
        lexer: ResumableLexer[Any],
        grammar: ParserGrammar,
    ) -> GrammarParser:
        """A parser that pulls tokens from ``lexer`` as it goes (F12).

        The grammar's relex rules (``ParserGrammar.relex``, from a
        ``relex:`` section) can then correct the lexer's first guess::

            tokens = parse_token_grammar(TOKENS)       # has `group div:`
            grammar = parse_parser_grammar(
                "relex:\\n  SLASH from REGEX in mode div\\n"
                "expr = NAME { SLASH NAME } ;")
            parser = GrammarParser.with_lexer(GrammarLexer("a / b / c", tokens),
                                              grammar)
            ast = parser.parse()   # the guess REGEX "/ b /" is read as SLASH

        ``lexer`` must be at the start of its input and used by nothing
        else. Here it must be at offset 0 and not claimed by another lazy
        parser, and it is claimed for good. Then, since the caller still
        holds it, every token is lexed only from where this parser left
        the lexer: moved by anything else, before ``parse()`` or during it,
        the parse fails with ``LexerFailedError``. So no lexer left
        part-way can make a parse succeed on the rest of its input. (The
        check is by offset; a move undone exactly is not seen, and changes
        nothing.) With no relex rules the parse
        gives exactly what ``GrammarParser(lexer.tokenize(), grammar)``
        gives, tree and errors alike, wherever the input lexes. Where the
        lexer finds text it cannot lex, the parse fails only if it needs
        that text, and never succeeds on the end the lexer reports after it.

        The parser is single-use (a second ``parse()`` raises
        ``LazyParserReusedError``) and refuses pre-parse hooks
        (``LazyPreParseHooksError``), which need the whole token list.
        Post-parse hooks run as usual. ``relex_stats()`` reports the
        attempts and work of the parse.

        Raises:
            ValueError: A relex rule that the grammar-tools parser could
                never have produced (a hand-built grammar must not get past
                what a .grammar file cannot), or more than
                ``MAX_RELEX_PAIRS`` (target, from) pairs.
            LexerInUseError: ``lexer`` is not at offset 0, or another lazy
                parser (or token source) already claimed it. A
                ``ValueError`` too.
            TokenSourceError: The lexer failed while its offset was read.
        """
        alts, relexable = _compile_relex(grammar.relex)
        parser = cls([], grammar)
        source: LexerTokenSource[Any] = LexerTokenSource(lexer, relexable)
        # The parser's token list IS the source's buffer: the source only
        # ever changes it in place.
        parser._tokens = source.tokens
        parser._lazy = LazyState(source, alts, len(grammar.rules))
        parser._current = parser._current_lazy  # type: ignore[method-assign]
        parser._parse_rule = parser._parse_rule_lazy  # type: ignore[method-assign]
        parser._match_element = parser._match_element_lazy  # type: ignore[method-assign]
        return parser

    def relex_stats(self) -> RelexStats:
        """The F12 accounting so far: re-read attempts, the work charged
        since the first one, and the budget at the input size seen. All zero
        for a parser over a token list."""
        if self._lazy is None:
            return RelexStats()
        return self._lazy.stats()

    def _parse_lazy(self) -> ASTNode:
        """``parse()`` for a parser built with ``with_lexer``."""
        lz: LazyState = self._lazy  # type: ignore[assignment]
        if self._lazy_used:
            raise LazyParserReusedError()
        self._lazy_used = True
        if self._pre_parse_hooks:
            raise LazyPreParseHooksError()
        lz.conservative = self._relex_conservative_memo
        try:
            result = self._parse_lazy_body(lz)
        except _Refused as refused:
            raise refused.error from None
        except TokenSourceError as exc:
            raise LexerFailedError(str(exc)) from exc
        for hook in self._post_parse_hooks:
            result = hook(result)
        return result

    def _parse_lazy_body(self, lz: LazyState) -> ASTNode:
        """The core of ``parse()``, as the list path runs it, then the end
        checks of a lazy parse."""
        if not self._grammar.rules:
            raise GrammarParseError("Grammar has no rules")

        result = self._parse_rule(self._grammar.rules[0].name)

        # Skip trailing newlines. (_current lexes up to the cursor first, so
        # "pos < len(tokens)" then means what it means for a token list.)
        while True:
            tok = self._current()
            if self._pos < len(self._tokens) and _token_type_name(tok) == "NEWLINE":
                self._pos += 1
                self._charge(1)
            else:
                break

        if self._pos < len(self._tokens):
            tok = self._current()
            if _token_type_name(tok) != "EOF":
                if self._furthest_expected and self._furthest_pos > self._pos:
                    expected_str = " or ".join(self._furthest_expected[:5])
                    # Lex as far as the list path would have the token.
                    lz.source.fill(self._furthest_pos)
                    furthest_tok = (
                        self._tokens[self._furthest_pos]
                        if self._furthest_pos < len(self._tokens)
                        else tok
                    )
                    raise GrammarParseError(
                        f"Expected {expected_str}, got {furthest_tok.value!r}",
                        furthest_tok,
                    )
                raise GrammarParseError(f"Unexpected token: {tok.value!r}", tok)

        # The stream must have ended at a real EOF. The source already stops
        # at a LEX_ERROR and nothing consumes one, so this cannot fire on its
        # own; it is the second, independent check that a parse never
        # succeeds on the EOF a stopped lexer reports.
        tokens = self._tokens
        if not tokens or not is_eof(tokens[-1]):
            raise InputDoesNotLexError(token=tokens[-1] if tokens else None)
        return result

    # -- reading, charging, undoing -----------------------------------------

    def _current_lazy(self) -> Token:
        """``_current`` for a lazy parse: lex up to the cursor, and note that
        the computation in progress looked at it."""
        lz: LazyState = self._lazy  # type: ignore[assignment]
        pos = self._pos
        if pos > lz.cur:
            lz.cur = pos
        tokens = self._tokens
        if pos < len(tokens):
            return tokens[pos]
        lz.source.fill(pos)
        self._check_budget()
        # Past the end: the token that ended the stream, as for a list.
        return tokens[pos] if pos < len(tokens) else tokens[-1]

    def _charge(self, units: int) -> None:
        """Count ``units`` of work once anything was re-read, and check the
        budget."""
        lz: LazyState = self._lazy  # type: ignore[assignment]
        if lz.attempts > 0:
            lz.work += units
            self._check_budget()

    def _check_budget(self) -> None:
        """Once anything was re-read, going over the work budget ends the
        parse (fail closed). Runs after every charge and every call into the
        source."""
        lz: LazyState = self._lazy  # type: ignore[assignment]
        if lz.attempts > 0:
            spent = lz.spent()
            budget = lz.budget()
            if spent > budget:
                raise _Refused(RelexBudgetError(f"{spent} > {budget}"))

    def _reset_furthest(self, index: int) -> None:
        """Forget failure information at or past ``index``: it described
        tokens that are no longer there."""
        if self._furthest_pos >= index:
            self._furthest_pos = 0
            self._furthest_expected = []

    def _rollback(self, mark: int) -> None:
        """Undo the re-reads newer than ``mark`` (an undo-log length),
        newest first.

        For a re-read of token p: accepting it moved the entries that looked
        at p or later (computed from the old tokens) into its record; now the
        entries that looked at p or later were computed from the new tokens,
        so they go, and the recorded ones come back. Backtracking therefore
        never recomputes, or re-reads, what it had already worked out for
        the original tokens.
        """
        lz: LazyState = self._lazy  # type: ignore[assignment]
        while len(lz.log) > mark:
            entry = lz.log.pop()
            lz.source.undo(entry.undo)
            index = entry.undo.index
            if lz.conservative:
                lz.wipe(self._memo)
            else:
                _, work = lz.take_from(index, self._memo)
                lz.work += work + len(entry.stash)
                for item in entry.stash:
                    lz.put_back(item, self._memo)
            self._reset_furthest(index)
            self._check_budget()

    def _try_relex(self, name: str, found: Token) -> list[ASTNode | Token] | None:
        """Try to re-read the token at the cursor as a ``name``, per the
        relex rules. On success the re-read is logged for undo, the stale
        memo entries are moved into the log, and the new token is consumed.
        """
        lz: LazyState = self._lazy  # type: ignore[assignment]
        # One hashed lookup, however many sources the rules for ``name``
        # list. It answers as a scan with ``token_has_type`` would (see
        # ``LexerTokenSource._is_relexable``): a LEX_ERROR is of no kind,
        # and any other token is of exactly the kind its type name says.
        if _is_lex_error(found):
            return None
        mode = lz.alts[name].get(_token_type_name(found))
        if mode is None:
            return None

        limit = lz.attempt_limit()
        if lz.attempts >= limit:
            raise _Refused(RelexLimitError(f"{limit} attempts"))
        if lz.attempts == 0:
            lz.work_before = lz.source.work_count()
        lz.attempts += 1

        # Look before committing: a reading that does not fit changes
        # nothing and costs one token. (Committing and undoing it would move
        # every live override after the token twice: O(n^2).)
        pos = self._pos
        source = lz.source
        peeked = source.peek_at(pos, mode)
        self._check_budget()
        if peeked is None or not token_has_type(peeked, name):
            return None
        undo = source.relex_at(pos, mode)
        self._check_budget()
        if undo is None:  # pragma: no cover - peek_at said it could
            return None
        tokens = self._tokens
        if pos >= len(tokens) or not token_has_type(tokens[pos], name):
            # A source whose peek and commit disagree; never keep its
            # reading.
            source.undo(undo)
            return None
        if lz.conservative:
            lz.wipe(self._memo)
            stash: list[Any] = []
        else:
            stash, work = lz.take_from(pos, self._memo)
            lz.work += work + len(stash)
        lz.log.append(RelexEntry(undo, stash))
        self._reset_furthest(pos)
        # Moving the stale entries was charged: over the budget, the parse
        # ends here.
        self._check_budget()
        self._pos = pos + 1
        return [tokens[pos]]

    # -- the lazy twins ---------------------------------------------------------

    def _parse_rule_lazy(self, rule_name: str) -> ASTNode:
        """``_parse_rule`` for a lazy parse (see the original for the
        seed-and-grow algorithm). In addition it tracks how far the rule
        looks, apart from its caller, and files the rule's memo entry with
        that once it is finished, so a re-read of anything it looked at
        invalidates it."""
        if rule_name not in self._rules:
            raise GrammarParseError(f"Undefined rule: {rule_name}")
        lz: LazyState = self._lazy  # type: ignore[assignment]

        memo_key = (rule_name, self._pos)
        if memo_key in self._memo:
            cached_result, cached_end_pos = self._memo[memo_key]
            self._pos = cached_end_pos
            # The hit looked as far as the entry did, and is charged; a
            # growing seed whose tokens were re-read since is not used.
            lz.note_hit(memo_key)
            self._charge(1)
            stale, work = lz.stale_seed(memo_key)
            self._charge(work)
            if cached_result is None or stale:
                raise GrammarParseError(
                    f"Expected {rule_name}, got {self._current().value!r}",
                    self._current(),
                )
            return ASTNode(rule_name=rule_name, children=cached_result)

        start_pos = self._pos
        rule = self._rules[rule_name]
        outer = lz.cur
        lz.cur = start_pos

        # The guard: in the memo, not filed, so never moved (see relex.py).
        self._memo[memo_key] = (None, start_pos)

        children = self._match_element(rule.body)
        self._memo[memo_key] = (children, self._pos)

        if children is not None:
            while True:
                prev_end = self._pos
                self._pos = start_pos
                self._memo[memo_key] = (children, prev_end)
                # A hit on the seed depends on what the seed looked at.
                lz.mark_seed(memo_key, max(lz.cur, prev_end - 1))
                mark = len(lz.log)
                new_children = self._match_element(rule.body)
                if new_children is None or self._pos <= prev_end:
                    # Could not grow: undo the attempt's re-reads, so the
                    # result kept is the one built from the tokens as they
                    # were, and restore the best result.
                    if len(lz.log) > mark:
                        self._rollback(mark)
                    self._pos = prev_end
                    self._memo[memo_key] = (children, prev_end)
                    break
                children = new_children
            lz.clear_seed(memo_key)

        mine = lz.cur
        lz.cur = max(mine, outer)
        lz.file(memo_key, mine)

        if children is None:
            self._pos = start_pos
            self._record_failure(rule_name)
            raise GrammarParseError(
                f"Expected {rule_name}, got {self._current().value!r}",
                self._current(),
            )

        pos, steps = _compute_node_position_counted(children)
        self._charge(steps)
        if pos:
            return ASTNode(rule_name=rule_name, children=children, **pos)
        return ASTNode(rule_name=rule_name, children=children)

    def _match_element_lazy(
        self,
        element: GrammarElement,
    ) -> list[ASTNode | Token] | None:
        """``_match_element`` for a lazy parse: it charges the element and,
        if the element fails, undoes the re-reads made while it was tried,
        so whatever is tried next sees the original tokens.

        One frame per element, like the original: the branches set
        ``result`` and fall through to the shared epilogue.
        """
        lz: LazyState = self._lazy  # type: ignore[assignment]
        self._charge(1)
        mark = len(lz.log)
        save_pos = self._pos
        result: list[ASTNode | Token] | None

        if isinstance(element, Sequence):
            children: list[ASTNode | Token] | None = []
            for sub in element.elements:
                part = self._match_element(sub)
                if part is None:
                    self._pos = save_pos
                    children = None
                    break
                children.extend(part)  # type: ignore[union-attr]
            result = children

        elif isinstance(element, Alternation):
            result = None
            for choice in element.choices:
                self._pos = save_pos
                result = self._match_element(choice)
                if result is not None:
                    break
            else:
                self._pos = save_pos

        elif isinstance(element, Repetition):
            result = []
            while True:
                save_rep = self._pos
                part = self._match_element(element.element)
                if part is None:
                    self._pos = save_rep
                    break
                result.extend(part)

        elif isinstance(element, OptionalElement):
            part = self._match_element(element.element)
            result = [] if part is None else part

        elif isinstance(element, Group):
            result = self._match_element(element.element)

        elif isinstance(element, RuleReference):
            if element.is_token:
                result = self._match_token_reference_lazy(element)
            else:
                try:
                    result = [self._parse_rule(element.name)]
                except GrammarParseError:
                    self._pos = save_pos
                    result = None

        elif isinstance(element, Literal):
            token = self._current()
            if not self._newlines_significant:
                while _token_type_name(token) == "NEWLINE":
                    self._pos += 1
                    self._charge(1)
                    token = self._current()
            if token.value == element.value and not _is_lex_error(token):
                self._pos += 1
                result = [token]
            else:
                self._record_failure(f'"{element.value}"')
                result = None

        elif isinstance(element, (PositiveLookahead, NegativeLookahead)):
            # A lookahead's re-reads go with it: undone whether it matched
            # or not (a failed match has undone its own already).
            part = self._match_element(element.element)
            if len(lz.log) > mark:
                self._rollback(mark)
            self._pos = save_pos
            matched = part is not None
            if isinstance(element, NegativeLookahead):
                matched = not matched
            result = [] if matched else None

        elif isinstance(element, OneOrMoreRepetition):
            first = self._match_element(element.element)
            if first is None:
                self._pos = save_pos
                result = None
            else:
                result = list(first)
                while True:
                    save_rep = self._pos
                    part = self._match_element(element.element)
                    if part is None:
                        self._pos = save_rep
                        break
                    result.extend(part)

        elif isinstance(element, SeparatedRepetition):
            first = self._match_element(element.element)
            if first is None:
                self._pos = save_pos
                result = None if element.at_least_one else []
            else:
                result = list(first)
                while True:
                    save_sep = self._pos
                    sep_mark = len(lz.log)
                    sep = self._match_element(element.separator)
                    if sep is None:
                        self._pos = save_sep
                        break
                    nxt = self._match_element(element.element)
                    if nxt is None:
                        # The separator matched but no element follows:
                        # its re-reads go too.
                        if len(lz.log) > sep_mark:
                            self._rollback(sep_mark)
                        self._pos = save_sep
                        break
                    result.extend(sep)
                    result.extend(nxt)

        else:  # pragma: no cover - every element type is handled above
            result = None

        if result is None and len(lz.log) > mark:
            self._rollback(mark)
        return result

    def _match_token_reference_lazy(
        self, element: RuleReference,
    ) -> list[ASTNode | Token] | None:
        """``_match_token_reference`` for a lazy parse: skipped newlines are
        charged, and a mismatch may be a wrong guess the relex rules can
        correct."""
        token = self._current()
        if not self._newlines_significant and element.name != "NEWLINE":
            while _token_type_name(token) == "NEWLINE":
                self._pos += 1
                self._charge(1)
                token = self._current()

        # F12: a LEX_ERROR is never consumed, and never re-read either (no
        # rule may name LEX_ERROR as a source).
        if _is_lex_error(token):
            self._record_failure(element.name)
            return None

        if _token_type_name(token) == element.name:
            self._pos += 1
            return [token]
        try:
            expected_type = TokenType[element.name]
            if token.type == expected_type:
                self._pos += 1
                return [token]
        except KeyError:
            pass

        self._record_failure(element.name)
        lz: LazyState = self._lazy  # type: ignore[assignment]
        if element.name in lz.alts:
            return self._try_relex(element.name, token)  # maybe a wrong guess
        return None


# ===========================================================================
# AST POSITION COMPUTATION
# ===========================================================================


def _find_first_token(children: list[ASTNode | Token]) -> Token | None:
    """Find the first leaf Token in a children list (depth-first)."""
    for child in children:
        if isinstance(child, ASTNode):
            tok = _find_first_token(child.children)
            if tok is not None:
                return tok
        else:
            return child
    return None


def _find_last_token(children: list[ASTNode | Token]) -> Token | None:
    """Find the last leaf Token in a children list (reverse depth-first)."""
    for i in range(len(children) - 1, -1, -1):
        child = children[i]
        if isinstance(child, ASTNode):
            tok = _find_last_token(child.children)
            if tok is not None:
                return tok
        else:
            return child
    return None


def _compute_node_position(
    children: list[ASTNode | Token],
) -> dict[str, int] | None:
    """Compute the start and end positions of an AST node from its children.

    Walks the children tree to find the first and last leaf tokens,
    then uses their line/column as the node's span. Returns None
    if the children array contains no tokens (e.g., empty repetition).
    """
    first = _find_first_token(children)
    last = _find_last_token(children)
    if first is None or last is None:
        return None
    return {
        "start_line": first.line,
        "start_column": first.column,
        "end_line": last.line,
        "end_column": last.column,
    }


# F12: a lazy parse charges the steps of the position walk, like every other
# step (the walk descends the first and last spines of the children, which a
# parse that re-reads can make it repeat). Same walk, same result, counted.


def _first_token_counted(
    children: list[ASTNode | Token], steps: list[int],
) -> Token | None:
    for child in children:
        steps[0] += 1
        if isinstance(child, ASTNode):
            tok = _first_token_counted(child.children, steps)
            if tok is not None:
                return tok
        else:
            return child
    return None


def _last_token_counted(
    children: list[ASTNode | Token], steps: list[int],
) -> Token | None:
    for i in range(len(children) - 1, -1, -1):
        child = children[i]
        steps[0] += 1
        if isinstance(child, ASTNode):
            tok = _last_token_counted(child.children, steps)
            if tok is not None:
                return tok
        else:
            return child
    return None


def _compute_node_position_counted(
    children: list[ASTNode | Token],
) -> tuple[dict[str, int] | None, int]:
    """``_compute_node_position`` plus the number of children it visited."""
    steps = [0]
    first = _first_token_counted(children, steps)
    last = _last_token_counted(children, steps)
    if first is None or last is None:
        return None, steps[0]
    return {
        "start_line": first.line,
        "start_column": first.column,
        "end_line": last.line,
        "end_column": last.column,
    }, steps[0]


# ===========================================================================
# F12: RELEX RULES FOR THE ENGINE
# ===========================================================================


def _compile_relex(
    rules: Iterable[RelexRule] | None,
) -> tuple[dict[str, dict[str, str]], frozenset[str]]:
    """Resolve the grammar's relex rules for the engine.

    Returns two hashed tables, so that nothing the parser does per token
    grows with the number of rules:

    ======================  =============================================
    ``alts[target][from]``  the mode to re-read a ``from`` token in when
                            the grammar expects ``target``
    ``relexable``           every rule's ``from`` kinds (the tokens the
                            source keeps lexer states for)
    ======================  =============================================

    Building them is linear in the number of (target, from) pairs, which is
    capped at ``MAX_RELEX_PAIRS``, as grammar-tools caps a ``relex:``
    section. A pair named twice keeps its first mode: grammar-tools refuses
    that in a .grammar file, and "first wins" is what a scan of the rules in
    grammar order gave.

    Raises:
        ValueError: A rule the grammar-tools parser could never have
            produced: an empty name or mode, EOF or LEX_ERROR, no sources,
            a target among its sources, a field that is not a string, or
            more than ``MAX_RELEX_PAIRS`` pairs in all. A hand-built grammar
            must not get past what a .grammar file cannot.
    """
    alts: dict[str, dict[str, str]] = {}
    relexable: set[str] = set()
    pairs = 0
    for rule in rules or ():
        _check_relex_rule(rule)
        pairs += len(rule.sources)
        if pairs > MAX_RELEX_PAIRS:
            raise ValueError(
                f"too many relex (target, from) pairs (max {MAX_RELEX_PAIRS})"
            )
        relexable.update(rule.sources)
        by_source = alts.setdefault(rule.target, {})
        for kind in rule.sources:
            by_source.setdefault(kind, rule.mode)
    return alts, frozenset(relexable)


def _check_relex_rule(rule: object) -> None:
    target = getattr(rule, "target", None)
    sources = getattr(rule, "sources", None)
    mode = getattr(rule, "mode", None)
    names = [target, *sources] if isinstance(sources, tuple | list) else [target]
    bad = (
        not isinstance(sources, tuple | list)
        or not sources
        or type(mode) is not str
        or not mode
        or any(
            type(name) is not str
            or not name
            or name in ("EOF", LEX_ERROR_TYPE_NAME)
            for name in names
        )
        or target in sources
    )
    if bad:
        raise ValueError(
            f"malformed relex rule (line {getattr(rule, 'line_number', '?')}): "
            f"{target!r} from {sources!r} in mode {mode!r}"
        )


# ===========================================================================
# AST WALKING UTILITIES
# ===========================================================================


def is_ast_node(child: ASTNode | Token) -> bool:
    """Check if a child element is an ASTNode (not a Token)."""
    return isinstance(child, ASTNode)


def walk_ast(
    node: ASTNode,
    enter: Callable[[ASTNode, ASTNode | None], ASTNode | None] | None = None,
    leave: Callable[[ASTNode, ASTNode | None], ASTNode | None] | None = None,
) -> ASTNode:
    """Depth-first walk of an AST tree with enter/leave callbacks.

    Callbacks can return a replacement node or None (keep original).
    Token children are not visited — only ASTNode children are walked.

    This is the generic traversal primitive. Language packages use it for
    cover grammar rewriting, desugaring, and semantic analysis.

    Args:
        node: The root ASTNode to walk.
        enter: Called when first entering a node. Receives ``(node, parent)``.
            Return an ASTNode to replace the visited node, or None to keep it.
        leave: Called when leaving a node (after children are walked).
            Receives ``(node, parent)``. Return an ASTNode to replace it,
            or None to keep it.

    Returns:
        The (possibly transformed) root ASTNode.
    """
    return _walk_node(node, None, enter, leave)


def _walk_node(
    node: ASTNode,
    parent: ASTNode | None,
    enter: Callable[[ASTNode, ASTNode | None], ASTNode | None] | None,
    leave: Callable[[ASTNode, ASTNode | None], ASTNode | None] | None,
) -> ASTNode:
    """Internal recursive walker for walk_ast."""
    current = node
    if enter is not None:
        replacement = enter(current, parent)
        if replacement is not None:
            current = replacement

    # Walk children recursively.
    children_changed = False
    new_children: list[ASTNode | Token] = []
    for child in current.children:
        if isinstance(child, ASTNode):
            walked = _walk_node(child, current, enter, leave)
            if walked is not child:
                children_changed = True
            new_children.append(walked)
        else:
            new_children.append(child)

    if children_changed:
        current = ASTNode(
            rule_name=current.rule_name,
            children=new_children,
            start_line=current.start_line,
            start_column=current.start_column,
            end_line=current.end_line,
            end_column=current.end_column,
        )

    if leave is not None:
        replacement = leave(current, parent)
        if replacement is not None:
            current = replacement

    return current


def find_nodes(node: ASTNode, rule_name: str) -> list[ASTNode]:
    """Find all nodes matching a rule name (depth-first order).

    Args:
        node: The root ASTNode to search.
        rule_name: The rule name to match.

    Returns:
        A list of all matching ASTNode instances.
    """
    results: list[ASTNode] = []

    def _enter(n: ASTNode, _parent: ASTNode | None) -> ASTNode | None:
        if n.rule_name == rule_name:
            results.append(n)
        return None

    walk_ast(node, enter=_enter)
    return results


def collect_tokens(node: ASTNode, token_type: str | None = None) -> list[Token]:
    """Collect all tokens in depth-first order, optionally filtered by type.

    Args:
        node: The root ASTNode to walk.
        token_type: If provided, only tokens with this type name are collected.
            Supports both ``TokenType`` enum members and string types.

    Returns:
        A list of Token objects in depth-first order.
    """
    results: list[Token] = []

    def _walk(n: ASTNode) -> None:
        for child in n.children:
            if isinstance(child, ASTNode):
                _walk(child)
            else:
                if token_type is None or _token_type_name(child) == token_type:
                    results.append(child)

    _walk(node)
    return results
