#!/usr/bin/env python3
"""Silent-skip policy gate (CI-S15 phase 1).

Why this exists
===============

A test that cannot fail is worse than no test: it reads as coverage.  The worst
version is a test that *meets a failure and quietly turns it into a pass*::

    match compile(&src) {
        Ok(()) => {}
        Err(e) if is_ge225_lowering_gap(&format!("{e}")) => {
            eprintln!("skipping: GE-225 lowering gap (expected)");
            return;                       // <-- green, forever
        }
        Err(e) => panic!("{e}"),
    }

``lang-aot``'s GE-225 smoke tests did exactly this (#4915).  When the BASIC
frontend began emitting ``const_f64`` the real path broke with an error whose
text was in the "expected gap" list, and CI stayed green for months.  See
``code/specs/CI-S15-no-silent-test-skips.md`` for the rules (R1-R4) and the
incidents; this script is the mechanical half of that spec.

What it does
============

``check`` scans every tracked source file for four *detectors*:

====  =========================================================================
D1    a test prints "skip..." and returns, where the skip is reached through an
      error produced by the code under test (``Err(..)`` arms, ``*_gap``
      helpers, ``known_bug`` data, "refused"/"unsupported"/"failed" messages)
D2    an error is *mapped* to a ``Skipped``-style outcome value, which a
      consumer then counts as success (``Err(e) if .. => Skipped(..)``)
D3    a data-driven ``known_bug: Some(..)`` entry that switches an assertion off
D4    an unreasoned disable marker: bare ``#[ignore]``, committed
      ``.skip(``/``xit``/``it.only``, unconditional ``t.Skip()``,
      ``@pytest.mark.skip`` with no ``reason=``
====  =========================================================================

Every finding has a *key*::

    <repo-relative path>::<enclosing fn>::<detector>::<sha1 of the statement>

The key deliberately contains no line number, so unrelated edits above a
finding do not churn it, and the hash is over the whitespace-normalised
statement, so reformatting does not either.  Two identical statements in one
function get ``#2``, ``#3`` suffixes in source order.

The allowlist (``code/specs/data/silent-skips/allowlist.json``) is a *ratchet*
that follows the repository convention of
``third_party_dependency_policy.py`` and ``audit_build_windows.py``:

* a finding whose key is not listed fails (new silent skips are rejected);
* a listed key that is no longer found fails (stale entries must be deleted in
  the change that fixes the site, so a fixed skip cannot quietly come back);
* each entry carries a ``reason`` and a ``category``; per-category caps in the
  file may only go down;
* with ``--base-ref REF`` the allowlist is also compared with the one at
  ``REF``: any new entry, or a raised cap, fails.  That is what stops a PR from
  "fixing" the first rule by adding to the second.

What it does NOT do (honest limits; see the spec's phase table)
===============================================================

* It is a lexical scanner, not a type-aware analysis.  It looks for the
  *shapes* above in Rust, Python, Go and TypeScript/JavaScript.  A skip written
  in another shape, or in another language (Ruby, Java, Kotlin, Swift, Dart,
  Lua, Perl, Haskell), is not seen.  Not seen is not the same as clean.
* Missing-tool skips (``node not on PATH; skipping``) are deliberately NOT
  failures here: they are legitimate on a laptop.  Whether a CI lane that is
  supposed to have the tool really ran the test is rule R3, phase 2 (D5, a
  per-file count ratchet plus lane floors).  Until then those are unchecked.
* Platform skips (symlinks, root, Windows, filesystems) are excluded by keyword.

Usage::

    python3 code/scripts/silent_skip_policy.py check [--base-ref origin/main]
    python3 code/scripts/silent_skip_policy.py inventory   # JSON of findings

Standard library only.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import stat
import subprocess
import sys
from collections import Counter
from dataclasses import dataclass
from pathlib import Path

DEFAULT_ALLOWLIST = Path("code/specs/data/silent-skips/allowlist.json")
SCHEMA_VERSION = 1

# Entry categories.  An entry must say *why* it is tolerated:
#
#   intrinsic-platform       the skip is about the host, not about the code under
#                            test (no symlinks, not root).  Prefer the keyword
#                            exclusions below so these need no entry at all.
#   missing-tool-with-floor  a tool is absent on some hosts AND a CI lane that
#                            has the tool asserts it ran (phase 2: unused today).
#   tracked-follow-up        a real gap or bug with a plan; the entry names the
#                            issue or PR that removes it.
CATEGORIES = ("intrinsic-platform", "missing-tool-with-floor", "tracked-follow-up")
DETECTORS = ("D1", "D2", "D3", "D4")

# Files that quote the patterns on purpose (this gate's own code and tests).
EXCLUDED_PATHS = frozenset(
    {
        "code/scripts/silent_skip_policy.py",
        "code/scripts/tests/test_silent_skip_policy.py",
    }
)

SCANNED_SUFFIXES = (".rs", ".py", ".go", ".ts", ".tsx", ".js", ".mjs")


class PolicyError(Exception):
    """A problem with the gate's own inputs (bad allowlist, bad ref)."""


# ---------------------------------------------------------------------------
# Vocabulary.  Three regexes decide what a "skip" message is *about*.
# ---------------------------------------------------------------------------

# The host is the reason, not the code under test.  Such skips are legitimate.
PLATFORM_RE = re.compile(
    r"windows|win32|darwin|macos|symlink|symbolic link|hard ?link|\bfifo\b|"
    r"\broot\b|chmod|chown|permission|privilege|platform|\bunix\b|posix|"
    r"case-insens|filesystem|not a git checkout|locale|\bmetal\b|direct2d|"
    r"cfg\(|\bsparse\b|ancestors|mode-000|\bon (this |the )?host\b|user\.Current|"
    r"current user|home directory|\bCGO\b|file ?system|no module context",
    re.IGNORECASE,
)

# A tool or artifact is absent.  Legitimate on a laptop; phase 2 (D5) asks CI
# lanes that should have the tool to prove it ran.
MISSING_TOOL_RE = re.compile(
    r"not (on |in )?(the )?(path|found|installed|available|present|runnable|built)|"
    r"unavailable|absent|missing|vanished|"
    r"\bno (usable )?(c )?(linker|compiler|toolchain|interpreter|\w+ (binary|executable))\b|"
    r"could not (launch|spawn|start)|cannot (launch|spawn|start)|"
    r"binary not present|not installed",
    re.IGNORECASE,
)

# The message talks about the code under test misbehaving.
ERROR_WORDS_RE = re.compile(
    r"lowering gap|known.?bug|refus|does not yet|not yet (accept|support|implement)|"
    r"unsupported|failed|failure|not hit|\bgap\b|disagree|mismatch",
    re.IGNORECASE,
)

# The skip sits inside an error-handling construct (looked up in nearby lines).
ERROR_CONTEXT_RE = re.compile(
    r"\bErr\(|\.is_err\(\)|\bif let Err\b|_gap\(|known_bug|RunOutcome::Failed|"
    r"\bUnsupported\w*"
)


# ---------------------------------------------------------------------------
# Small text utilities
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class Finding:
    """One flagged statement.  ``line`` is for humans only; it is not in the key."""

    path: str
    enclosing: str
    detector: str
    digest: str
    line: int
    text: str
    ordinal: int = 1

    @property
    def key(self) -> str:
        base = f"{self.path}::{self.enclosing}::{self.detector}::{self.digest}"
        return base if self.ordinal == 1 else f"{base}#{self.ordinal}"


def normalise(statement: str) -> str:
    """Collapse whitespace so reformatting does not change a finding's key."""

    text = re.sub(r"\s+", " ", statement).strip()
    # Reflowing a call across lines must not change the key: drop the space
    # after an opener / before a closer and a trailing comma before a closer.
    text = re.sub(r"([(\[{]) ", r"\1", text)
    text = re.sub(r",? ?([)\]}])", r"\1", text)
    return text


def digest_of(statement: str) -> str:
    return hashlib.sha1(normalise(statement).encode("utf-8")).hexdigest()[:12]


def balanced_end(text: str, open_index: int) -> int:
    """Index just past the bracket matching ``text[open_index]``.

    Understands ``"..."`` string literals (with backslash escapes) and simple
    character literals so a ``)`` inside a message does not end the statement.
    Returns ``len(text)`` if the bracket is never closed.
    """

    pairs = {"(": ")", "[": "]", "{": "}"}
    stack = [pairs[text[open_index]]]
    i = open_index + 1
    n = len(text)
    while i < n and stack:
        c = text[i]
        if c == '"':
            i += 1
            while i < n and text[i] != '"':
                i += 2 if text[i] == "\\" else 1
        elif c == "'":
            # `'x'` or `'\n'` is a char literal; anything else is a lifetime.
            if i + 2 < n and text[i + 2] == "'":
                i += 2
            elif i + 1 < n and text[i + 1] == "\\":
                close = text.find("'", i + 2)
                i = close if close != -1 else i
        elif c in pairs:
            stack.append(pairs[c])
        elif c == stack[-1]:
            stack.pop()
        i += 1
    return i


class Source:
    """A file's text plus line arithmetic."""

    def __init__(self, path: str, text: str) -> None:
        self.path = path
        self.text = text
        self.lines = text.split("\n")
        self.starts = [0]
        for line in self.lines[:-1]:
            self.starts.append(self.starts[-1] + len(line) + 1)

    def line_of(self, offset: int) -> int:
        """1-based line number containing ``offset``."""

        lo, hi = 0, len(self.starts) - 1
        while lo < hi:
            mid = (lo + hi + 1) // 2
            if self.starts[mid] <= offset:
                lo = mid
            else:
                hi = mid - 1
        return lo + 1

    def before(self, line: int, count: int) -> str:
        """The ``count`` lines before 1-based ``line``, as one string."""

        return "\n".join(self.lines[max(0, line - 1 - count) : line - 1])

    def is_comment_line(self, line: int, marker: str) -> bool:
        return self.lines[line - 1].lstrip().startswith(marker)


def enclosing_item(source: Source, line: int, pattern: re.Pattern[str]) -> str:
    """Name of the nearest item declared at or above ``line`` (or ``<module>``)."""

    for index in range(line - 1, -1, -1):
        match = pattern.search(source.lines[index])
        if match:
            return match.group(1)
    return "<module>"


RUST_ITEM_RE = re.compile(r"\b(?:fn|const|static)\s+(\w+)")
PY_ITEM_RE = re.compile(r"^\s*(?:async\s+)?def\s+(\w+)|^\s*class\s+(\w+)")
GO_ITEM_RE = re.compile(r"^func\s+(?:\([^)]*\)\s*)?(\w+)")
JS_ITEM_RE = re.compile(r"""\b(?:it|test|describe|specify)(?:\.\w+)?\(\s*['"`]([^'"`]+)""")


def py_enclosing(source: Source, line: int) -> str:
    for index in range(line - 1, -1, -1):
        match = PY_ITEM_RE.search(source.lines[index])
        if match:
            return match.group(1) or match.group(2)
    return "<module>"


def is_test_file(path: str, text: str) -> bool:
    """Rust test code lives under ``tests/`` or in ``#[cfg(test)]``/``#[test]``."""

    return "/tests/" in f"/{path}" or "#[test]" in text or "#[cfg(test)]" in text


# ---------------------------------------------------------------------------
# Rust detectors
# ---------------------------------------------------------------------------

PRINT_RE = re.compile(r"\b(?:e?println|e?print)!\s*\(")
ACTION_RE = re.compile(r"^\s*(?:return\b|continue\b|break\b)")


def _code_lines_after(source: Source, offset: int, count: int) -> list[str]:
    """The next ``count`` non-blank, non-comment lines after ``offset``."""

    rest = source.text[offset:].split("\n")[1:]
    out: list[str] = []
    for line in rest:
        stripped = line.strip()
        if stripped and not stripped.startswith("//"):
            out.append(line)
            if len(out) == count:
                break
    return out


def _is_arm_or_branch_body(source: Source, line: int, statement: str) -> bool:
    """True if the print is the body of a match arm / ``if`` branch.

    A summary line at the end of a test ("3 cells skipped") is not a skip
    decision; a print that *is* the arm of a ``match`` or the first statement of
    a block opened by ``=> {`` / ``{`` is.
    """

    first = source.lines[line - 1]
    if "=>" in first.split("println!")[0] or "=>" in first.split("print!")[0]:
        return True
    index = line - 2
    while index >= 0 and (
        not source.lines[index].strip() or source.lines[index].lstrip().startswith("//")
    ):
        index -= 1
    return index >= 0 and source.lines[index].rstrip().endswith(("=> {", "=>", "{"))


GAP_HELPER_RE = re.compile(r"^\s*(?:pub\s+)?fn\s+(is_\w*(?:gap|unsupported|expected_error)\w*)\s*\(")


def rust_d1(source: Source) -> list[Finding]:
    """D1: skip-print on an error path, followed by return/continue (or an arm).

    Also flags the *helper* that makes the excuse reusable: a test-file function
    named ``is_*_gap`` / ``is_*_unsupported`` classifies errors by category, so
    every new bug in the category becomes an "expected gap" (the #4915 shape).
    Callers that assert on it without printing are invisible to the print
    detector, which is why the definition itself is a finding.
    """

    if not is_test_file(source.path, source.text):
        return []
    found: list[Finding] = []
    for index, raw in enumerate(source.lines):
        helper = GAP_HELPER_RE.match(raw)
        # A classifier of *error text* takes the message; `fn is_gap(&self)` on a
        # catalogue row is data, not an excuse.
        if (
            helper
            and re.search(r"\b(msg|message|err|error|e)\s*:", raw)
            and not source.is_comment_line(index + 1, "//")
        ):
            found.append(
                Finding(
                    source.path,
                    helper.group(1),
                    "D1",
                    digest_of(raw),
                    index + 1,
                    normalise(raw)[:160],
                )
            )
    for match in PRINT_RE.finditer(source.text):
        open_index = match.end() - 1
        end = balanced_end(source.text, open_index)
        statement = source.text[match.start() : end]
        if "skip" not in statement.lower():
            continue
        line = source.line_of(match.start())
        if source.is_comment_line(line, "//"):
            continue
        if PLATFORM_RE.search(statement) or MISSING_TOOL_RE.search(statement):
            continue
        context = source.before(line, 12)
        # Look back through comments too: a `// expected gap` above the print
        # is part of the excuse being made.
        errorish = bool(ERROR_WORDS_RE.search(statement)) or bool(
            ERROR_CONTEXT_RE.search(context)
        )
        if not errorish:
            continue
        follows = _code_lines_after(source, end, 4)
        acts = any(ACTION_RE.match(item) for item in follows[:3])
        if not (acts or _is_arm_or_branch_body(source, line, statement)):
            continue
        found.append(
            Finding(
                source.path,
                enclosing_item(source, line, RUST_ITEM_RE),
                "D1",
                digest_of(statement),
                line,
                normalise(statement)[:160],
            )
        )
    return found


SKIPPED_CTOR_RE = re.compile(r"\b(\w+::)?(Skipped|Skip|Skipping)\s*\(")


def rust_d2(source: Source) -> list[Finding]:
    """D2: an error is *mapped* to a Skipped-style value (not a pattern, not a type)."""

    if "Skipped(" not in source.text and "Skip(" not in source.text:
        return []
    found: list[Finding] = []
    for match in SKIPPED_CTOR_RE.finditer(source.text):
        open_index = match.end() - 1
        end = balanced_end(source.text, open_index)
        statement = source.text[match.start() : end]
        line = source.line_of(match.start())
        if source.is_comment_line(line, "//"):
            continue
        tail = source.text[end : end + 12].lstrip()
        if tail.startswith(("=>", "|", "if ")):  # a pattern, not a construction
            continue
        before_on_line = source.lines[line - 1][: match.start() - source.starts[line - 1]]
        if before_on_line.strip() == "" and tail.startswith(","):  # enum variant
            continue
        if PLATFORM_RE.search(statement) or MISSING_TOOL_RE.search(statement):
            continue
        # Only a skip reached *through an error*: an `Err(..)` arm just above.
        context = source.before(line, 10) + "\n" + source.lines[line - 1]
        if not re.search(r"\bErr\(", context):
            continue
        # The error must flow into the skip (`e.message`, `{e}`) or the message
        # must blame the code under test; a plain harness-level `Skip("not
        # implemented")` next to an unrelated `Err(_)` is not an error mapping.
        flows = re.search(r"\b(e|err|error)\b(\.\w+|[:}])|\{e|\bSkipped\((e|err)\)", statement)
        if not (flows or ERROR_WORDS_RE.search(statement)):
            continue
        if re.search(r"linker|toolchain|MISSING", source.before(line, 3), re.IGNORECASE) or (
            MISSING_TOOL_RE.search(source.before(line, 3))
        ):
            continue
        found.append(
            Finding(
                source.path,
                enclosing_item(source, line, RUST_ITEM_RE),
                "D2",
                digest_of(statement),
                line,
                normalise(statement)[:160],
            )
        )
    return found


KNOWN_BUG_RE = re.compile(r"\bknown_bug\s*:\s*Some\s*\(")
CASE_NAME_RE = re.compile(r"""\bname\s*:\s*"([^"]*)\"""")


def rust_d3(source: Source) -> list[Finding]:
    """D3: ``known_bug: Some(reason)`` switches an assertion off for one case."""

    if "known_bug" not in source.text:
        return []
    found: list[Finding] = []
    for match in KNOWN_BUG_RE.finditer(source.text):
        line = source.line_of(match.start())
        if source.is_comment_line(line, "//"):
            continue
        end = balanced_end(source.text, match.end() - 1)
        statement = source.text[match.start() : end]
        # The case name makes the key readable and stable; the reason text is
        # in the hash so editing the excuse is a visible change.
        name = ""
        for back in range(line - 2, max(-1, line - 10), -1):
            hit = CASE_NAME_RE.search(source.lines[back])
            if hit:
                name = hit.group(1)
                break
        enclosing = name or enclosing_item(source, line, RUST_ITEM_RE)
        found.append(
            Finding(
                source.path,
                enclosing,
                "D3",
                digest_of(statement),
                line,
                normalise(statement)[:160],
            )
        )
    return found


IGNORE_RE = re.compile(r"^\s*#\[ignore(?:\s*=\s*(\"[^\"]*\"))?\s*\]")


def rust_d4(source: Source) -> list[Finding]:
    """D4: ``#[ignore]`` with no (or an empty) reason string."""

    if "#[ignore" not in source.text:
        return []
    found: list[Finding] = []
    for index, raw in enumerate(source.lines):
        match = IGNORE_RE.match(raw)
        if not match:
            continue
        reason = match.group(1)
        if reason is not None and reason.strip('"').strip():
            continue
        following = ""
        name = "<module>"
        for later in source.lines[index + 1 : index + 8]:
            hit = re.search(r"\bfn\s+(\w+)", later)
            if hit:
                name = hit.group(1)
                following = hit.group(0)
                break
        found.append(
            Finding(
                source.path,
                name,
                "D4",
                digest_of(f"#[ignore] {following}"),
                index + 1,
                raw.strip()[:160],
            )
        )
    return found


# ---------------------------------------------------------------------------
# Python detectors
# ---------------------------------------------------------------------------

PY_SKIP_CALL_RE = re.compile(r"\b(?:pytest\.skip|self\.skipTest|unittest\.SkipTest|raise SkipTest)\b")
# Handlers that are the "optional dependency / host feature" idiom, not an error
# produced by the code under test.
PY_BENIGN_EXCEPT_RE = re.compile(
    r"ImportError|ModuleNotFoundError|FileNotFoundError|NotImplementedError|"
    r"OSError|PermissionError|AttributeError"
)


def py_d1(source: Source) -> list[Finding]:
    """D1: a skip inside an ``except`` handler whose error is the code's own."""

    if not PY_SKIP_CALL_RE.search(source.text):
        return []
    found: list[Finding] = []
    lines = source.lines
    for index, raw in enumerate(lines):
        header = re.match(r"^(\s*)except\b([^:]*):\s*(.*)$", raw)
        if not header:
            continue
        indent = len(header.group(1))
        if PY_BENIGN_EXCEPT_RE.search(header.group(2)):
            continue
        body = [header.group(3)]
        for later in lines[index + 1 :]:
            if later.strip() and len(later) - len(later.lstrip()) <= indent:
                break
            body.append(later)
        for offset, line_text in enumerate(body):
            if not PY_SKIP_CALL_RE.search(line_text) or line_text.lstrip().startswith("#"):
                continue
            statement = line_text.strip()
            if PLATFORM_RE.search(statement) or MISSING_TOOL_RE.search(statement):
                continue
            number = index + 1 + offset
            found.append(
                Finding(
                    source.path,
                    py_enclosing(source, number),
                    "D1",
                    digest_of(statement),
                    number,
                    statement[:160],
                )
            )
    return found


def top_level_args(call: str) -> list[str]:
    """Split ``name(a, b=(1, 2), "c")`` into its top-level arguments."""

    inner = call[call.find("(") + 1 : call.rfind(")")]
    args: list[str] = []
    depth = 0
    current = ""
    quote = ""
    for char in inner:
        if quote:
            current += char
            if char == quote:
                quote = ""
        elif char in "\"'":
            quote = char
            current += char
        elif char in "([{":
            depth += 1
            current += char
        elif char in ")]}":
            depth -= 1
            current += char
        elif char == "," and depth == 0:
            args.append(current.strip())
            current = ""
        else:
            current += char
    if current.strip():
        args.append(current.strip())
    return args


PY_DISABLE_RE = re.compile(
    r"^\s*(?:@\s*)?(?P<name>pytest\.mark\.skipif|pytest\.mark\.skip|"
    r"unittest\.skipIf|unittest\.skipUnless|unittest\.skip|"
    r"pytest\.skip|self\.skipTest)\b"
)


def py_decorated_name(source: Source, line: int) -> str:
    """Name of the function a decorator on ``line`` applies to (else enclosing)."""

    if source.lines[line - 1].lstrip().startswith("@"):
        for later in source.lines[line:]:
            match = PY_ITEM_RE.search(later)
            if match:
                return match.group(1) or match.group(2)
            if later.strip() and not later.lstrip().startswith(("@", "#", ")", '"', "'")):
                break
    return py_enclosing(source, line)


def py_d4(source: Source) -> list[Finding]:
    """D4: a skip/skipif marker or call that carries no reason string (R4)."""

    if "skip" not in source.text.lower():
        return []
    found: list[Finding] = []
    for index, raw in enumerate(source.lines):
        match = PY_DISABLE_RE.match(raw)
        if not match or raw.lstrip().startswith("#"):
            continue
        name = match.group("name")
        start = source.starts[index]
        paren = source.text.find("(", start)
        line_end = source.text.find("\n", start)
        has_call = paren != -1 and (line_end == -1 or paren < line_end or raw.rstrip().endswith("("))
        if has_call and paren >= match.end() - 1:
            statement = source.text[start : balanced_end(source.text, paren)].strip()
            args = top_level_args(statement)
        else:
            statement = raw.strip()
            args = []
        has_keyword_reason = any(a.startswith("reason") for a in args)
        if name == "pytest.mark.skipif":
            missing = not has_keyword_reason
        elif name == "unittest.skipIf" or name == "unittest.skipUnless":
            missing = len(args) < 2 or not args[1].strip("rbfu")[:1] in "\"'"
        elif name == "unittest.skip":
            missing = not args or args[0].strip("rbfu")[:1] not in ("\"", "'")
        else:  # pytest.mark.skip, pytest.skip, self.skipTest
            missing = not args or (args[0].startswith("reason") and not has_keyword_reason)
            missing = not (args and (has_keyword_reason or args[0][:1] in "\"'frbu"))
        if not missing:
            continue
        found.append(
            Finding(
                source.path,
                py_decorated_name(source, index + 1),
                "D4",
                digest_of(statement),
                index + 1,
                normalise(statement)[:160],
            )
        )
    return found


# ---------------------------------------------------------------------------
# Go detectors
# ---------------------------------------------------------------------------


def go_d1(source: Source) -> list[Finding]:
    """D1: ``if err != nil { t.Skip(...) }`` where the error is the code's own."""

    if "t.Skip" not in source.text:
        return []
    found: list[Finding] = []
    for index, raw in enumerate(source.lines):
        if not re.match(r"^\s*t\.Skip(?:f|Now)?\(", raw):
            continue
        guard = "\n".join(source.lines[max(0, index - 2) : index])
        if not re.search(r"\bif\b[^\n]*\berr\s*!=\s*nil\b", guard):
            continue
        start = source.starts[index]
        paren = source.text.find("(", start)
        statement = source.text[start : balanced_end(source.text, paren)].strip()
        if PLATFORM_RE.search(statement) or MISSING_TOOL_RE.search(statement):
            continue
        # A bare `t.Skip(err)` or a setup message ("cannot create ...") is a host
        # problem far more often than a code-under-test one; only messages that
        # *blame the code under test* are flagged.
        if not ERROR_WORDS_RE.search(statement):
            continue
        found.append(
            Finding(
                source.path,
                enclosing_item(source, index + 1, GO_ITEM_RE),
                "D1",
                digest_of(statement),
                index + 1,
                normalise(statement)[:160],
            )
        )
    return found


def go_d4(source: Source) -> list[Finding]:
    """D4: ``t.Skip()`` as an unconditional first-level statement of a test.

    One tab of indentation means "directly in the function body": the test is
    disabled for everyone.  Deeper indentation is a guarded skip (platform,
    fuzz-input filter) and is out of scope for D4.
    """

    if not source.path.endswith("_test.go") or "t.Skip" not in source.text:
        return []
    found: list[Finding] = []
    for index, raw in enumerate(source.lines):
        if not re.match(r"^\tt\.Skip(?:f|Now)?\(", raw):
            continue
        name = enclosing_item(source, index + 1, GO_ITEM_RE)
        if not name.startswith("Test"):
            continue
        # Unconditional means nothing but comments between `func Test...{` and
        # the skip; a trailing "no fixture found" skip after a loop is a guard.
        back = index - 1
        while back >= 0 and (
            not source.lines[back].strip() or source.lines[back].lstrip().startswith("//")
        ):
            back -= 1
        if back < 0 or not re.match(r"^func\s", source.lines[back]):
            continue
        found.append(
            Finding(
                source.path,
                name,
                "D4",
                digest_of(raw),
                index + 1,
                raw.strip()[:160],
            )
        )
    return found


# ---------------------------------------------------------------------------
# TypeScript / JavaScript detectors
# ---------------------------------------------------------------------------

JS_DISABLE_RE = re.compile(
    r"(?<![\w.$])(?:(?:it|test|describe|specify)\.(?:skip|only)|"
    r"(?:xit|xdescribe|xtest))\s*\("
)


def js_d4(source: Source) -> list[Finding]:
    """D4: a committed ``.skip(``/``.only(``/``xit(``: the test is off or hogs the run."""

    if not re.search(r"\.(skip|only)\b|\bx(it|describe|test)\b", source.text):
        return []
    found: list[Finding] = []
    for index, raw in enumerate(source.lines):
        stripped = raw.lstrip()
        if stripped.startswith(("//", "*", "/*")):
            continue
        match = JS_DISABLE_RE.search(raw)
        if not match:
            continue
        statement = raw.strip()
        found.append(
            Finding(
                source.path,
                enclosing_item(source, index + 1, JS_ITEM_RE),
                "D4",
                digest_of(statement),
                index + 1,
                statement[:160],
            )
        )
    return found


# ---------------------------------------------------------------------------
# Driver
# ---------------------------------------------------------------------------

DETECTORS_BY_SUFFIX = {
    ".rs": (rust_d1, rust_d2, rust_d3, rust_d4),
    ".py": (py_d1, py_d4),
    ".go": (go_d1, go_d4),
    ".ts": (js_d4,),
    ".tsx": (js_d4,),
    ".js": (js_d4,),
    ".mjs": (js_d4,),
}


def scan_text(path: str, text: str) -> list[Finding]:
    """Run every detector that applies to ``path`` over ``text``."""

    if path in EXCLUDED_PATHS:
        return []
    suffix = os.path.splitext(path)[1]
    detectors = DETECTORS_BY_SUFFIX.get(suffix, ())
    if not detectors:
        return []
    source = Source(path, text)
    results: list[Finding] = []
    for detector in detectors:
        results.extend(detector(source))
    return number_duplicates(results)


def number_duplicates(findings: list[Finding]) -> list[Finding]:
    """Give identical keys ``#2``, ``#3`` ordinals, in source order."""

    seen: Counter[str] = Counter()
    out: list[Finding] = []
    for finding in sorted(findings, key=lambda f: (f.line, f.detector, f.digest)):
        base = Finding(
            finding.path, finding.enclosing, finding.detector, finding.digest,
            finding.line, finding.text,
        )
        seen[base.key] += 1
        out.append(
            Finding(
                base.path, base.enclosing, base.detector, base.digest,
                base.line, base.text, seen[base.key],
            )
        )
    return out


def tracked_files(root: Path) -> list[str]:
    """Repo-relative paths of tracked files; falls back to a walk outside git."""

    try:
        result = subprocess.run(
            ["git", "ls-files", "-z"],
            cwd=root, check=True, capture_output=True,
        )
        names = [n for n in result.stdout.decode("utf-8", "replace").split("\0") if n]
    except (OSError, subprocess.CalledProcessError):
        names = []
        for directory, dirnames, filenames in os.walk(root):
            dirnames[:] = [d for d in dirnames if d not in {".git", "target", "node_modules"}]
            for filename in filenames:
                names.append(
                    Path(directory, filename).relative_to(root).as_posix()
                )
    return sorted(names)


# The largest scanned source on main is under 5 MiB (generated Rust tables).
# Anything far beyond that is refused rather than read: the scan runs on
# pull-request content, and an unbounded read is a denial-of-service lever.
MAX_SCANNED_BYTES = 16 * 1024 * 1024


def scan_tree(root: Path) -> list[Finding]:
    """Scan every tracked source file under ``root``.

    A file this policy cannot read safely is an error, never a skip -- a
    silent-skip gate that silently skipped files would be its own bug:

        tracked entry is ...           result
        a regular file <= 16 MiB       scanned
        a regular file  > 16 MiB       PolicyError (refuse, do not read)
        a symlink, FIFO, device ...    PolicyError (could point anywhere)
        missing from the work tree     ignored (deleted but still indexed)
    """

    findings: list[Finding] = []
    for name in tracked_files(root):
        if not name.endswith(SCANNED_SUFFIXES) or name in EXCLUDED_PATHS:
            continue
        path = root / name
        try:
            info = path.lstat()
        except OSError:
            continue  # deleted in the working tree but still indexed
        if not stat.S_ISREG(info.st_mode):
            raise PolicyError(f"{name}: scanned source is not a regular file (symlink or special file)")
        if info.st_size > MAX_SCANNED_BYTES:
            raise PolicyError(f"{name}: {info.st_size} bytes exceeds the {MAX_SCANNED_BYTES}-byte scan limit")
        with path.open("rb") as handle:
            data = handle.read(MAX_SCANNED_BYTES + 1)
        if len(data) > MAX_SCANNED_BYTES:
            raise PolicyError(f"{name}: grew past the scan limit while being read")
        findings.extend(scan_text(name, data.decode("utf-8", errors="replace")))
    return findings


# ---------------------------------------------------------------------------
# Allowlist
# ---------------------------------------------------------------------------


def unique_json_object(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result: dict[str, object] = {}
    for key, value in pairs:
        if key in result:
            raise PolicyError(f"duplicate JSON key {key!r}")
        result[key] = value
    return result


KEY_RE = re.compile(r"^[^:]+::[^:]*::D[1-4]::[0-9a-f]{12}(#[0-9]+)?$")


@dataclass(frozen=True)
class Allowlist:
    caps: dict[str, int]
    entries: dict[str, dict[str, str]]


def validate_allowlist(document: object, label: str) -> Allowlist:
    """Check structure; every entry needs a category and a real reason."""

    if not isinstance(document, dict) or document.get("schema") != SCHEMA_VERSION:
        raise PolicyError(f"{label}: expected an object with schema {SCHEMA_VERSION}")
    caps = document.get("category_caps")
    entries = document.get("entries")
    if not isinstance(caps, dict) or set(caps) != set(CATEGORIES):
        raise PolicyError(f"{label}: category_caps must define exactly {list(CATEGORIES)}")
    if not all(isinstance(v, int) and v >= 0 for v in caps.values()):
        raise PolicyError(f"{label}: category caps must be non-negative integers")
    if not isinstance(entries, list):
        raise PolicyError(f"{label}: entries must be a list")
    by_key: dict[str, dict[str, str]] = {}
    for position, entry in enumerate(entries):
        where = f"{label}: entries[{position}]"
        if not isinstance(entry, dict):
            raise PolicyError(f"{where} must be an object")
        extra = set(entry) - {"key", "category", "reason", "reference"}
        if extra:
            raise PolicyError(f"{where} has unknown fields {sorted(extra)}")
        key = entry.get("key")
        if not isinstance(key, str) or not KEY_RE.match(key):
            raise PolicyError(f"{where} has a malformed key {key!r}")
        if key in by_key:
            raise PolicyError(f"{where} repeats key {key}")
        if entry.get("category") not in CATEGORIES:
            raise PolicyError(f"{where} category must be one of {list(CATEGORIES)}")
        reason = entry.get("reason")
        if not isinstance(reason, str) or len(reason.strip()) < 20:
            raise PolicyError(f"{where} needs a reason of at least 20 characters")
        if entry["category"] == "tracked-follow-up" and not entry.get("reference"):
            raise PolicyError(
                f"{where}: a tracked-follow-up entry must name the issue/PR in `reference`"
            )
        by_key[key] = {k: str(v) for k, v in entry.items()}
    return Allowlist({k: int(v) for k, v in caps.items()}, by_key)


def load_allowlist(path: Path) -> Allowlist:
    try:
        document = json.loads(
            path.read_text(encoding="utf-8"), object_pairs_hook=unique_json_object
        )
    except (OSError, json.JSONDecodeError) as error:
        raise PolicyError(f"cannot read {path}: {error}") from error
    return validate_allowlist(document, str(path))


def load_base_allowlist(root: Path, ref: str, path: Path) -> Allowlist | None:
    """The allowlist at a trusted ref, or None if that ref predates the gate."""

    # A ref that starts with "-" would be parsed by git as an option.
    if not ref or ref.startswith("-"):
        raise PolicyError(f"invalid silent-skip base ref {ref!r}")
    revision = subprocess.run(
        ["git", "rev-parse", "--verify", f"{ref}^{{commit}}"],
        cwd=root, check=False, capture_output=True, text=True,
    )
    if revision.returncode != 0:
        raise PolicyError(f"cannot resolve silent-skip base ref {ref!r}")
    listing = subprocess.run(
        ["git", "ls-tree", "--name-only", ref, "--", path.as_posix()],
        cwd=root, check=True, capture_output=True, text=True,
    )
    if not listing.stdout.strip():
        return None
    shown = subprocess.run(
        ["git", "show", f"{ref}:{path.as_posix()}"],
        cwd=root, check=True, capture_output=True, text=True,
    )
    try:
        document = json.loads(shown.stdout, object_pairs_hook=unique_json_object)
    except json.JSONDecodeError as error:
        raise PolicyError(f"cannot read {ref}:{path}: {error}") from error
    return validate_allowlist(document, f"{ref}:{path}")


# ---------------------------------------------------------------------------
# The ratchet
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class Verdict:
    unlisted: list[Finding]
    stale: list[str]
    over_cap: list[str]
    growth: list[str]

    @property
    def ok(self) -> bool:
        return not (self.unlisted or self.stale or self.over_cap or self.growth)


def evaluate(
    findings: list[Finding], allow: Allowlist, base: Allowlist | None
) -> Verdict:
    """Compare findings with the allowlist, and the allowlist with its base."""

    found_keys = {f.key for f in findings}
    unlisted = [f for f in findings if f.key not in allow.entries]
    stale = sorted(set(allow.entries) - found_keys)
    counts = Counter(entry["category"] for entry in allow.entries.values())
    over_cap = [
        f"{category}: {counts[category]} entries but the cap is {cap}"
        for category, cap in sorted(allow.caps.items())
        if counts[category] > cap
    ]
    growth: list[str] = []
    if base is not None:
        growth += [f"new entry {key}" for key in sorted(set(allow.entries) - set(base.entries))]
        growth += [
            f"cap for {category} raised from {base.caps[category]} to {cap}"
            for category, cap in sorted(allow.caps.items())
            if cap > base.caps[category]
        ]
    return Verdict(unlisted, stale, over_cap, growth)


def render_failure(verdict: Verdict) -> str:
    out: list[str] = ["silent-skip policy failed (CI-S15)."]
    if verdict.unlisted:
        out.append(
            "\nNew silent skips (a test must not turn an error from the code "
            "under test into a pass or skip; see code/specs/CI-S15-no-silent-test-skips.md):"
        )
        for f in verdict.unlisted:
            out.append(f"  {f.path}:{f.line}  [{f.detector}]  {f.text}")
            out.append(f"      key: {f.key}")
        out.append(
            "Fix the test: assert the success output, or list the known gap in an "
            "expected-failure table that asserts the exact error and FAILS when the gap "
            "closes. Do not add to the allowlist to make this pass."
        )
    if verdict.stale:
        out.append("\nStale allowlist entries (the skip is gone; delete the entry):")
        out.extend(f"  {key}" for key in verdict.stale)
    if verdict.over_cap:
        out.append("\nCategory caps exceeded (caps may only go down):")
        out.extend(f"  {line}" for line in verdict.over_cap)
    if verdict.growth:
        out.append("\nAllowlist grew relative to the base ref (it may only shrink):")
        out.extend(f"  {line}" for line in verdict.growth)
    return "\n".join(out)


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = parser.add_subparsers(dest="command", required=True)
    for name in ("check", "inventory"):
        p = sub.add_parser(name)
        p.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[2])
        p.add_argument("--allowlist", type=Path)
        if name == "check":
            p.add_argument(
                "--base-ref",
                help="compare the allowlist with its content at this git ref",
            )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    root = args.root.resolve()
    findings = scan_tree(root)
    if args.command == "inventory":
        print(
            json.dumps(
                [
                    {"key": f.key, "line": f.line, "detector": f.detector, "text": f.text}
                    for f in findings
                ],
                indent=2,
            )
        )
        return 0
    allow_path = args.allowlist or root / DEFAULT_ALLOWLIST
    try:
        allow = load_allowlist(allow_path)
        base = None
        if args.base_ref:
            try:
                relative = allow_path.resolve().relative_to(root)
            except ValueError as error:
                raise PolicyError(
                    "the allowlist must be inside the repository when --base-ref is used"
                ) from error
            base = load_base_allowlist(root, args.base_ref, relative)
    except PolicyError as error:
        print(error, file=sys.stderr)
        return 1
    verdict = evaluate(findings, allow, base)
    if not verdict.ok:
        print(render_failure(verdict), file=sys.stderr)
        return 1
    by_detector = Counter(f.detector for f in findings)
    summary = ", ".join(f"{d}={by_detector[d]}" for d in DETECTORS)
    unfiled = sum(1 for e in allow.entries.values() if e.get("reference") == "unfiled")
    print(
        f"silent-skip policy ok: {len(allow.entries)} allowlisted findings "
        f"({summary}); {unfiled} have no tracking issue yet."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
