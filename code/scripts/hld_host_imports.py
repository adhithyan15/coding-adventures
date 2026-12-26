#!/usr/bin/env python3
"""The HLD01 import check: keep host access out of `human-language-data` cores.

Spec: code/specs/HLD01-human-language-data-host-ports.md, section 5.0.

Why
===

A library core that reaches the host by itself (``import fs``, ``process.argv``,
``setTimeout``) can only be tested by patching it, and holds authority nobody
handed to it. The cure is to pass the host in as a parameter, from ``src/host/``
and the entry files. This check keeps that true while the package migrates::

    rule (a)  src/ outside src/host/     no host module, process, clock,
                                         randomness, timer, network global or
                                         computed module specifier
    rule (b)  non-entry src/ modules,    may not import src/host/
              and every other package
    rule (c)  files outside the package  may import the facade or
                                         human-language-data/host-adapters only
                                         if on the consumer list

Most of ``src/`` breaks rule (a) today, so each current breach is recorded as a
pair ``[file, host thing]`` on a list that may only shrink. A listed file still
cannot gain a *new kind* of access, because that is a new pair. An entry that no
longer matches fails too: a list that keeps dead entries leaves room to bring the
access back unnoticed.

"May only shrink" is judged against the base ref (``--base-ref``), so editing the
list in the same pull request cannot widen it. A list that never existed in the
base history is being created, and passes. A list that existed and is now gone
allows nothing, so deleting and recreating it gains nothing. A shallow or
unreadable history cannot tell those two apart, and fails.

How it is put together
======================

The rules are pure functions over a small ``Repo`` interface (read a file, list
files, look at the base ref). ``GitRepo`` at the bottom is the only part that
touches the host; the unit tests use an in-memory fake instead.

**Recorded gap:** ``GitRepo`` is a hand-written bridge, to be generated from
capability contracts later. It runs ``git`` and reads tracked files; only the
``--seed`` option writes, and only the violator list.

**Coverage gaps, known and accepted.** This reads tokens, not a type-checked
program. It does not see: an alias (``const D = Date; D.now()``), ``eval`` or
``new Function``, a ``tsconfig``/bundler path alias that hides the package name,
or a computed specifier in a file *outside* the package. Third-party packages
that wrap the host are caught only if named in ``HOST_WRAPPERS``; any other
wrapper passes. ``window`` and ``self`` can still be passed on unflagged, by an
alias (``const w = window; w.fetch``), as an argument (``f(window)``), or through
``(0, window)``, ``<any>window`` or ``window satisfies T``. Outside the package, candidates come from ``git grep -I``, which
skips files git considers binary. After ``}`` a ``/`` is read as a regex, never
a division. A clean run means none of the listed shapes was found, not that no
host access is possible.

Usage::

    python3 code/scripts/hld_host_imports.py --base-ref origin/main
    python3 code/scripts/hld_host_imports.py --seed     # once, creates the list
"""

from __future__ import annotations

import argparse
import json
import posixpath
import re
import subprocess
import sys
from collections.abc import Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Protocol, TextIO

PACKAGE = "code/packages/typescript/human-language-data"
PACKAGE_NAME = "human-language-data"
VIOLATORS = f"{PACKAGE}/tests/support/host-violators.json"
CONSUMERS = f"{PACKAGE}/tests/support/host-consumers.json"
SOURCE_SUFFIXES = (".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs")

#: The pure list (spec 5.0): named imports of these names only.
PURE = {
    "node:path": frozenset(
        ["basename", "dirname", "isAbsolute", "join", "normalize", "relative", "resolve", "sep"]
    ),
    "node:url": frozenset(["fileURLToPath"]),
    "node:crypto": frozenset(["createHash"]),
    "node:v8": frozenset(["serialize", "deserialize"]),
}
#: ``node:v8`` is pure for this one file and for no other.
ONLY_FILE = {"node:v8": "src/lesson-cache.ts"}

#: Node's built-in modules, so that ``"fs"`` counts the same as ``"node:fs"``.
BUILTINS = frozenset(
    [
        "assert", "async_hooks", "buffer", "child_process", "cluster", "console",
        "constants", "crypto", "dgram", "diagnostics_channel", "dns", "domain",
        "events", "fs", "http", "http2", "https", "inspector", "module", "net",
        "os", "path", "perf_hooks", "process", "punycode", "querystring",
        "readline", "repl", "stream", "string_decoder", "sys", "timers", "tls",
        "trace_events", "tty", "url", "util", "v8", "vm", "wasi",
        "worker_threads", "zlib",
    ]
)

TIMERS = frozenset(
    ["setTimeout", "setInterval", "setImmediate", "clearTimeout", "clearInterval", "clearImmediate"]
)
#: Globals that are a breach by being mentioned at all.
BARE_GLOBALS = TIMERS | {
    "performance", "crypto", "fetch", "WebSocket", "EventSource", "XMLHttpRequest", "navigator",
}
GLOBAL_OBJECTS = frozenset(["globalThis", "global", "window", "self"])
#: Node has no ``window`` or ``self``, and both are ordinary variable names, so
#: the bare word does not count. A host name read through them does
#: (``window.fetch``), and so does a shape that hides what is read: a cast,
#: ``!``, grouping parentheses, a computed ``[...]``, or ``window.window``.
LOCAL_NAMES_TOO = frozenset(["window", "self"])
#: Well-known third-party packages that are the host under another name. A
#: short list of the obvious ones, not a complete one (see "Coverage gaps").
HOST_WRAPPERS = frozenset(
    [
        "axios", "cross-spawn", "execa", "fast-glob", "fs-extra", "glob", "got",
        "graceful-fs", "node-fetch", "rimraf", "shelljs", "undici", "ws",
    ]
)
DYNAMIC = "dynamic-specifier"


# ---------------------------------------------------------------------------
# A tokenizer: just enough TypeScript to not be fooled by strings and comments
# ---------------------------------------------------------------------------


class ScanError(Exception):
    """The source could not be read reliably. Unresolved is not clean."""


@dataclass(frozen=True)
class Token:
    kind: str  # "name", "str", "template", "number", "regex" or "punct"
    value: str
    line: int


#: JavaScript ends a ``//`` or ``#!`` line at any of these, not only at ``\n``.
_LINE_END = re.compile("[\n\r\u2028\u2029]")
_ESCAPE = re.compile(r"\\(u\{([0-9a-fA-F]+)\}|u([0-9a-fA-F]{4})|x([0-9a-fA-F]{2})|(\r\n|.))", re.DOTALL)
_SIMPLE = {"n": "\n", "t": "\t", "r": "\r", "b": "\b", "f": "\f", "v": "\v", "0": "\0"}
_NAME = re.compile(r"(?:[^\W\d]|[$#]|\\u\{[0-9a-fA-F]+\}|\\u[0-9a-fA-F]{4})(?:[\w$]|\\u\{[0-9a-fA-F]+\}|\\u[0-9a-fA-F]{4}|\u200c|\u200d)*")
_NUMBER = re.compile(r"\.?\d(?:[\w.]|(?<=[eE])[+-])*")
#: A backslash-CRLF is one continuation; every other escape is two characters.
#: The alternatives must not overlap, or an unterminated string backtracks
#: exponentially.
_STRING = re.compile(r"\"(?:\\\r\n|\\.|[^\"\\\n])*\"|'(?:\\\r\n|\\.|[^'\\\n])*'", re.DOTALL)
_REGEX = re.compile(r"/(?![*/])(?:\\.|\[(?:\\.|[^\]\\\n])*\]|[^/\\\[\n])+/[a-z]*")
#: After these words a ``/`` starts a regular expression, not a division.
_REGEX_AFTER = frozenset(
    [
        "return", "typeof", "instanceof", "in", "of", "new", "delete", "void",
        "throw", "case", "do", "else", "yield", "await",
    ]
)


def _unescape(body: str) -> str:
    def one(match: re.Match[str]) -> str:
        code = match.group(2) or match.group(3) or match.group(4)
        if code:
            value = int(code, 16)
            return chr(value) if value <= 0x10FFFF else match.group(0)
        char = match.group(5)
        return "" if char in ("\r\n", "\r", "\n") else _SIMPLE.get(char, char)

    return _ESCAPE.sub(one, body)


def _is_value(tokens: list[Token], last: int) -> bool:
    """Would a ``/`` after ``tokens[last]`` be a division?

    **Ambiguity kept on purpose:** after ``}`` this says "regex". A ``}`` may
    close a block (a regex may follow) or an object literal (only a division
    may), and telling them apart needs a parser. Dividing an object literal is
    meaningless code, and a regex cannot run past its own line.
    """

    # Postfix `++`/`--` and TypeScript's `x!` are values only after a value, so
    # look through them. A loop, so that thousands of `!` cannot overflow.
    while last >= 0 and tokens[last].kind == "punct" and tokens[last].value in ("++", "--", "!"):
        last -= 1
    if last < 0:
        return False
    token = tokens[last]
    if token.kind == "punct":
        return token.value in (")", "]")
    if token.kind != "name" or token.value not in _REGEX_AFTER:
        return True
    # `o.in`, `o?.of`: a property that happens to be spelled like a keyword.
    # Only punctuation: the string "." before `in` is not a property access.
    before = tokens[last - 1] if last > 0 else None
    return before is not None and before.kind == "punct" and before.value in (".", "?.")


def tokenize(text: str, *, strict: bool = True) -> list[Token]:
    """Split ``text`` into tokens, dropping comments.

    ``strict=False`` is for files outside the package, which may hold JSX: a
    lone quote there is prose ("don't"), so it is kept as punctuation.
    """

    tokens: list[Token] = []
    #: One entry per open template substitution: how many ``{`` are open in it.
    templates: list[int] = []
    position, line, length = 0, 1, len(text)

    def line_end(start: int) -> int:
        found = _LINE_END.search(text, start)
        return found.start() if found else length

    if text.startswith("#!"):
        position = line_end(0)

    def emit(kind: str, value: str) -> None:
        tokens.append(Token(kind, value, line))

    def template_from(start: int) -> int:
        """Scan template text; stop after the closing backtick or ``${``."""

        index = start
        while index < length:
            if text[index] == "\\":
                index += 2
            elif text[index] == "`":
                return index + 1
            elif text.startswith("${", index):
                templates.append(0)
                return index + 2
            else:
                index += 1
        raise ScanError(f"line {line}: unterminated template literal")

    while position < length:
        char = text[position]
        if char.isspace():
            line += char == "\n"
            position += 1
        elif text.startswith("//", position):
            position = line_end(position)
        elif text.startswith("/*", position):
            end = text.find("*/", position + 2)
            if end < 0:
                raise ScanError(f"line {line}: unterminated block comment")
            line += text.count("\n", position, end)
            position = end + 2
        elif char in "\"'":
            match = _STRING.match(text, position)
            if match:
                emit("str", _unescape(match.group(0)[1:-1]))
                line += match.group(0).count("\n")
                position = match.end()
            elif strict:
                raise ScanError(f"line {line}: unterminated string")
            else:
                emit("punct", char)
                position += 1
        elif char == "`" or (char == "}" and templates and templates[-1] == 0):
            if char == "}":
                templates.pop()
                emit("punct", ")")  # close of `${`: a value may follow with `/`
            else:
                emit("template", "`")
            end = template_from(position + 1)
            if text[end - 1] == "{":
                emit("punct", "(")
            line += text.count("\n", position, end)
            position = end
        elif char == "/" and not _is_value(tokens, len(tokens) - 1) and (
            match := _REGEX.match(text, position)
        ):
            emit("regex", match.group(0))
            position = match.end()
        elif (char.isdigit() or (char == "." and text[position + 1 : position + 2].isdigit())) and (
            match := _NUMBER.match(text, position)
        ):
            emit("number", match.group(0))
            position = match.end()
        elif match := _NAME.match(text, position):
            emit("name", _unescape(match.group(0)))
            position = match.end()
        else:
            if templates and char in "{}":
                templates[-1] += 1 if char == "{" else -1
            value = next((p for p in ("...", "?.", "++", "--") if text.startswith(p, position)), char)
            emit("punct", value)
            position += len(value)
    if templates:
        raise ScanError(f"line {line}: unterminated template substitution")
    return tokens


# ---------------------------------------------------------------------------
# What a module imports, and which ambient things it touches
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class Import:
    specifier: str | None  # None: not a string literal
    #: The named imports, or None for default, namespace, side effect or dynamic.
    names: tuple[str, ...] | None
    line: int


class _Cursor:
    """Tokens with safe look-around: off either end is an empty token."""

    _END = Token("punct", "", 0)

    def __init__(self, tokens: list[Token]) -> None:
        self.tokens = tokens

    def __getitem__(self, index: int) -> Token:
        return self.tokens[index] if 0 <= index < len(self.tokens) else self._END

    def is_punct(self, index: int, value: str) -> bool:
        return self[index].kind == "punct" and self[index].value == value

    def is_member(self, index: int) -> bool:
        """Is this token a property name (``a.fetch``, ``a?.process``)?"""

        return self.is_punct(index - 1, ".") or self.is_punct(index - 1, "?.")

    def is_key(self, index: int) -> bool:
        """``{ process: 1 }`` or an interface member, not a use of the global."""

        colon = index + 2 if self.is_punct(index + 1, "?") else index + 1
        return self.is_punct(colon, ":") and any(
            self.is_punct(index - 1, p) for p in ("{", ",", ";")
        )

    def member_after(self, index: int) -> tuple[str | None, bool]:
        """``(name, accessed)`` for ``x.name``, ``x?.name`` and ``x["name"]``."""

        step = index + 1
        if self.is_punct(step, "?.") and self.is_punct(step + 1, "["):
            step += 1
        if (self.is_punct(step, ".") or self.is_punct(step, "?.")) and self[step + 1].kind == "name":
            return self[step + 1].value, True
        if self.is_punct(step, "["):
            if self[step + 1].kind == "str" and self.is_punct(step + 2, "]"):
                return self[step + 1].value, True
            return None, True
        return None, False


def _named_list(cursor: _Cursor, index: int) -> tuple[tuple[str, ...], int]:
    """Read ``{ a, type b as c }`` from the ``{``; return names and the ``}``."""

    names: list[str] = []
    expect = True
    index += 1
    while cursor[index].value and not cursor.is_punct(index, "}"):
        token = cursor[index]
        if cursor.is_punct(index, ","):
            expect = True
        elif expect:
            following = cursor[index + 1]
            if token.value == "type" and following.value not in (",", "}", "as"):
                pass  # the `type` modifier; the name comes next
            else:
                names.append(token.value)
                expect = False
        index += 1
    return tuple(names), index


def imports_of(tokens: list[Token]) -> tuple[list[Import], set[int]]:
    """Every module load, and the token positions that belong to import clauses."""

    cursor = _Cursor(tokens)
    found: list[Import] = []
    clause: set[int] = set()

    def literal(index: int) -> str | None:
        return cursor[index].value if cursor[index].kind == "str" else None

    def call(index: int, line: int) -> None:
        """``import(...)`` or ``require(...)`` with ``index`` at the ``(``."""

        closed = cursor.is_punct(index + 2, ")") or cursor.is_punct(index + 2, ",")
        found.append(Import(literal(index + 1) if closed else None, None, line))

    for index, token in enumerate(tokens):
        if token.kind != "name" or cursor.is_member(index) or cursor.is_key(index):
            continue
        if token.value == "import":
            if cursor.is_punct(index + 1, "."):
                if cursor[index + 3].value == "." and cursor[index + 4].value == "glob":
                    found.append(Import(None, None, token.line))
            elif cursor.is_punct(index + 1, "("):
                call(index + 1, token.line)
            elif cursor[index + 1].kind == "str":
                found.append(Import(cursor[index + 1].value, None, token.line))
            else:
                _static(cursor, index, found, clause)
        elif token.value == "export":
            _reexport(cursor, index, found, clause)
        elif token.value == "require":
            if cursor.is_punct(index + 1, "("):
                call(index + 1, token.line)
            elif not cursor.is_punct(index + 1, "."):
                found.append(Import(None, None, token.line))
    return found, clause


def _static(cursor: _Cursor, index: int, found: list[Import], clause: set[int]) -> None:
    """``import <clause> from "x"``. ``import a = require("x")`` is left to require."""

    step = index + 1
    if cursor[step].value == "type" and cursor[step + 1].value not in ("from", ",", "="):
        step += 1
    names: tuple[str, ...] | None = None
    plain = True  # only a `{ ... }` clause yields names
    while cursor[step].value:
        if cursor[step].value == "from" and cursor[step + 1].kind == "str":
            found.append(
                Import(cursor[step + 1].value, names if plain else None, cursor[index].line)
            )
            clause.update(range(index, step + 2))
            return
        if cursor.is_punct(step, "="):
            return
        if cursor.is_punct(step, "{"):
            names, step = _named_list(cursor, step)
        elif cursor.is_punct(step, "*") or cursor[step].kind == "name":
            plain = False
        elif not cursor.is_punct(step, ","):
            break
        step += 1
    raise ScanError(f"line {cursor[index].line}: import statement not understood")


def _reexport(cursor: _Cursor, index: int, found: list[Import], clause: set[int]) -> None:
    """``export * from "x"`` and ``export { a } from "x"``."""

    step = index + 1
    if cursor[step].value == "type":
        step += 1
    names: tuple[str, ...] | None = None
    if cursor.is_punct(step, "*"):
        step += 1
        if cursor[step].value == "as":
            step += 2
    elif cursor.is_punct(step, "{"):
        names, step = _named_list(cursor, step)
        step += 1
    else:
        return  # a local declaration, not a re-export
    if cursor[step].value == "from" and cursor[step + 1].kind == "str":
        found.append(Import(cursor[step + 1].value, names, cursor[index].line))
        clause.update(range(index, step + 2))


def ambient_uses(tokens: list[Token], clause: set[int]) -> list[tuple[str, int]]:
    """``(what, line)`` for each use of an ambient host global."""

    cursor = _Cursor(tokens)
    uses: list[tuple[str, int]] = []

    def disguised(index: int) -> bool:
        """``x!``, ``x as T`` or ``(x).y``: the holder is about to be used."""

        following = cursor[index + 1]
        if following.value == "as" or (
            cursor.is_punct(index + 1, "!") and not cursor.is_punct(index + 2, "=")
        ):
            return True
        left, right = index - 1, index + 1
        while cursor.is_punct(left, "(") and cursor.is_punct(right, ")"):
            before = cursor.tokens[:left]
            if _is_value(before, len(before) - 1):
                return False  # a call, `f(window).x`, not grouping
            if any(cursor.is_punct(right + 1, p) for p in (".", "?.", "[", "!")):
                return True
            left, right = left - 1, right + 1
        return False

    def judge(index: int, name: str, after: int) -> None:
        """``index`` holds the name; a member access would follow ``after``."""

        line = cursor[index].line
        member, accessed = cursor.member_after(after)
        if name == "process":
            uses.append((f"process.{member}" if member else "process", line))
        elif name in BARE_GLOBALS:
            uses.append((name, line))
        elif name == "Math" and accessed and member in ("random", None):
            uses.append(("Math.random", line))
        elif name == "Date":
            constructed = cursor[index - 1].value == "new"
            called = cursor.is_punct(after + 1, "(")
            if accessed:
                if member in ("now", None):
                    uses.append(("Date.now", line))
            elif called and cursor.is_punct(after + 2, ")") or constructed and not called:
                uses.append(("new Date()", line))

    for index, token in enumerate(tokens):
        if token.kind != "name" or index in clause:
            continue
        if cursor.is_member(index) or cursor.is_key(index):
            continue
        if token.value in GLOBAL_OBJECTS:
            member, accessed = cursor.member_after(index)
            if member is None:
                if token.value not in LOCAL_NAMES_TOO or accessed or disguised(index):
                    uses.append((token.value, token.line))
                continue
            if token.value in LOCAL_NAMES_TOO and disguised(index):
                uses.append((token.value, token.line))
            if member in GLOBAL_OBJECTS:
                uses.append((member, token.line))  # `window.window`, `globalThis.self`
                continue
            # Judge `globalThis.X` as if X had been written bare. The member
            # token sits two places on, after `.`, `?.` or `[` (and `?.[`
            # is one further); a `["X"]` form also has a closing bracket.
            at = index + 2
            while cursor[at].value != member:
                at += 1
            judge(at, member, at + 1 if cursor[at].kind == "str" else at)
        else:
            judge(index, token.value, index)
    return uses


# ---------------------------------------------------------------------------
# The three rules
# ---------------------------------------------------------------------------


def builtin_name(specifier: str) -> str | None:
    """``node:x`` for a built-in module specifier, else None."""

    if specifier.startswith("node:"):
        return specifier
    return f"node:{specifier}" if specifier.split("/")[0] in BUILTINS else None


def _target(path: str, specifier: str) -> str:
    """A relative specifier resolved against its file; others unchanged."""

    if specifier.startswith("."):
        return posixpath.normpath(posixpath.join(posixpath.dirname(path), specifier))
    return specifier


def is_entry(relative: str) -> bool:
    name = posixpath.basename(relative)
    return name == "cli.ts" or name.endswith("-cli.ts")


def check_source(relative: str, text: str) -> tuple[dict[str, int], list[str]]:
    """One file of the package's ``src/``.

    Returns its rule (a) breaches as ``{use: first line}`` and its rule (b)
    problems. ``relative`` is relative to the package, e.g. ``src/loader.ts``.
    """

    if relative.startswith("src/host/"):
        return {}, []
    tokens = tokenize(text)
    imports, clause = imports_of(tokens)
    breaches: dict[str, int] = {}
    problems: list[str] = []

    def breach(use: str, line: int) -> None:
        breaches[use] = min(line, breaches.get(use, line))

    for item in imports:
        if item.specifier is None:
            breach(DYNAMIC, item.line)
            continue
        module = builtin_name(item.specifier)
        if module is not None:
            allowed = PURE.get(module)
            if (
                allowed is None
                or item.names is None
                or not set(item.names) <= allowed
                or ONLY_FILE.get(module, relative) != relative
            ):
                breach(module, item.line)
            continue
        parts = item.specifier.split("/")
        package = "/".join(parts[:2]) if item.specifier.startswith("@") else parts[0]
        if package in HOST_WRAPPERS:
            breach(package, item.line)
            continue
        target = _target(relative, item.specifier)
        # A relative path that leaves src/ reaches code this check never reads.
        if item.specifier.startswith(".") and target != "src" and not target.startswith("src/"):
            breach(f"outside-src:{target}", item.line)
        own = f"{PACKAGE_NAME}/"
        if own in target:
            target = target.split(own, 1)[1]
        if not is_entry(relative) and (
            target == "host-adapters" or re.match(r"(src|dist)/host(/|$)", target)
        ):
            problems.append(
                f"{PACKAGE}/{relative}:{item.line}: rule (b): only an entry file or "
                f"src/host/ may import {item.specifier!r}; take a port as a parameter"
            )
    for use, line in ambient_uses(tokens, clause):
        breach(use, line)
    return breaches, problems


def check_outside(path: str, text: str, consumers: frozenset[str]) -> list[str]:
    """Rules (b) and (c) for one file that is not part of the package."""

    imports, _ = imports_of(tokenize(text, strict=False))
    problems: list[str] = []
    listed = any(
        path == entry or (entry.endswith("/") and path.startswith(entry)) for entry in consumers
    )
    for item in imports:
        if item.specifier is None:
            continue  # recorded gap: see the module docstring
        target = _target(path, item.specifier)
        marker = f"{PACKAGE_NAME}/"
        if marker not in target:
            continue
        inside = target.split(marker, 1)[1]
        public = inside == "host-adapters" or re.fullmatch(r"(src|dist)/host/facade(\.[jt]s)?", inside)
        if public:
            if not listed:
                problems.append(
                    f"{path}:{item.line}: rule (c): {item.specifier!r} is only for "
                    f"consumers listed in {CONSUMERS}"
                )
        elif re.match(r"(src|dist)/host(/|$)", inside):
            problems.append(
                f"{path}:{item.line}: rule (b): {item.specifier!r} reaches into src/host/; "
                "no other package may import it by path"
            )
    return problems


# ---------------------------------------------------------------------------
# The two shrink-only lists
# ---------------------------------------------------------------------------


class ListError(Exception):
    """A list file is malformed, or its history cannot be trusted."""


class Repo(Protocol):
    """What the check needs from the world, and nothing else."""

    def source_files(self) -> Sequence[str]:
        """Repository paths of the package's ``src/`` files."""

    def outside_files(self) -> Sequence[str]:
        """Source files outside the package that mention its name."""

    def read(self, path: str) -> str | None:
        """Text of a file, or None if there is no such file."""

    def read_base(self, ref: str, path: str) -> str | None:
        """Text of ``path`` at ``ref``, or None if ``ref`` does not have it."""

    def existed_in_history(self, ref: str, path: str) -> bool:
        """Did any commit reachable from ``ref`` touch ``path``?

        Raises ListError when history is shallow or unreadable.
        """


def _unique_keys(pairs: list[tuple[str, object]]) -> dict[str, object]:
    keys = [key for key, _ in pairs]
    if len(keys) != len(set(keys)):
        raise ValueError("duplicate object key")
    return dict(pairs)


def _load(text: str, key: str, label: str) -> list[object]:
    try:
        document = json.loads(text, object_pairs_hook=_unique_keys)
    except ValueError as error:
        raise ListError(f"{label}: not valid JSON ({error})") from error
    if (
        not isinstance(document, dict)
        or set(document) != {"comment", key}
        or not isinstance(document[key], list)
    ):
        raise ListError(f"{label}: must hold exactly 'comment' and a '{key}' list")
    return document[key]


def parse_violators(text: str, label: str) -> set[tuple[str, str]]:
    pairs: set[tuple[str, str]] = set()
    for item in _load(text, "violators", label):
        if not (
            isinstance(item, list)
            and len(item) == 2
            and all(isinstance(part, str) and part for part in item)
        ):
            raise ListError(f"{label}: each violator is a [file, use] pair, got {item!r}")
        pair = (item[0], item[1])
        if pair in pairs:
            raise ListError(f"{label}: duplicate pair {item!r}")
        pairs.add(pair)
    return pairs


def parse_consumers(text: str, label: str) -> set[str]:
    """Consumer entries: a file, or a directory ending ``/`` inside one program
    or package. Nothing broad enough to cover several of them."""

    entries: set[str] = set()
    for item in _load(text, "consumers", label):
        if not (
            isinstance(item, str)
            and re.fullmatch(r"code/(programs|packages)/[^/]+/[^/]+/.*", item)
            and ".." not in item.split("/")
            and not item.startswith(f"{PACKAGE}/")
            and item not in entries
        ):
            raise ListError(f"{label}: bad or duplicate consumer entry {item!r}")
        entries.add(item)
    return entries


def growth(repo: Repo, base_ref: str, path: str, parse, current: set) -> list[str]:
    """Entries of ``current`` that the base ref does not allow."""

    if not current:
        return []  # nothing listed, so nothing can have grown
    before = repo.read_base(base_ref, path)
    if before is None:
        if not repo.existed_in_history(base_ref, path):
            return []  # being created for the first time
        allowed: set = set()  # deleted on the base: nothing may come back
    else:
        allowed = parse(before, f"{base_ref}:{path}")
    return [
        f"{path}: {entry!r} is not allowed by {base_ref}; this list may only shrink"
        for entry in sorted(current - allowed)
    ]


def scan(repo: Repo) -> tuple[dict[tuple[str, str], int], list[str]]:
    """Every rule (a) breach in ``src/`` with its line, and rule (b) problems."""

    files = [path for path in repo.source_files() if path.endswith(SOURCE_SUFFIXES)]
    problems: list[str] = [] if files else [f"{PACKAGE}/src: no source files found"]
    breaches: dict[tuple[str, str], int] = {}
    for path in sorted(files):
        relative = path[len(PACKAGE) + 1 :]
        text = repo.read(path)
        try:
            if text is None:
                raise ScanError("cannot be read")
            found, outside_rules = check_source(relative, text)
        except ScanError as error:
            problems.append(f"{path}: not analysed: {error}")
            continue
        problems.extend(outside_rules)
        breaches.update({(relative, use): line for use, line in found.items()})
    return breaches, problems


def check(repo: Repo, base_ref: str | None = None) -> list[str]:
    """Return every violation; an empty list means the check passed."""

    breaches, problems = scan(repo)
    try:
        lists: dict[str, set] = {}
        for path, parse in ((VIOLATORS, parse_violators), (CONSUMERS, parse_consumers)):
            text = repo.read(path)
            lists[path] = set() if text is None else parse(text, path)
            if base_ref:
                problems.extend(growth(repo, base_ref, path, parse, lists[path]))
        listed = lists[VIOLATORS]
        for relative, use in sorted(set(breaches) - listed):
            problems.append(
                f"{PACKAGE}/{relative}:{breaches[relative, use]}: rule (a): {use}. "
                "Take it as a port (src/ports.ts) instead of reaching for the host"
            )
        for relative, use in sorted(listed - set(breaches)):
            problems.append(
                f"{VIOLATORS}: stale pair [{relative!r}, {use!r}]; delete it"
            )
        consumers = frozenset(lists[CONSUMERS])
        for path in sorted(repo.outside_files()):
            text = repo.read(path)
            try:
                if text is None:
                    raise ScanError("cannot be read")
                problems.extend(check_outside(path, text, consumers))
            except ScanError as error:
                problems.append(f"{path}: not analysed: {error}")
    except ListError as error:
        problems.append(str(error))
    return problems


def render_violators(pairs: Sequence[tuple[str, str]]) -> str:
    """One pair per line, sorted, so that two branches rarely collide."""

    comment = (
        "HLD01 section 5.0: host access that src/ still has. Shrink-only; "
        "it must be empty by the end of slice A6."
    )
    rows = ",\n".join(f"    {json.dumps(list(pair))}" for pair in sorted(pairs))
    body = f"[\n{rows}\n  ]" if rows else "[]"
    return f'{{\n  "comment": {json.dumps(comment)},\n  "violators": {body}\n}}\n'


# ---------------------------------------------------------------------------
# The adapter: the only part that touches the host
# ---------------------------------------------------------------------------


class GitRepo:
    """A checkout read through ``git``; works in a sparse worktree too."""

    def __init__(self, root: Path) -> None:
        self.root = root

    def _git(self, *args: str, ok: tuple[int, ...] = (0,)) -> bytes:
        result = subprocess.run(["git", *args], cwd=self.root, capture_output=True, check=False)
        if result.returncode not in ok:
            message = result.stderr.decode("utf-8", "replace").strip()
            raise ListError(f"git {args[0]} failed: {message}")
        return result.stdout

    def _paths(self, *args: str, ok: tuple[int, ...] = (0,)) -> set[str]:
        out = self._git(*args, ok=ok).decode("utf-8", "surrogateescape")
        return {name for name in out.split("\0") if name}

    def source_files(self) -> list[str]:
        return sorted(
            self._paths("ls-files", "-z", "-co", "--exclude-standard", "--", f"{PACKAGE}/src")
        )

    def outside_files(self) -> list[str]:
        specs = [f"*{suffix}" for suffix in SOURCE_SUFFIXES] + [f":(exclude){PACKAGE}/**"]
        # The index finds files a sparse checkout left out; the worktree finds
        # edits and new files not staged yet. Exit 1 means "no match".
        found: set[str] = set()
        for where in ("--cached", "--untracked"):
            found |= self._paths(
                "grep", where, "-I", "-l", "-z", "-F", PACKAGE_NAME, "--", *specs, ok=(0, 1)
            )
        return sorted(found)

    def read(self, path: str) -> str | None:
        full = self.root / path
        if full.is_symlink():
            return None
        if full.is_file():
            return full.read_bytes().decode("utf-8", "replace")
        # Not on disk. Read the index only if sparse checkout left it out
        # (tag "S"); a deleted file really is gone.
        if not self._git("ls-files", "-t", "--", path).startswith(b"S "):
            return None
        return self._git("cat-file", "blob", f":{path}").decode("utf-8", "replace")

    def _commit(self, ref: str) -> str:
        if ref.startswith("-"):
            raise ListError(f"invalid base ref {ref!r}")
        out = self._git("rev-parse", "--verify", "--end-of-options", f"{ref}^{{commit}}")
        return out.decode("ascii").strip()

    def read_base(self, ref: str, path: str) -> str | None:
        commit = self._commit(ref)
        if not self._git("ls-tree", "-z", "--name-only", commit, "--", path):
            return None
        return self._git("cat-file", "blob", f"{commit}:{path}").decode("utf-8", "replace")

    def existed_in_history(self, ref: str, path: str) -> bool:
        commit = self._commit(ref)
        if self._git("rev-parse", "--is-shallow-repository").strip() != b"false":
            raise ListError(
                f"{path}: absent at {ref} and the history is shallow, so it cannot be "
                "told whether it ever existed; fetch full history"
            )
        return bool(self._git("log", "-1", "--format=%H", commit, "--", path).strip())


def main(
    argv: list[str] | None = None, *, out: TextIO | None = None, err: TextIO | None = None
) -> int:
    out, err = out or sys.stdout, err or sys.stderr
    parser = argparse.ArgumentParser(description="The HLD01 import check.")
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[2])
    parser.add_argument("--base-ref", help="ref whose lists are the upper bound")
    parser.add_argument("--seed", action="store_true", help="create the violator list once")
    args = parser.parse_args(argv)
    root = args.root.resolve()
    repo = GitRepo(root)
    try:
        if args.seed:
            if (root / VIOLATORS).exists():
                print("hld_host_imports: refusing to seed, the list exists", file=err)
                return 1
            breaches, problems = scan(repo)
            if not problems:
                (root / VIOLATORS).parent.mkdir(parents=True, exist_ok=True)
                (root / VIOLATORS).write_text(render_violators(list(breaches)), encoding="utf-8")
                print(f"wrote {len(breaches)} violator pair(s)", file=out)
        else:
            problems = check(repo, args.base_ref)
    except ListError as error:
        problems = [str(error)]
    if problems:
        print("hld_host_imports: FAILED", file=err)
        for problem in problems:
            print(f"  {problem}", file=err)
        return 1
    if not args.seed:
        print("hld_host_imports: passed", file=out)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
