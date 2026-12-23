#!/usr/bin/env python3
"""Fail if any ``.tokens`` regex backtracks exponentially (ReDoS, CWE-1333).

Why this exists
===============

The grammar files under ``code/grammars/`` hand their regexes to whatever
engine each language lexer uses. Python ``re``, JavaScript ``RegExp``, Ruby,
Perl, Dart and PCRE all *backtrack*: when a match fails they retry every other
way of splitting the input between the parts of the pattern. If two parts can
consume the same character, the number of splits doubles per character::

    ([^"\\\\]|\\\\.|\\n)*        a newline is matched by [^"\\\\] AND by \\n

    "\\"\\"\\"" + "\\n" * 10   ->  2^10 = 1024 retries
    "\\"\\"\\"" + "\\n" * 40   ->  2^40 = a million million retries

So a ~40-byte unterminated string literal could hang a lexer. The fix is to
make the alternatives disjoint (``[^"\\\\\\n]|\\\\.|\\n``), which matches the
same strings with exactly one way to match each.

How the check works
===================

For every regex in every ``.tokens`` file we build *hostile* inputs::

    opener  +  pump * 48  +  tail
    \"\"\"        \\n               \\x01

an opening delimiter that is never closed, a short chunk repeated many times,
and a tail that forces the match to fail. All inputs for one pattern share a
CPU-time budget. A pattern that is linear (or mildly polynomial) finishes in
milliseconds at this size; an exponential one needs longer than the age of the
universe. That gap is why the check does not flake: the budget measures CPU
time (not wall time, so a busy runner cannot spend it) and sits far above the
slowest honest pattern.

A fixed list of openers cannot guess every literal prefix, so each pattern also
gets attacks *derived from itself*: for every repeat in the parsed regex, the
text leading up to it becomes the opener and pieces of its body become pumps.

Shipped copies
==============

Lexer packages check in generated copies of the grammars, and those can go
stale: a fixed ``.tokens`` file does not fix a copy nobody regenerated. So the
string literals of every grammar-looking source file in a backtracking-engine
language are tested too. (Rust ``regex``, Go RE2 and Haskell ``regex-tdfa`` do
not backtrack exponentially, so their copies are skipped.)

This is a detector, not a proof. It catches the exponential shapes its attacks
can reach; it does not try to catch polynomial backtracking, which is slow only
for much longer inputs.

Usage
=====

This check is **local only**: CI does not run it. Run it before pushing any
change to ``code/grammars/**/*.tokens`` or to a checked-in copy of a grammar
inside a lexer package (about 20 s), from the repository root. It does not scan
hand-written lexer or preprocessor regexes. Command::

    python3 code/scripts/token_regex_redos.py [--grammar-dir DIR] [--packages-dir DIR]

Its unit tests are local too. Run them when you change this script::

    python3 -m unittest discover -s code/scripts/tests -p test_token_regex_redos.py

Exit status is 0 when clean, 1 on findings, 2 when the check cannot run.
"""

from __future__ import annotations

import argparse
import re
import signal
import sys
from collections.abc import Iterator
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
#: CPU seconds allowed for ALL hostile inputs of one pattern. The slowest
#: clean pattern needs a small fraction of a second.
BUDGET_SECONDS = 5.0

#: How many times each pump is repeated.
REPEAT = 48

#: Definitions Python ``re`` cannot compile, so this check cannot test them.
#: Keyed by (grammar file, definition name). The list may only shrink: any
#: other compile failure is an error, and so is an entry that no longer fails.
UNCOMPILABLE: frozenset[tuple[str, str]] = frozenset(
    {
        # Unicode property classes (\p{L}): Python ``re`` has no spelling.
        ("mermaid/er.tokens", "COMMA_ATTRIBUTE_TYPE"),
        ("mermaid/er.tokens", "IDENTIFIER"),
    }
)


def _openers() -> list[str]:
    """Delimiters that start a token which may then never be closed."""

    prefixes = ["", "r", "R", "b", "B", "u", "U", "f", "F"]
    prefixes += [a + b for a in "rR" for b in "bBfFuU"]
    prefixes += [b + a for a in "rR" for b in "bBfFuU"]
    quoted = [p + q for p in prefixes for q in ('"', "'", '"""', "'''")]
    other = [
        "", "$\"", "$@\"", "@$\"", "@\"", "`", "/", "/*", "/**", "//", "(*",
        "{-", "<!--", "--", "--[[", "[", "[[", "{", "{{", "(", "<", "#", "%",
        ";", "?", "-", "0", "a", "a[", "a(", "a-", "-.", ":::",
        "classDef ", "style ", "element ", "pipeline ",
    ]  # fmt: skip
    return quoted + other


#: Short chunks to repeat. Each is something two parts of a pattern might both
#: be willing to consume.
PUMPS = (
    "\n", "\r\n", "\\", "\\\n", "\\a", "\\\"", "a", "0", " ", "\t", "}", "{",
    "}}", "{{", '""', "''", '"', "'", "a ", " a", "00", "0_", "..", "-", "--",
    ".", ":", "*", "/", "]", "=", "a\n", "$", "aa-", "a.", "é",
)  # fmt: skip

#: What follows the pumps: nothing, or a byte that no token expects.
TAILS = ("", "\x01", "\n\x01")

OPENERS = tuple(_openers())


#: Characters tried as members of a character class, besides its own literals.
_POOL = "a0_ \t\n\r\"'\\{}[]()<>-.:;/*+=?!@#$%&|,~`^é"
_CATEGORIES = {
    "CATEGORY_DIGIT": r"\d", "CATEGORY_NOT_DIGIT": r"\D",
    "CATEGORY_SPACE": r"\s", "CATEGORY_NOT_SPACE": r"\S",
    "CATEGORY_WORD": r"\w", "CATEGORY_NOT_WORD": r"\W",
}  # fmt: skip
_REPEATS = ("MAX_REPEAT", "MIN_REPEAT")


def _members(items: list) -> list[str]:
    """A few characters matched by the parsed character class ``items``."""

    negated = bool(items) and str(items[0][0]) == "NEGATE"
    own, tests = [], []
    for op, value in items:
        kind = str(op)
        if kind == "LITERAL":
            own.append(chr(value))
            tests.append(lambda c, v=value: ord(c) == v)
        elif kind == "RANGE":
            own += [chr(value[0]), chr(value[1])]
            tests.append(lambda c, v=value: v[0] <= ord(c) <= v[1])
        elif kind == "CATEGORY":
            shorthand = _CATEGORIES.get(str(value))
            if shorthand:
                tests.append(lambda c, x=shorthand: re.match(x, c) is not None)
    candidates = dict.fromkeys(own + list(_POOL))
    return [c for c in candidates if any(t(c) for t in tests) != negated]


def _sample(items: object) -> str:
    """A short string that the parsed sequence ``items`` can consume."""

    out = []
    for op, value in items:
        kind = str(op)
        if kind == "LITERAL":
            out.append(chr(value))
        elif kind in ("ANY", "NOT_LITERAL"):
            out.append("b" if kind == "NOT_LITERAL" and value == ord("a") else "a")
        elif kind == "IN":
            out.append(_members(value)[:1] and _members(value)[0] or "")
        elif kind == "BRANCH":
            out.append(_sample(value[1][0]))
        elif kind == "SUBPATTERN":
            out.append(_sample(value[3]))
        elif kind in _REPEATS:
            out.append(_sample(value[2]) * min(value[0], 8))
    return "".join(out)


def _pieces(items: object) -> Iterator[str]:
    """Every class member, literal and alternative found inside ``items``."""

    for op, value in items:
        kind = str(op)
        if kind == "LITERAL":
            yield chr(value)
        elif kind == "IN":
            yield from _members(value)[:6]
        elif kind == "ANY":
            yield from ("a", " ")
        elif kind == "BRANCH":
            for alternative in value[1]:
                yield _sample(alternative)
                yield from _pieces(alternative)
        elif kind == "SUBPATTERN":
            yield from _pieces(value[3])
        elif kind in _REPEATS:
            yield from _pieces(value[2])


def _attacks(items: object, prefix: str) -> Iterator[tuple[str, list[str]]]:
    """(opener, pumps) for every repeat in the parsed sequence ``items``."""

    for op, value in items:
        kind = str(op)
        if kind == "BRANCH":
            for alternative in value[1]:
                yield from _attacks(alternative, prefix)
        elif kind == "SUBPATTERN":
            yield from _attacks(value[3], prefix)
        elif kind in _REPEATS:
            body = value[2]
            if value[1] > 8:
                pumps = dict.fromkeys([_sample(body), *_pieces(body)])
                yield prefix, [p for p in pumps if p][:24]
            yield from _attacks(body, prefix)
        prefix += _sample([(op, value)])


# The parser is private, but it is the only way to see a pattern's tree. It is
# ``re._parser`` from Python 3.11 and ``sre_parse`` before that.
try:
    _parse = re._parser.parse
except AttributeError:
    from sre_parse import parse as _parse


def derived_inputs(pattern: str) -> list[str]:
    """Hostile inputs built from the structure of ``pattern`` itself."""

    inputs: dict[str, None] = {}
    for opener, pumps in _attacks(_parse(pattern), ""):
        mixed = pumps + [a + b for a in pumps[:6] for b in pumps[:6] if a != b]
        for pump in mixed:
            for tail in TAILS:
                inputs[opener + pump * REPEAT + tail] = None
    return list(inputs)


def hostile_inputs() -> Iterator[str]:
    """Every opener, followed by every repeated pump, followed by every tail."""

    for opener in OPENERS:
        for pump in PUMPS:
            body = opener + pump * REPEAT
            for tail in TAILS:
                yield body + tail


class _OverBudget(Exception):
    """Raised by the CPU-time alarm while a match is still backtracking."""


def _alarm(_signum: int, _frame: object) -> None:
    raise _OverBudget


def compile_like_a_lexer(pattern: str, case_sensitive: bool) -> re.Pattern[str]:
    """Compile a ``.tokens`` pattern, translating the two Rust-only spellings."""

    translated = re.sub(
        r"\\x\{([0-9A-Fa-f]+)\}", lambda m: "\\U%08x" % int(m[1], 16), pattern
    ).replace(r"\z", r"\Z")
    return re.compile(translated, 0 if case_sensitive else re.IGNORECASE)


def slow_input(
    compiled: re.Pattern[str], inputs: list[str], budget: float = BUDGET_SECONDS
) -> str | None:
    """Return the input being matched when the CPU budget ran out, else None.

    CPython's regex engine checks for signals while it backtracks, so the
    alarm interrupts even a match that would never return.
    """

    inputs = [*derived_inputs(compiled.pattern), *inputs]
    previous = signal.signal(signal.SIGVTALRM, _alarm)
    current = ""
    try:
        signal.setitimer(signal.ITIMER_VIRTUAL, budget)
        for current in inputs:
            compiled.match(current)
    except _OverBudget:
        return current
    finally:
        signal.setitimer(signal.ITIMER_VIRTUAL, 0)
        signal.signal(signal.SIGVTALRM, previous)
    return None


#: ``NAME = /`` -- the start of a regex definition, at any indentation (skip,
#: group and error sections indent their definitions).
_DEFINITION = re.compile(r"^\s*([A-Za-z_][A-Za-z0-9_]*)\s*=\s*(?=/)")
_CASE_INSENSITIVE = re.compile(r"^\s*case_sensitive:\s*false\s*$", re.MULTILINE)


def closing_slash(rest: str) -> int:
    """Index of the ``/`` that closes the regex starting at ``rest[0]``.

    The first ``/`` that is neither escaped nor inside ``[...]``; failing
    that, the last one -- the same rule the grammar parsers use.
    """

    index, in_class = 1, False
    while index < len(rest):
        char = rest[index]
        if char == "\\":
            index += 2
            continue
        if char == "[":
            in_class = True
        elif char == "]":
            in_class = False
        elif char == "/" and not in_class:
            return index
        index += 1
    return rest.rfind("/")


def definitions(path: Path) -> Iterator[tuple[str, int, str, bool]]:
    """Yield (name, line, pattern, case_sensitive) for every regex in a file.

    This reads lines directly instead of importing a grammar parser: the
    Python parser rejects syntax that some grammars already use (position
    guards, newer transition actions), and a file the check cannot read is a
    file it cannot protect. The unit tests pin this reader against the parser
    on every file the parser accepts.
    """

    text = path.read_text(encoding="utf-8")
    case_sensitive = _CASE_INSENSITIVE.search(text) is None
    for number, line in enumerate(text.split("\n"), start=1):
        found = _DEFINITION.match(line)
        if found is None:
            continue
        rest = line[found.end() :]
        end = closing_slash(rest)
        if end > 0:
            yield found[1], number, rest[1:end], case_sensitive


#: Source files that look like a checked-in copy of a grammar.
_COPY_NAME = re.compile(
    r"(?:(?:_grammar|_Grammar|grammar_data|TokenGrammar)[^/]*"
    r"|[^/]*[Gg]rammar[^/]*|/grammar/[^/]*)"
    r"\.(?:py|rb|ts|tsx|js|ex|lua|pm|dart|swift|java|kt|cs)$"
)
_SKIPPED_PARTS = {"node_modules", "vendor", "_build", "deps", "target", "dist",
                  "build", ".build", ".dart_tool", "test", "tests"}  # fmt: skip
_LITERAL = re.compile(
    r"""`([^`\n]*)`|\br"((?:\\.|[^"\\\n])*)"|\br'((?:\\.|[^'\\\n])*)'"""
    r"""|"((?:\\.|[^"\\\n])*)"|'((?:\\.|[^'\\\n])*)'"""
)


def copied_patterns(path: Path) -> Iterator[tuple[int, str]]:
    """Yield (line, pattern) for regex-looking string literals in a source file."""

    for number, line in enumerate(path.read_text(encoding="utf-8").split("\n"), 1):
        for found in _LITERAL.finditer(line):
            group = found.lastindex or 0
            text = found[group]
            if group > 3:  # an ordinary literal: undo the source-level escaping
                text = re.sub(
                    r"\\(.)",
                    lambda m: m[1] if m[1] in "\\\"'$/" else m[0],
                    text,
                )
            # Only a repeat applied near a group or class can blow up.
            if re.search(r"[*+]|\{\d*,", text) and ("(" in text or "[" in text):
                yield number, text


def check_copies(
    packages_dir: Path, budget: float = BUDGET_SECONDS
) -> tuple[int, list[str]]:
    """Like :func:`check`, for the grammar copies checked into packages."""

    inputs = list(hostile_inputs())
    verdicts: dict[str, str | None] = {}
    findings: list[str] = []
    for path in sorted(packages_dir.rglob("*")):
        relative = path.relative_to(packages_dir).as_posix()
        if (
            _SKIPPED_PARTS.intersection(relative.split("/"))
            or not _COPY_NAME.search("/" + relative)
            or not path.is_file()
        ):
            continue
        for line, pattern in copied_patterns(path):
            if pattern not in verdicts:
                try:
                    compiled = compile_like_a_lexer(pattern, True)
                except (re.error, OverflowError):
                    continue  # not a regex after all
                verdicts[pattern] = slow_input(compiled, inputs, budget)
            culprit = verdicts[pattern]
            if culprit is not None:
                findings.append(
                    f"{relative}:{line}: exceeded {budget:g}s of CPU on "
                    f"{culprit[:40]!r}... ; pattern {pattern!r}"
                )
    return len(verdicts), findings


def check(
    grammar_dir: Path,
    budget: float = BUDGET_SECONDS,
    uncompilable: frozenset[tuple[str, str]] = UNCOMPILABLE,
) -> tuple[int, list[str]]:
    """Return (number of distinct patterns tested, list of findings)."""

    findings: list[str] = []
    verdicts: dict[tuple[str, bool], str | None] = {}
    seen_uncompilable: set[tuple[str, str]] = set()
    inputs = list(hostile_inputs())
    for path in sorted(grammar_dir.rglob("*.tokens")):
        relative = path.relative_to(grammar_dir).as_posix()
        for name, line, pattern, case_sensitive in definitions(path):
            where = f"{relative}:{line} {name}"
            key = (pattern, case_sensitive)
            if key not in verdicts:
                try:
                    compiled = compile_like_a_lexer(pattern, case_sensitive)
                except re.error as error:
                    if (relative, name) in uncompilable:
                        seen_uncompilable.add((relative, name))
                    else:
                        findings.append(f"{where}: does not compile: {error}")
                    continue
                verdicts[key] = slow_input(compiled, inputs, budget)
            culprit = verdicts[key]
            if culprit is not None:
                findings.append(
                    f"{where}: exceeded {budget:g}s of CPU on {culprit[:40]!r}... "
                    f"(length {len(culprit)}); pattern {pattern!r}"
                )
    for relative, name in sorted(uncompilable - seen_uncompilable):
        findings.append(f"{relative} {name}: stale UNCOMPILABLE entry; remove it")
    return len(verdicts), findings


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Detect ReDoS in .tokens files.")
    parser.add_argument("--grammar-dir", type=Path, default=REPO_ROOT / "code/grammars")
    parser.add_argument("--packages-dir", type=Path, default=REPO_ROOT / "code/packages")
    options = parser.parse_args(argv)
    if not hasattr(signal, "setitimer"):
        print("token_regex_redos: needs signal.setitimer (POSIX)", file=sys.stderr)
        return 2
    tested, findings = check(options.grammar_dir)
    if tested == 0:
        print("token_regex_redos: no patterns found", file=sys.stderr)
        return 2
    copies, stale = check_copies(options.packages_dir)
    if copies == 0:
        print("token_regex_redos: no shipped copies found", file=sys.stderr)
        return 2
    findings += stale
    for finding in findings:
        print(f"token_regex_redos: {finding}", file=sys.stderr)
    print(f"token_regex_redos: {tested} patterns, {copies} copied literals, {len(findings)} finding(s)")
    return 1 if findings else 0


if __name__ == "__main__":
    raise SystemExit(main())
