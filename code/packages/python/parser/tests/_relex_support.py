"""Shared helpers for the F12 phase-2 tests (re-lexing on mismatch).

The toy language has the classic ambiguity: ``/`` may start a regular
expression or be division. The toy lexer has no F10 transitions, so its
first guess is always "regular expression" where one fits; the grammar's
``relex:`` rules correct it. The constants match the Go port's
``relex_test.go`` so the ports agree case by case.
"""

from __future__ import annotations

from collections.abc import Callable
from typing import Any

from grammar_tools import (
    Alternation,
    GrammarElement,
    GrammarRule,
    Group,
    Literal,
    NegativeLookahead,
    OneOrMoreRepetition,
    ParserGrammar,
    PositiveLookahead,
    Repetition,
    RuleReference,
    SeparatedRepetition,
    Sequence,
    parse_parser_grammar,
    parse_token_grammar,
)
from grammar_tools import Optional as OptionalElement
from lexer import GrammarLexer, Token, TokenType

from lang_parser import GrammarParser
from lang_parser.grammar_parser import ASTNode

RELEX_TOKENS = r"""NAME = /[a-z]+/
NUMBER = /[0-9]+/
REGEX = /\/[^\/\n]+\//
SLASH = /\//
LPAREN = /\(/
RPAREN = /\)/
SEMI = /;/
skip:
  WS = /[ \t]+/
group div:
  SLASH = /\//
"""

RELEX_RULES = """program = { stmt } ;
stmt = expr SEMI ;
expr = term { SLASH term } ;
term = NAME | NUMBER | REGEX | LPAREN expr RPAREN ;
"""

RELEX_DIV = "relex:\n  SLASH from REGEX in mode div\n"


def type_name(token: Token) -> str:
    return token.type if isinstance(token.type, str) else token.type.name


def leaves(node: ASTNode) -> list[str]:
    """The tokens of a tree as TYPE:value, left to right."""
    out: list[str] = []
    stack: list[Any] = [node]
    while stack:
        item = stack.pop()
        if isinstance(item, ASTNode):
            stack.extend(reversed(item.children))
        else:
            out.append(f"{type_name(item)}:{item.value}")
    return out


def lexer_for(source: str, tokens: str = RELEX_TOKENS) -> GrammarLexer:
    return GrammarLexer(source, parse_token_grammar(tokens))


def lazy_parser(
    source: str, grammar: str | ParserGrammar, tokens: str = RELEX_TOKENS
) -> GrammarParser:
    pg = parse_parser_grammar(grammar) if isinstance(grammar, str) else grammar
    return GrammarParser.with_lexer(lexer_for(source, tokens), pg)


def parse_lazily(
    source: str, grammar: str | ParserGrammar, tokens: str = RELEX_TOKENS
) -> ASTNode:
    return lazy_parser(source, grammar, tokens).parse()


def outcome(fn: Callable[[], ASTNode]) -> str:
    """A parse's leaves, or its error text."""
    try:
        return " ".join(leaves(fn()))
    except Exception as exc:  # noqa: BLE001 - the outcome IS the error
        return f"error: {type(exc).__name__}: {exc}"


# ---------------------------------------------------------------------------
# The scripted character lexer of the oracle tests
# ---------------------------------------------------------------------------
#
# State is the character offset. By default ``ab`` is one token AB and ``cc``
# one token CC; in mode ``m`` every letter is its own token, and ``c`` reads
# as X. ``z`` is Z, or Q in mode m; ``v w x y`` are V W X Y in both modes.
# Anything else is a LEX_ERROR.

ORACLE_RELEX = "relex:\n  A from AB in mode m\n  X from C | CC in mode m\n"
LEFT_REC_RELEX = ORACLE_RELEX + "  Q from Z in mode m\n"


class CharLexer:
    def __init__(self, src: str) -> None:
        self.src = src
        self.pos = 0
        self.calls = 0

    def snapshot(self) -> int:
        return self.pos

    def restore(self, state: int) -> None:
        self.pos = state

    @property
    def offset(self) -> int:
        return self.pos

    def next_token(self, mode: str | None = None) -> Token:
        self.calls += 1
        if mode not in (None, "m"):
            raise ValueError(f"unknown mode {mode!r}")
        src = self.src
        while self.pos < len(src) and src[self.pos] == " ":
            self.pos += 1
        col = self.pos + 1
        if self.pos >= len(src):
            return Token(TokenType.EOF, "", 1, col)

        def emit(name: str, n: int) -> Token:
            value = src[self.pos : self.pos + n]
            self.pos += n
            return Token(name, value, 1, col)  # type: ignore[arg-type]

        rest = src[self.pos :]
        if mode is None:
            if rest.startswith("ab"):
                return emit("AB", 2)
            if rest.startswith("cc"):
                return emit("CC", 2)
        ch = rest[0]
        if ch == "a":
            return emit("A", 1)
        if ch == "b":
            return emit("B", 1)
        if ch == "c":
            return emit("X" if mode == "m" else "C", 1)
        if ch == "z":
            return emit("Q" if mode == "m" else "Z", 1)
        if ch in "vwxy":
            return emit(ch.upper(), 1)
        return emit("LEX_ERROR", 1)


def char_parse(
    grammar: str, src: str, conservative: bool = False
) -> tuple[ASTNode | None, Any, Exception | None]:
    """Parse ``src`` with the char lexer: (tree, stats, error)."""
    parser = GrammarParser.with_lexer(CharLexer(src), parse_parser_grammar(grammar))
    parser._relex_conservative_memo = conservative
    try:
        return parser.parse(), parser.relex_stats(), None
    except Exception as exc:  # noqa: BLE001 - the caller compares errors
        return None, parser.relex_stats(), exc


def spells_source(ast: ASTNode, src: str) -> str | None:
    """Oracle 2: a successful parse consumed every token up to EOF, so its
    leaves, in order, spell the source without spaces at strictly increasing
    columns. Returns a complaint, or None."""
    got: list[str] = []
    last = 0
    stack: list[Any] = [ast]
    while stack:
        item = stack.pop()
        if isinstance(item, ASTNode):
            stack.extend(reversed(item.children))
            continue
        if type_name(item) == "EOF":
            continue
        if item.column <= last:
            return (
                f"token {type_name(item)}:{item.value!r} at {item.column} after {last}"
            )
        last = item.column
        got.append(item.value)
    want = src.replace(" ", "")
    if "".join(got) != want:
        return f"leaves spell {''.join(got)!r}, source is {want!r}"
    return None


def derivable(pg: ParserGrammar, root: ASTNode) -> str | None:
    """Oracle 3: every node's children are derivable from its rule's body
    (lookaheads as zero-width, PEG ordering ignored). A stale memo entry
    replayed over re-read tokens shows up as a node its rule cannot
    produce. Returns a complaint, or None."""
    bodies = {rule.name: rule.body for rule in pg.rules}
    stack = [root]
    while stack:
        node = stack.pop()
        body = bodies.get(node.rule_name)
        if body is None:
            return f"node for unknown rule {node.rule_name!r}"
        if len(node.children) not in _derive(body, node.children, 0):
            kids = [
                c.rule_name if isinstance(c, ASTNode) else f"{type_name(c)}:{c.value}"
                for c in node.children
            ]
            return f"rule {node.rule_name} cannot produce children {kids}"
        stack.extend(c for c in node.children if isinstance(c, ASTNode))
    return None


def _closure(element: object, kids: list[Any], start: set[int]) -> set[int]:
    out = set(start)
    todo = list(start)
    while todo:
        p = todo.pop()
        for q in _derive(element, kids, p):
            if q not in out:
                out.add(q)
                todo.append(q)
    return out


def _derive(element: object, kids: list[Any], i: int) -> set[int]:
    """The child indexes ``element`` can end at, starting at child ``i``."""

    def token_at() -> Token | None:
        if i < len(kids) and not isinstance(kids[i], ASTNode):
            tok = kids[i]
            return None if type_name(tok) == "LEX_ERROR" else tok
        return None

    if isinstance(element, Sequence):
        cur = {i}
        for sub in element.elements:
            cur = {q for p in cur for q in _derive(sub, kids, p)}
        return cur
    if isinstance(element, Alternation):
        return {q for c in element.choices for q in _derive(c, kids, i)}
    if isinstance(element, Repetition):
        return _closure(element.element, kids, {i})
    if isinstance(element, OneOrMoreRepetition):
        return _closure(element.element, kids, _derive(element.element, kids, i))
    if isinstance(element, OptionalElement):
        return _derive(element.element, kids, i) | {i}
    if isinstance(element, Group):
        return _derive(element.element, kids, i)
    if isinstance(element, (PositiveLookahead, NegativeLookahead)):
        return {i}
    if isinstance(element, SeparatedRepetition):
        first = _derive(element.element, kids, i)
        pair = Sequence(elements=[element.separator, element.element])
        out = _closure(pair, kids, first)
        if not element.at_least_one:
            out.add(i)
        return out
    if isinstance(element, RuleReference):
        if element.is_token:
            tok = token_at()
            return (
                {i + 1} if tok is not None and type_name(tok) == element.name else set()
            )
        if i < len(kids) and isinstance(kids[i], ASTNode):
            return {i + 1} if kids[i].rule_name == element.name else set()
        return set()
    if isinstance(element, Literal):
        tok = token_at()
        return {i + 1} if tok is not None and tok.value == element.value else set()
    return set()  # pragma: no cover


def rule(name: str, body: GrammarElement) -> GrammarRule:
    """A hand-built grammar rule."""
    return GrammarRule(name=name, body=body, line_number=1)
