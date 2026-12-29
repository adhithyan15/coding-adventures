"""A hand-written parser for the small slice of ``if:`` that deploys use.

GitHub's expression language is large.  We understand exactly this much::

    or    := and ('||' and)*
    and   := cmp ('&&' cmp)*
    cmp   := unary (('==' | '!=') unary)?
    unary := '!' unary | atom
    atom  := status '(' ')' | 'github.ref' | 'github.run_attempt'
           | 'github.event_name' | 'string' | number | true | false
           | '(' or ')'

Anything else raises :class:`Unresolved`.  ``eval`` is never involved
(CWE-95), and both the length and the nesting depth are bounded (CWE-400,
CWE-674): a recursive-descent parser fed ``((((((...`` would otherwise
overflow the stack.

The tree is made of plain tuples, so the simulator and the SAT encoder can
walk the same structure::

    ("call", "always")          ("ref",)        ("str", "refs/heads/main")
    ("bool", True)              ("not", x)      ("and", a, b)
    ("or", a, b)                ("eq", a, b)    ("ne", a, b)
    ("attempt",)                ("num", 1)          ("event",)
"""

from __future__ import annotations

import re
from collections.abc import Callable

from .errors import Unresolved

MAX_LENGTH = 1000
MAX_DEPTH = 32
STATUS_FUNCTIONS = ("success", "failure", "always", "cancelled")

_TOKEN = re.compile(
    r"\s*(?:(?P<str>'(?:[^']|'')*')|(?P<op>&&|\|\||==|!=|!|\(|\))"
    r"|(?P<word>[A-Za-z_][A-Za-z0-9_.\-]*)|(?P<num>[0-9]{1,6}(?![A-Za-z0-9_.])))"
)

Node = tuple


def tokenize(text: str) -> list[tuple[str, str]]:
    """Split ``text`` into (kind, value) pairs, or raise ``Unresolved``."""
    if len(text) > MAX_LENGTH:
        raise Unresolved("expression is longer than the limit")
    tokens: list[tuple[str, str]] = []
    position = 0
    text = text.rstrip()
    while position < len(text):
        match = _TOKEN.match(text, position)
        if not match:
            raise Unresolved(f"unknown syntax at character {position}")
        kind = str(match.lastgroup)
        tokens.append((kind, match[kind]))
        position = match.end()
    return tokens


class _Parser:
    def __init__(self, tokens: list[tuple[str, str]]) -> None:
        self.tokens = tokens
        self.position = 0

    def peek(self) -> str:
        if self.position < len(self.tokens):
            return self.tokens[self.position][1]
        return ""

    def take(self) -> tuple[str, str]:
        if self.position >= len(self.tokens):
            raise Unresolved("expression ends early")
        token = self.tokens[self.position]
        self.position += 1
        return token

    def expect(self, value: str) -> None:
        if self.take()[1] != value:
            raise Unresolved(f"expected {value!r}")

    def binary(self, depth: int, operator: str, name: str, inner) -> Node:
        node = inner(depth)
        links = 0
        while self.peek() == operator:
            self.take()
            links += 1
            # A long chain makes a deep tree even without parentheses.
            if links > MAX_DEPTH:
                raise Unresolved("expression chains too many operators")
            node = (name, node, inner(depth))
        return node

    def parse_or(self, depth: int) -> Node:
        return self.binary(depth, "||", "or", self.parse_and)

    def parse_and(self, depth: int) -> Node:
        return self.binary(depth, "&&", "and", self.parse_comparison)

    def parse_comparison(self, depth: int) -> Node:
        left = self.parse_unary(depth)
        if self.peek() in ("==", "!="):
            name = "eq" if self.take()[1] == "==" else "ne"
            return (name, left, self.parse_unary(depth))
        return left

    def parse_unary(self, depth: int) -> Node:
        """``!`` binds tighter than ``==``: ``!a == b`` is ``(!a) == b``."""
        if depth > MAX_DEPTH:
            raise Unresolved("expression nests too deeply")
        if self.peek() == "!":
            self.take()
            return ("not", self.parse_unary(depth + 1))
        return self.parse_atom(depth)

    def parse_atom(self, depth: int) -> Node:
        kind, value = self.take()
        if value == "(":
            node = self.parse_or(depth + 1)
            self.expect(")")
            return node
        if kind == "str":
            return ("str", value[1:-1].replace("''", "'"))
        if kind == "num":
            return ("num", int(value))
        if kind == "word":
            lowered = value.lower()
            if lowered in ("true", "false"):
                return ("bool", lowered == "true")
            if lowered == "github.ref":
                return ("ref",)
            if lowered == "github.run_attempt":
                return ("attempt",)
            if lowered == "github.event_name":
                return ("event",)
            if lowered in STATUS_FUNCTIONS:
                self.expect("(")
                self.expect(")")
                return ("call", lowered)
        raise Unresolved(f"unknown term {value!r}")


def parse(text: str) -> Node:
    """Parse an ``if:`` value, with or without the ``${{ }}`` wrapper.

    With anything outside the wrapper, even a newline, GitHub treats the value
    as a string to format, which is always truthy.  That is not modelled.
    """
    if "${{" in text:
        if not (text.startswith("${{") and text.endswith("}}")):
            raise Unresolved("text around `${{ }}` makes a condition always true")
        text = text[3:-2]
    parser = _Parser(tokenize(text))
    node = parser.parse_or(0)
    if parser.position != len(parser.tokens):
        raise Unresolved("unexpected text after the expression")
    return node


def _number(value: object) -> object:
    """A string of digits as an integer; anything else unchanged."""
    if isinstance(value, str) and re.fullmatch(r"[0-9]{1,6}", value):
        return int(value)
    return value


def has_status_function(node: Node) -> bool:
    """Whether GitHub would leave this condition alone.

    A condition with no status function behaves as ``success() && (cond)``.
    This is why ``if: github.ref == 'refs/heads/main'`` does not run after a
    failed build.
    """
    if node[0] == "call":
        return True
    return any(
        isinstance(child, tuple) and has_status_function(child) for child in node[1:]
    )


def evaluate(
    node: Node,
    ref: str,
    status: Callable[[str], bool],
    attempt: int = 1,
    event: str = "push",
) -> bool:
    """Evaluate a parsed condition.

    ``status`` answers the four status functions; what they mean differs
    between a job (all ancestors) and a step (this job so far), so the caller
    decides.
    """

    def value(item: Node) -> bool | str:
        kind = item[0]
        if kind == "call":
            return status(item[1])
        if kind == "ref":
            return ref
        if kind == "attempt":
            return attempt
        if kind == "event":
            return event
        if kind == "num":
            return item[1]
        if kind in ("str", "bool"):
            return item[1]
        if kind == "not":
            return not value(item[1])
        if kind == "and":
            return bool(value(item[1])) and bool(value(item[2]))
        if kind == "or":
            return bool(value(item[1])) or bool(value(item[2]))
        left, right = value(item[1]), value(item[2])
        # `github.run_attempt != '1'`: GitHub compares a number and a numeric
        # string as numbers.  Only that one coercion is modelled.
        if item[1] == ("attempt",) or item[2] == ("attempt",):
            left, right = _number(left), _number(right)
        if type(left) is not type(right) or isinstance(left, bool):
            # GitHub coerces mixed types to numbers; that is not modelled.
            raise Unresolved("comparison of mixed or boolean types")
        if isinstance(left, str):
            # GitHub compares strings without regard to case.
            left, right = left.lower(), right.lower()
        same = left == right
        return same if kind == "eq" else not same

    result = value(node)
    if not has_status_function(node):
        return status("success") and bool(result)
    return bool(result)
