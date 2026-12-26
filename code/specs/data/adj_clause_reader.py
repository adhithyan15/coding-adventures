"""Find every ``prior`` and ``contributes`` clause of a ``.adj`` text.

``mycin-2026/cas_build.py`` and ``mycin-prototype/cas_write_gate.py`` each record
a trust tier per clause. To do that they must know three things exactly: where a
clause starts, what it is about, and where its own annotations stop. Regular
expressions over raw text get all three wrong sooner or later::

    source "on the
    prior probability"              a "clause" inside a string
    ... @trust(inferred)
    interacts ... @multi_society    the next statement's label, borrowed
    rulebook m { prior 0.1 ... }    a clause that does not start its line

So the text is cut into tokens (``code/grammars/adj_lang/adj_lang.tokens``),
where a string or a comment is one token and can never look like a clause, and
each clause is read as ``code/grammars/adj_lang/adj_lang.grammar`` writes it::

    prior NUMBER for term {annotation}
    contributes NUMBER from evidence to term {annotation}

Anything that cannot be read is a ``ValueError``. A reader that skipped it would
record a label on the wrong clause, or none, without a word.
"""

from __future__ import annotations

import re
from dataclasses import dataclass

_TOKEN_RE = re.compile(
    r"""(?P<space>[ \t\r\n]+)
      | (?P<comment>%[^\n]*)
      | (?P<string>"(?:[^"\\]|\\[^\n])*")
      | (?P<var>\$[A-Za-z_][A-Za-z0-9_]*)
      | (?P<number>-?(?:\.[0-9]+|[0-9]+(?:\.[0-9]*)?)(?:[eE][+-]?[0-9]+)?)
      | (?P<word>[a-z_][a-z0-9_]*)
      | (?P<punct>::|>=|<=|==|!=|[()\[\]{},?@:><+\-*/=])
    """,
    re.VERBOSE,
)

# The words that can begin a statement: what may follow a clause.
_STATEMENTS = frozenset(
    "prior contributes interacts uncertain observe relate rule functional "
    "context_order let symbol constrain solve check minimize maximize dictionary "
    "define rulebook formulabook table statemachine argument use import".split()
)


@dataclass(frozen=True)
class Clause:
    kind: str  # "prior" or "contributes"
    number: float
    evidence: str | None  # e.g. "csf_glucose(low)"; None for a prior
    term: str  # the hypothesis
    start: int  # offset of the keyword
    end: int  # offset just past the clause's own last annotation

    @property
    def key(self) -> str:
        return f"{self.term}::{self.evidence or 'prior'}"


@dataclass(frozen=True)
class _Token:
    kind: str
    text: str
    start: int


def _tokens(text: str) -> list[_Token]:
    """The significant tokens of ``text``: no layout, no comments."""
    found: list[_Token] = []
    position = 0
    while position < len(text):
        match = _TOKEN_RE.match(text, position)
        if match is None:
            line = text.count("\n", 0, position) + 1
            raise ValueError(
                f"line {line}: cannot read {text[position : position + 20]!r}"
            )
        kind = match.lastgroup or ""
        if kind not in ("space", "comment"):
            found.append(_Token(kind, match.group(), position))
        position = match.end()
    return found


def statement_arguments(text: str, keyword: str) -> list[str]:
    """The token after each use of ``keyword`` as a statement word in ``text``.

    Read from tokens, so it is not fooled by a comment or a string, nor by a
    keyword glued to a number (``1relate``). ``@keyword`` is an annotation.
    """
    found = _tokens(text)
    return [
        found[i + 1].text if i + 1 < len(found) else ""
        for i, token in enumerate(found)
        if token.text == keyword and (not i or found[i - 1].text not in ("@", "::"))
    ]


class _Reader:
    def __init__(self, text: str) -> None:
        self.tokens = _tokens(text)
        self.at = 0

    def peek(self, ahead: int = 0) -> str:
        index = self.at + ahead
        return self.tokens[index].text if index < len(self.tokens) else ""

    def take(self, what: str) -> str:
        """Consume one token: a given word or mark, or any of a ``<kind>``."""
        if self.at < len(self.tokens):
            token = self.tokens[self.at]
            if what in (token.text, f"<{token.kind}>"):
                self.at += 1
                return token.text
        raise ValueError(f"expected {what}, found {self.peek()!r}")

    def term(self) -> str:
        """``name`` or ``name(arg, ...)``; an argument is a term, number or ``$var``."""
        parts = [self.take("<word>")]
        if self.peek() == "(":
            parts.append(self.take("("))
            while True:
                kind = self.tokens[self.at].kind if self.peek() else ""
                if kind in ("number", "var"):
                    parts.append(self.take(f"<{kind}>"))
                else:
                    parts.append(self.term())
                if self.peek() != ",":
                    break
                parts.append(self.take(","))
            parts.append(self.take(")"))
        return "".join(parts)

    def evidence(self) -> str:
        """Everything up to the clause's ``to``: a term or a predicate."""
        parts: list[str] = []
        depth = 0
        previous = ""
        while depth or self.peek() != "to":
            word = self.peek()
            # Inside brackets a word such as `check` is just a name.
            if not word or word == "@" or (not depth and word in _STATEMENTS):
                raise ValueError("a `contributes` has no readable `to`")
            kind = self.tokens[self.at].kind
            # The key is the tokens written together, so `a b` must not pass as
            # `ab`, nor `b -1` (two operands to the engine) as `b - 1`.
            names = ("word", "number", "var")
            if previous in names and kind in names:
                raise ValueError(f"unreadable evidence before {word!r}")
            previous = kind
            depth += {"(": 1, ")": -1}.get(word, 0)
            parts.append(word)
            self.at += 1
        if not parts:
            raise ValueError("a `contributes` has no evidence")
        return "".join(parts)

    def annotation(self) -> bool:
        """Consume one annotation if one starts here. A broken one raises."""
        word = self.peek()
        if word in ("source", "locator"):
            self.at += 1
            self.take("<string>")
        elif word == "cites":
            self.at += 1
            self.take("<string>")
            self.take("locator")
            self.take("<string>")
        elif word == "quote":
            self.at += 1
            self.take("<string>")
            self.take("at")
            self.take("<number>")
            self.take("snapshot")
            self.take("<string>")
        elif word == "trust":
            self.at += 1
            self.take("<word>")
        elif word == "@":
            self.at += 1
            self.take("<word>")
            if self.peek() == "::":
                self.at += 1
                self.take("<word>")
            if self.peek() == "(":
                self.at += 1
                kind = self.tokens[self.at].kind if self.peek() else ""
                if kind not in ("string", "number", "word"):
                    raise ValueError(f"unreadable annotation value {self.peek()!r}")
                self.at += 1
                self.take(")")
        else:
            return False
        return True

    def clause(self) -> Clause:
        start = self.tokens[self.at].start
        kind = self.take("<word>")
        number = float(self.take("<number>"))
        evidence = None
        if kind == "prior":
            self.take("for")
        else:
            self.take("from")
            evidence = self.evidence()
            self.take("to")
        term = self.term()
        last = self.at - 1
        while self.annotation():
            last = self.at - 1
        following = self.peek()
        if following not in ("", "}", "?") and following not in _STATEMENTS:
            raise ValueError(
                f"unreadable annotation on the clause for {term}: {following!r}"
            )
        token = self.tokens[last]
        return Clause(
            kind, number, evidence, term, start, token.start + len(token.text)
        )


def clauses(text: str) -> list[Clause]:
    """Every clause of ``text``, in order. Two may share a key; a caller that
    files clauses by key has to refuse that itself."""
    reader = _Reader(text)
    found: list[Clause] = []
    while reader.at < len(reader.tokens):
        word = reader.peek()
        if word in ("prior", "contributes"):
            found.append(reader.clause())
        elif word == "@":
            # ``@prior`` or ``@key(contributes)`` is an annotation, not a clause.
            reader.annotation()
        else:
            reader.at += 1
    return found
