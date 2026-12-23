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

This is a detector, not a proof. It catches the exponential shapes its openers
and pumps can reach; it does not try to catch polynomial backtracking, which
is slow only for much longer inputs.

Usage
=====

    python3 code/scripts/token_regex_redos.py [--grammar-dir DIR]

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
    options = parser.parse_args(argv)
    if not hasattr(signal, "setitimer"):
        print("token_regex_redos: needs signal.setitimer (POSIX)", file=sys.stderr)
        return 2
    tested, findings = check(options.grammar_dir)
    if tested == 0:
        print("token_regex_redos: no patterns found", file=sys.stderr)
        return 2
    for finding in findings:
        print(f"token_regex_redos: {finding}", file=sys.stderr)
    print(f"token_regex_redos: {tested} patterns, {len(findings)} finding(s)")
    return 1 if findings else 0


if __name__ == "__main__":
    raise SystemExit(main())
