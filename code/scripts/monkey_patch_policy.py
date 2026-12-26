#!/usr/bin/env python3
"""No-monkey-patching policy gate (CI-S16 phase 1).

Why this exists
===============

Code must only change code it owns.  The incident that started this spec
(#21865) is the whole story in one line::

    Expectation.prototype.rejects = function (...) { ... }   // in fs-adapter's tests

The test needed a matcher test-bootstrap did not yet have, so it bolted one
onto test-bootstrap's class.  When test-bootstrap later shipped ``rejects`` as
a getter, the assignment threw and every TypeScript package importing that
test setup went red on main.  Every language here can do the same thing
(reopen ``String`` in Ruby, ``*Other::sub = sub {...}`` in Perl, ``os.environ``
writes in Python, ``set_var`` in Rust ...), and patching also defeats the
capability model of CLAUDE.md rules 16-19.  See
``code/specs/CI-S16-no-monkey-patching.md`` for rules R1-R6; this script is
the mechanical half of that spec.

What it does
============

``check`` scans every tracked file whose language has a detector and counts
findings per ``<repo-relative path>::<detector>``.  The detectors are::

    JS1 JS2 JS3   TypeScript / JavaScript   prototype, global, mocking APIs
    PY0 PY1       Python (ast)              module attribute writes / parse failure
    PY2 PY3       Python (lexical)          patch APIs / process-wide state
    RB1 RB2 RB3   Ruby                      core reopen / redefinition / ENV
    PL1 PL2       Perl                      glob and foreign-variable writes
    LU1           Lua                       stdlib and _G mutation
    GO1 GO2 GO3   Go                        linkname / package vars / process state
    RS1 JV1 CS1 SW1 DT1 EX1 HS1 CC1         one lexical detector each
    SH1           shell, workflows, BUILD, Makefiles ...  start-up code injection

The allowlist (``code/specs/data/monkey-patching/allowlist.json``) is an
*exact count ratchet*: each ``path::DETECTOR`` key lists how many findings the
file may have.  More fails (a new patch in an old file), fewer fails too (the
change that removes a patch lowers the entry in the same commit; at zero the
entry is deleted), and a listed key with no findings is stale.  With
``--base-ref REF`` the allowlist is compared with the one at ``REF`` and may
not grow (new key, higher count, raised cap, or an entry moved out of
``tracked-follow-up``).

Design: injected sources
========================

The scanner never touches the filesystem or git itself.  It is handed a
``Source`` -- two methods, ``paths()`` and ``read(path)`` -- and the detectors
are pure functions of ``(path, text, context)``::

    WorkingTree(root)        git ls-files -z + read from disk   (what CI uses)
    GitRevision(root, rev)   git ls-tree -r -z + one persistent
                             ``git cat-file --batch`` process   (--rev REV)

``--rev`` exists because a sparse checkout cannot see the whole repository,
and because it scans exactly the committed content.  Refs are validated with
``git rev-parse --verify --quiet --end-of-options REV^{commit}``, refused when
they start with ``-``, and always passed as single argv elements (no shell).

What it does NOT do (honest limits; see the spec)
=================================================

* Lexical outside Python: aliases (``const P = X.prototype; P.y = f``),
  computed members, ``Reflect.set``, multi-line call arguments, Perl
  string-built glob names, Ruby ``send`` with computed symbols and Go writes
  through pointers are not seen.  Not seen is not clean.
* String literals and docstrings are not stripped, so a banned-API table is a
  finding (allowlisted as ``pattern-data``).  Comments are scanned too: no line is skipped.
* Lines longer than 4000 characters are scanned in overlapping 4000-character
  windows (half-window steps), so no column is unscanned; a match wider than
  half a window could still be split.
* Files over 16 MiB, unreadable files and symlinks are XX0 findings.  Files with
  NUL bytes are scanned with the NULs replaced.  Submodules are not read.
* GO2 treats a name the test file itself redeclares (``name :=`` or an
  indented ``var name``) as shadowed and ignores it.
* JS2 ignores ``self.x =`` in a file that declares its own ``self`` variable.
* A per-file count cannot tell one patch from another.

Usage::

    python3 code/scripts/monkey_patch_policy.py check [--base-ref origin/main] [--rev REV]
    python3 code/scripts/monkey_patch_policy.py inventory [--rev REV]
    python3 code/scripts/monkey_patch_policy.py seed [--rev REV] > allowlist.json

Exit codes: 0 pass, 1 policy failure, 2 usage or internal error.

Standard library only.
"""

from __future__ import annotations

import argparse
import ast
import bisect
import hashlib
import json
import os
import re
import stat
import subprocess
import sys
import warnings
from collections import Counter, defaultdict
from collections.abc import Callable, Iterable
from dataclasses import dataclass, field
from pathlib import Path, PurePosixPath
from typing import Protocol

DEFAULT_ALLOWLIST = Path("code/specs/data/monkey-patching/allowlist.json")
SCHEMA_VERSION = 1

CATEGORIES = ("tracked-follow-up", "negative-control", "pattern-data", "host-boundary", "runner-realm")

# The one exempted file (CI-S16, "The runner-realm exception").  Its bytes are
# pinned, so editing it needs an edit here, in view of the same review.
REALM_PRELOAD_PATH = "code/packages/typescript/test-bootstrap/src/dom-preload.host.ts"
REALM_PRELOAD_SHA256 = "0de11a7a1ebfe80a7effcc5106504bf7d46ea8d74b15ab7d61f25a08662bb76f"
# The preload imports this file, so it runs in the same realm with the same
# authority, and is pinned the same way.
REALM_HELPER_PATH = "code/packages/typescript/test-bootstrap/src/dom-realm.ts"
REALM_HELPER_SHA256 = "c066887804a734a3015b7560e00917d2c9075586c9e75d3eb211027a7387b989"
REALM_KEY = f"{REALM_PRELOAD_PATH}::JS2"
REALM_STATEMENT = "Object.defineProperties(globalThis, realmDescriptors);"
# The one string that may name the preload: the CLI building its URL.
REALM_LOADER_PATH = "code/packages/typescript/test-bootstrap/bin/cli.mjs"
REALM_LOADER_LINE = 'const domPreload = new URL("../dist/dom-preload.host.js", import.meta.url).href;'
DETECTORS = (
    "JS1", "JS2", "JS3", "JS4", "PY0", "PY1", "PY2", "PY3", "RB1", "RB2", "RB3",
    "PL1", "PL2", "LU1", "GO1", "GO2", "GO3", "RS1", "JV1", "CS1", "SW1",
    "DT1", "EX1", "HS1", "CC1", "SH1", "XX0",
)
LANGUAGE_OF_DETECTOR = {
    "JS1": "typescript/javascript", "JS2": "typescript/javascript",
    "JS3": "typescript/javascript", "JS4": "typescript/javascript",
    "PY0": "python", "PY1": "python",
    "PY2": "python", "PY3": "python", "RB1": "ruby", "RB2": "ruby",
    "RB3": "ruby", "PL1": "perl", "PL2": "perl", "LU1": "lua", "GO1": "go",
    "GO2": "go", "GO3": "go", "RS1": "rust", "JV1": "java/kotlin",
    "CS1": "c#/f#", "SW1": "swift", "DT1": "dart", "EX1": "elixir/erlang",
    "HS1": "haskell/ocaml", "CC1": "c/c++", "SH1": "shell/build/workflow",
    "XX0": "unscanned (any language)",
}

# The gate quotes every shape on purpose, so its own files are skipped by
# exact path (and fixtures by prefix).
EXCLUDED_PATHS = frozenset(
    {
        "code/scripts/monkey_patch_policy.py",
        "code/scripts/tests/test_monkey_patch_policy.py",
    }
)
EXCLUDED_PREFIXES = ("code/scripts/tests/fixtures/monkey_patch/",)

# Tracked files are tracked code: vendored, generated and build-output trees
# are scanned like any other, and their findings are allowlisted.  Excluding a
# directory by name would let a patch hide in a directory called ``build/``.
# The per-line cap, not a size cap, bounds the cost of scanning a big file.
MAX_FILE_BYTES = 16 * 1024 * 1024
# ``ast.parse`` is not bounded by the line cap, so larger Python files are
# reported as PY0 (unanalysable) instead of being parsed.
PY_AST_MAX_BYTES = 2 * 1024 * 1024
MAX_LINE_CHARS = 4000
SNIPPET_CHARS = 140

REFERENCE_RE = re.compile(r"^(#\d+|PR #\d+|unfiled)$")
KEY_RE = re.compile(r"^(?P<path>\S.*)::(?P<detector>[A-Z]{2}[0-9])$")


class PolicyError(Exception):
    """The gate's inputs are wrong (bad allowlist); reported as exit 1."""


class UsageError(Exception):
    """Bad arguments or an unusable repository; reported as exit 2."""


# ---------------------------------------------------------------------------
# Findings
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class Finding:
    path: str
    detector: str
    line: int
    text: str

    @property
    def key(self) -> str:
        return f"{self.path}::{self.detector}"


@dataclass
class ScanContext:
    """Per-directory facts some detectors need (currently only GO2)."""

    go_package_vars: dict[str, frozenset[str]] = field(default_factory=dict)


@dataclass
class ScanResult:
    findings: list[Finding] = field(default_factory=list)
    scanned: int = 0
    skipped_large: list[str] = field(default_factory=list)  # each is also an XX0 finding
    nul_replaced: int = 0  # files that contained NUL bytes and were scanned anyway
    unreadable: int = 0  # each is also an XX0 finding
    empty_prefixes: list[str] = field(default_factory=list)  # --only prefixes matching no candidate file


@dataclass(frozen=True)
class Oversize:
    """Marker returned by ``Source.read`` for a file above MAX_FILE_BYTES."""

    size: int


# ---------------------------------------------------------------------------
# Sources: the only code that talks to the file system or to git
# ---------------------------------------------------------------------------


class Source(Protocol):
    def paths(self) -> list[str]: ...

    def read(self, path: str) -> bytes | Oversize | None:
        """Bytes of a regular file; ``Oversize`` if too big; None if unreadable."""
        ...


def _git(root: Path, *args: str, check: bool = True) -> subprocess.CompletedProcess[bytes]:
    return subprocess.run(["git", *args], cwd=root, check=check, capture_output=True)


def resolve_rev(root: Path, rev: str) -> str:
    """Resolve ``rev`` to a commit id, or raise UsageError.

    The ref is one argv element after ``--end-of-options`` so git can never
    read it as a flag; refs that begin with ``-`` are refused outright.
    """

    if not rev or rev.startswith("-") or "\0" in rev or "\n" in rev:
        raise UsageError(f"invalid revision {rev!r}")
    result = subprocess.run(
        ["git", "rev-parse", "--verify", "--quiet", "--end-of-options", f"{rev}^{{commit}}"],
        cwd=root, check=False, capture_output=True,
    )
    sha = result.stdout.decode("ascii", "replace").strip()
    if result.returncode != 0 or not re.fullmatch(r"[0-9a-f]{40,64}", sha):
        raise UsageError(f"cannot resolve revision {rev!r}")
    return sha


class WorkingTree:
    """Tracked files of the checkout in ``root``, read from disk."""

    def __init__(self, root: Path) -> None:
        self.root = root

    def paths(self) -> list[str]:
        # ``--stage`` prints ``<mode> <oid> <stage>\t<path>``; mode 160000 is a
        # submodule.  Names are decoded with surrogateescape so a name that is
        # not valid UTF-8 survives the round trip to ``open``.
        try:
            out = _git(self.root, "ls-files", "-z", "--stage").stdout
        except (OSError, subprocess.CalledProcessError) as error:
            raise UsageError(f"git ls-files failed in {self.root}: {error}") from error
        names: set[str] = set()
        for record in out.split(b"\0"):
            meta, _, name = record.partition(b"\t")
            if name and not meta.startswith(b"160000"):
                names.add(os.fsdecode(name))
        return sorted(names)

    def read(self, path: str) -> bytes | Oversize | None:
        full = self.root / path
        try:
            info = full.lstat()
            if not stat.S_ISREG(info.st_mode):
                return None
            if info.st_size > MAX_FILE_BYTES:
                return Oversize(info.st_size)
            with full.open("rb") as handle:
                data = handle.read(MAX_FILE_BYTES + 1)
        except OSError:
            return None
        return Oversize(len(data)) if len(data) > MAX_FILE_BYTES else data


class GitRevision:
    """Every file of one commit, read through a single ``git cat-file --batch``.

    The batch protocol: write one object name per line; git answers with a
    header ``<oid> SP <type> SP <size> LF``, then exactly ``size`` bytes of
    content, then one LF.  A name git cannot find is answered with
    ``<name> SP missing LF`` and no body.  We ask by object id (taken from
    ``git ls-tree -r -z``), so a path containing a newline cannot corrupt the
    line-based request stream.  Symlinks (mode 120000) are listed but ``read``
    returns None for them, exactly as ``WorkingTree`` does; submodules are not
    listed.  An object larger than MAX_FILE_BYTES is drained in bounded chunks
    and reported as ``Oversize``.
    """

    def __init__(self, root: Path, rev: str) -> None:
        self.root = root
        self.commit = resolve_rev(root, rev)
        self._entries: dict[str, str | None] | None = None
        self._proc: subprocess.Popen[bytes] | None = None

    def _load(self) -> dict[str, str | None]:
        if self._entries is None:
            try:
                out = _git(self.root, "ls-tree", "-r", "-z", "--full-tree", self.commit).stdout
            except (OSError, subprocess.CalledProcessError) as error:
                raise UsageError(f"git ls-tree failed: {error}") from error
            entries: dict[str, str | None] = {}
            for record in out.split(b"\0"):
                if not record:
                    continue
                meta, _, name = record.partition(b"\t")
                fields = meta.split(b" ")
                if len(fields) != 3 or fields[1] != b"blob":
                    continue  # submodule (a commit object)
                symlink = fields[0] == b"120000"
                entries[os.fsdecode(name)] = None if symlink else fields[2].decode("ascii")
            self._entries = entries
        return self._entries

    def paths(self) -> list[str]:
        return sorted(self._load())

    def _process(self) -> subprocess.Popen[bytes]:
        if self._proc is None:
            self._proc = subprocess.Popen(
                ["git", "cat-file", "--batch"], cwd=self.root,
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            )
        return self._proc

    def read(self, path: str) -> bytes | Oversize | None:
        oid = self._load().get(path)
        if oid is None:  # unknown path or symlink
            return None
        proc = self._process()
        assert proc.stdin is not None and proc.stdout is not None
        proc.stdin.write(oid.encode("ascii") + b"\n")
        proc.stdin.flush()
        header = proc.stdout.readline().rstrip(b"\n").split(b" ")
        if len(header) == 2 and header[1] == b"missing":
            return None
        if len(header) != 3 or not header[2].isdigit():
            raise UsageError(f"unexpected cat-file header {header!r}")
        size = int(header[2])
        if size > MAX_FILE_BYTES:
            _discard(proc.stdout, size + 1)  # the object and its trailing LF
            return Oversize(size)
        body = _read_exactly(proc.stdout, size)
        proc.stdout.read(1)  # the trailing LF after every object
        return body

    def close(self) -> None:
        if self._proc is not None:
            if self._proc.stdin:
                self._proc.stdin.close()
            self._proc.wait()
            if self._proc.stdout:
                self._proc.stdout.close()
            self._proc = None


def _discard(stream, size: int) -> None:
    remaining = size
    while remaining > 0:
        chunk = stream.read(min(remaining, 1 << 20))
        if not chunk:
            raise UsageError("git cat-file ended mid-object")
        remaining -= len(chunk)


def _read_exactly(stream, size: int) -> bytes:
    chunks: list[bytes] = []
    remaining = size
    while remaining > 0:
        chunk = stream.read(remaining)
        if not chunk:
            raise UsageError("git cat-file ended mid-object")
        chunks.append(chunk)
        remaining -= len(chunk)
    return b"".join(chunks)


# ---------------------------------------------------------------------------
# Line helpers
# ---------------------------------------------------------------------------


# Any run of two or more whitespace characters other than a newline,
# Unicode spaces included, because ``\s`` in the patterns matches those too.
_WHITESPACE_RUN = re.compile(r"[^\S\n]{2,}")


def code_lines(text: str) -> Iterable[tuple[int, str]]:
    r"""Yield ``(line number, text)`` for every non-blank line, comments included.

    No line is skipped as a comment.  Earlier versions skipped whole-line
    comments and tracked block comments, and both security reviews broke
    that: deciding what is a comment needs a real tokenizer for strings, and
    every language here has a string form that can close on a line that
    *looks* like a comment::

        const s = `            # TypeScript template literal
        /*                     # looks like a block comment opener ...
        `;
        Array.prototype.x = 1; # ... so this patch was skipped
        // */

    (Perl ``q{...}``, Ruby ``%q(...)``, Lua ``[[...]]`` and Python triple
    quotes do the same with ``#`` and ``--``.)  Scanning comments costs 29
    extra findings on today's tree, prose that quotes a banned shape, which
    the allowlist records like any other.  That false positive is safe; a
    skipped patch is not.

    Every run of two or more whitespace characters is collapsed to one space
    first.  The patterns join tokens with ``\s*``, so without the collapse a
    match's width is whatever padding the author chooses, and 4,000 spaces
    between ``Array.prototype`` and ``.x = 1`` would straddle every window
    (security review round 3, M-C).  After the collapse, the gap between two
    tokens is at most one character, so a match is no wider than the
    tokens it names.  The collapse cannot hide a patch, since every pattern
    that accepts one space accepts many, and it is linear in the line.

    Lines longer than ``MAX_LINE_CHARS`` are yielded as overlapping windows
    that advance by half a window, so no character goes unscanned and a
    match up to half a window wide is never split, while each regex still
    sees at most ``MAX_LINE_CHARS`` characters.
    """

    step = MAX_LINE_CHARS // 2
    for number, raw in enumerate(text.split("\n"), 1):
        line = _WHITESPACE_RUN.sub(" ", raw.rstrip("\r"))
        if not line.strip():
            continue
        start = 0
        while True:
            yield number, line[start : start + MAX_LINE_CHARS]
            if start + MAX_LINE_CHARS >= len(line):
                break
            start += step


def snippet(line: str) -> str:
    return " ".join(line.split())[:SNIPPET_CHARS]


Hit = tuple[int, str]  # (line number, raw line)
Detector = Callable[[str, str, ScanContext], list[Finding]]


def _findings(path: str, detector: str, hits: Iterable[Hit]) -> list[Finding]:
    seen: dict[int, str] = {}
    for number, line in hits:
        seen.setdefault(number, line)
    return [Finding(path, detector, n, snippet(seen[n])) for n in sorted(seen)]


def regex_detector(
    detector: str,
    patterns: list[str],
    needles: tuple[str, ...],
    flags: int = 0,
    line_check: Callable[[str], bool] | None = None,
) -> Detector:
    """A detector that flags each code line matching any of ``patterns``.

    ``needles`` are plain substrings; a file containing none of them cannot
    match, which skips the regexes for the vast majority of files.
    """

    compiled = [re.compile(p, flags) for p in patterns]

    def run(path: str, text: str, ctx: ScanContext) -> list[Finding]:
        if needles and not any(n in text for n in needles):
            return []
        hits = [
            (number, line)
            for number, line in code_lines(text)
            if any(rx.search(line) for rx in compiled) or (line_check is not None and line_check(line))
        ]
        return _findings(path, detector, hits)

    return run


# ---------------------------------------------------------------------------
# JavaScript / TypeScript
# ---------------------------------------------------------------------------

_ID = r"[A-Za-z_$][\w$]*"
_ASSIGN = r"(?:\|\||&&|\?\?|[-+*/%|&^]|\*\*|<<|>>>?)?=(?![=>])"
_MEMBER = r"(?:\s*\.\s*[\w$]+|\s*\[[^\]\n]{0,256}\])"

JS1_WRITE = re.compile(rf"(?<![\w$])({_ID})\.prototype\b{_MEMBER}{{0,8}}\s*{_ASSIGN}")
JS1_DEFINE = re.compile(
    rf"\bObject\s*\.\s*(?:defineProperty|defineProperties|setPrototypeOf)\s*\(\s*"
    rf"(?:\(\s*)?(?:{_ID}\.){{0,8}}({_ID})\.prototype\b"
)
JS1_CAST_PROTO = re.compile(rf"\(\s*({_ID})\.prototype\s+as\s+[^)\n]{{0,256}}\)\s*{_MEMBER}{{1,8}}\s*{_ASSIGN}")
JS1_CAST_CLASS = re.compile(rf"\(\s*({_ID})\s+as\s+[^)\n]{{0,256}}\)\s*\.prototype\b{_MEMBER}{{0,8}}\s*{_ASSIGN}")
JS1_PROTO = re.compile(rf"\.__proto__\s*{_ASSIGN}")
JS1_DECLARATIONS = [
    # Separators are alternatives, never adjacent optional runs of whitespace.
    re.compile(rf"\b(?:class\s+|function(?:\s*\*\s*|\s+))({_ID})"),
    re.compile(rf"\b(?:const|let|var)\s+({_ID})\s*(?::[^=\n]{{1,120}})?=\s*(?:class\b|function\b|async\s+function\b)"),
]


def js_declared_names(text: str) -> frozenset[str]:
    names: set[str] = set()
    for raw in text.split("\n"):
        line = raw[:MAX_LINE_CHARS]
        if "class" not in line and "function" not in line:
            continue
        for rx in JS1_DECLARATIONS:
            names.update(m.group(1) for m in rx.finditer(line))
    return frozenset(names)


def detect_js1(path: str, text: str, ctx: ScanContext) -> list[Finding]:
    if "prototype" not in text and "__proto__" not in text:
        return []
    declared = js_declared_names(text)
    hits: list[Hit] = []
    for number, line in code_lines(text):
        if "prototype" not in line and "__proto__" not in line:
            continue
        flagged = bool(JS1_PROTO.search(line))
        for rx in (JS1_WRITE, JS1_DEFINE, JS1_CAST_PROTO, JS1_CAST_CLASS):
            for match in rx.finditer(line):
                if match.group(1) not in declared:
                    flagged = True
        if flagged:
            hits.append((number, line))
    return _findings(path, "JS1", hits)


_JS2_GLOBALS = rf"(?<![\w$.])(?:globalThis|window|global|self)\s*(?:\.\s*[\w$]+|\[[^\]\n]{{0,256}}\])\s*{_ASSIGN}"
_JS2_BUILTINS = (
    rf"(?<![\w$.])(?:Date|Math|JSON|console|performance|Reflect|Object|Array|String|Number|Promise)"
    rf"\s*\.\s*[\w$]+\s*{_ASSIGN}"
)
_JS2_PROCESS = rf"(?<![\w$.])process\s*\.\s*(?!exitCode\b)[\w$]+{_MEMBER}{{0,8}}\s*{_ASSIGN}"
_JS2_PROCESS_ENV = rf"(?<![\w$.])process\s*\.\s*env\s*(?:\[[^\]\n]{{0,256}}\])\s*{_ASSIGN}"
_JS2_DELETE = r"\bdelete\s+process\s*\.\s*env\b"
_JS2_DEFINE = (
    r"\bObject\s*\.\s*(?:defineProperty|defineProperties)\s*\(\s*"
    r"(?:globalThis|window|global|process|console|navigator|document|performance)\b"
)
JS2_PATTERNS = [re.compile(p) for p in (_JS2_GLOBALS, _JS2_BUILTINS, _JS2_PROCESS, _JS2_PROCESS_ENV, _JS2_DELETE, _JS2_DEFINE)]
JS2_SELF_DECL = re.compile(r"\b(?:const|let|var)\s+self\b|\(\s*self\b|,\s*self\s*[,)]")


def detect_js2(path: str, text: str, ctx: ScanContext) -> list[Finding]:
    if not any(n in text for n in ("globalThis", "window", "global", "self", "process", "Date", "Math",
                                   "JSON", "console", "performance", "Reflect", "Object", "Array",
                                   "String", "Number", "Promise")):
        return []
    ignore_self = bool(JS2_SELF_DECL.search(text))
    hits: list[Hit] = []
    for number, line in code_lines(text):
        for rx in JS2_PATTERNS:
            match = rx.search(line)
            if match is None:
                continue
            if ignore_self and match.group(0).startswith("self"):
                continue
            hits.append((number, line))
            break
    return _findings(path, "JS2", hits)


_JS3_PATTERNS = [
    r"(?<![\w$.])(?:vi|jest)\s*\.\s*(?:mock|doMock|unmock|doUnmock|hoisted|resetModules|stubGlobal|stubEnv|spyOn|useFakeTimers|setSystemTime)\b",
    r"(?<![\w$])sinon\s*\.\s*(?:stub|replace\w*)\b",
    r"(?<![\w$])mock\s*\.\s*(?:method|module|timers)\b",
    r"\bdelete\s+require\s*\.\s*cache\b",
    rf"(?<![\w$.])require\s*\.\s*cache\s*{_MEMBER}{{1,8}}\s*{_ASSIGN}",
    r"\bModule\s*\.\s*_load\b",
    r"(?<![\w$.])spyOn\s*\(",
]
_JS3_BARE_SPYON_DECL = re.compile(r"\bfunction(?:\s*\*\s*|\s+)spyOn\b")
_js3_base = regex_detector(
    "JS3", _JS3_PATTERNS,
    ("vi.", "jest", "sinon", "mock", "require.cache", "require .cache", "Module._load", "spyOn"),
)


def detect_js3(path: str, text: str, ctx: ScanContext) -> list[Finding]:
    return [
        f for f in _js3_base(path, text, ctx) if not _JS3_BARE_SPYON_DECL.search(f.text)
    ]


# A quoted or backtick string that would load the DOM preload.  Comments are
# scanned too.  A specifier that is computed or joined up stays unseen.
_JS4_STRING = re.compile(r""""([^"\n]*)"|'([^'\n]*)'|`([^`\n]*)`""")


def detect_js4(path: str, text: str, ctx: ScanContext) -> list[Finding]:
    if "test-bootstrap/dom" not in text and "dom-preload.host" not in text:
        return []
    hits: list[Hit] = []
    for number, line in enumerate(text.split("\n"), 1):
        if path == REALM_LOADER_PATH and line.strip() == REALM_LOADER_LINE:
            continue
        for match in _JS4_STRING.finditer(line):
            value = next(group for group in match.groups() if group is not None)
            if value.endswith("test-bootstrap/dom") or "dom-preload.host" in value:
                hits.append((number, line))
                break
    return _findings(path, "JS4", hits)


# ---------------------------------------------------------------------------
# Python
# ---------------------------------------------------------------------------


def _root_name(node: ast.AST) -> str | None:
    """Name at the base of ``a.b.c`` (an Attribute chain), else None."""

    while isinstance(node, ast.Attribute):
        node = node.value
    return node.id if isinstance(node, ast.Name) else None


def _target_attributes(target: ast.AST) -> Iterable[ast.Attribute]:
    if isinstance(target, ast.Attribute):
        yield target
    elif isinstance(target, (ast.Tuple, ast.List)):
        for element in target.elts:
            yield from _target_attributes(element)
    elif isinstance(target, ast.Starred):
        yield from _target_attributes(target.value)


def detect_py1(path: str, text: str, ctx: ScanContext) -> list[Finding]:
    """PY1 (and PY0 when the file cannot be parsed)."""

    if len(text) > PY_AST_MAX_BYTES:
        return [Finding(path, "PY0", 1, "too large to parse with ast; Python patching cannot be analysed")]
    lines = text.split("\n")
    try:
        with warnings.catch_warnings():
            warnings.simplefilter("ignore")
            tree = ast.parse(text.lstrip("\ufeff"), filename=path)
    except (SyntaxError, ValueError, RecursionError, MemoryError) as error:
        number = getattr(error, "lineno", None) or 1
        raw = lines[number - 1] if 0 < number <= len(lines) else ""
        return [Finding(path, "PY0", number, snippet(f"unparseable: {type(error).__name__}: {raw}"))]
    nodes = list(ast.walk(tree))  # one traversal, used twice below
    imported: set[str] = set()
    for node in nodes:
        if isinstance(node, ast.Import):
            for alias in node.names:
                imported.add(alias.asname or alias.name.split(".")[0])
        elif isinstance(node, ast.ImportFrom):
            for alias in node.names:
                if alias.name != "*":
                    imported.add(alias.asname or alias.name)
    if not imported:
        return []
    hits: list[Hit] = []

    def flag(node: ast.AST) -> None:
        number = getattr(node, "lineno", 1)
        hits.append((number, lines[number - 1] if 0 < number <= len(lines) else ""))

    for node in nodes:
        targets: list[ast.AST] = []
        if isinstance(node, ast.Assign):
            targets = list(node.targets)
        elif (isinstance(node, ast.AnnAssign) and node.value is not None) or isinstance(node, ast.AugAssign):
            targets = [node.target]
        elif isinstance(node, ast.Delete):
            targets = list(node.targets)
        elif (
            isinstance(node, ast.Call)
            and isinstance(node.func, ast.Name)
            and node.func.id in ("setattr", "delattr")
            and node.args
        ):
            if _root_name(node.args[0]) in imported:
                flag(node)
            continue
        for target in targets:
            for attribute in _target_attributes(target):
                if _root_name(attribute) in imported:
                    flag(attribute)
    return _findings(path, "PY1", hits)


_PY_PATCH = [
    r"(?<![\w.])monkeypatch\s*\.\s*\w+",
    r"\bmock\s*\.\s*patch\b",
    r"(?<![\w.])(?<!def )patch\s*(?:\(|\.\s*(?:object|dict|multiple|stopall)\b)",
    r"^\s*@\s*patch\b",
]
_PY_PATCH_SKIP = re.compile(r"^\s*(?:from|import)\s")
_py2_base = regex_detector("PY2", _PY_PATCH, ("patch", "monkeypatch"))


def detect_py2(path: str, text: str, ctx: ScanContext) -> list[Finding]:
    return [f for f in _py2_base(path, text, ctx) if not _PY_PATCH_SKIP.match(f.text)]


_PY3 = [
    r"\bsys\s*\.\s*modules\s*\[[^\]\n]{0,256}\]\s*(?:[-+|&]?=)(?!=)",
    r"\bdel\s+sys\s*\.\s*modules\b",
    r"\bsys\s*\.\s*modules\s*\.\s*(?:pop|update|clear|setdefault)\b",
    r"\bbuiltins\s*\.\s*\w+\s*=(?!=)",
    r"\b__builtins__\s*(?:\.\s*\w+|\[[^\]\n]{0,256}\])?\s*=(?!=)",
    r"\bos\s*\.\s*environ\s*\[[^\]\n]{0,256}\]\s*(?:[-+|&]?=)(?!=)",
    r"\bdel\s+os\s*\.\s*environ\b",
    r"\bos\s*\.\s*environ\s*\.\s*(?:update|pop|clear|setdefault|popitem)\b",
    r"\bos\s*\.\s*environ\s*=(?!=)",
    r"\bos\s*\.\s*(?:putenv|unsetenv)\b",
    r"\bsys\s*\.\s*(?:stdout|stderr|stdin|argv)\s*=(?!=)",
]
detect_py3 = regex_detector("PY3", _PY3, ("sys", "builtins", "environ", "putenv", "unsetenv"))


# ---------------------------------------------------------------------------
# Ruby
# ---------------------------------------------------------------------------

_RB_CORE = (
    "String|Integer|Array|Hash|Object|Symbol|NilClass|Float|Numeric|Proc|IO|File|Time|"
    "Kernel|Enumerable|Comparable"
)
_RB_CONST = r"\b[A-Z]\w*(?:::[A-Z]\w*){0,8}"
detect_rb1 = regex_detector(
    "RB1", [rf"^(?:class|module)\s+(?:{_RB_CORE})(?![\w:])"],
    ("class ", "module "),
)
detect_rb2 = regex_detector(
    "RB2",
    [
        r"\.stub\s*\(",
        r"\bMinitest::Mock\b",
        rf"{_RB_CONST}\.define_singleton_method\b",
        rf"{_RB_CONST}\.send\(\s*:(?:define_method|alias_method|remove_method|undef_method|remove_const|const_set|include|prepend)\b",
        rf"{_RB_CONST}\.(?:class_eval|module_eval|class_exec|prepend|remove_const)\b",
    ],
    (".stub", "Minitest::Mock", "define_singleton_method", ".send(", "_eval", "class_exec", ".prepend", "remove_const"),
)
detect_rb3 = regex_detector(
    "RB3",
    [
        r"\$(?:stdout|stderr|stdin)\s*=(?![=~])",
        r"\bENV\s*\[[^\]\n]{0,256}\]\s*(?:\|\||&&)?=(?![=~>])",
        r"\bENV\s*\.\s*(?:delete|update|replace|clear|store|merge!)\b",
    ],
    ("$std", "ENV"),
)


# ---------------------------------------------------------------------------
# Perl
# ---------------------------------------------------------------------------

PERL_PACKAGE_DECL = re.compile(r"^[ \t]*package\s+([A-Za-z_][\w:]*)", re.MULTILINE)
_PL_NAME = r"[A-Za-z_]\w*(?:::\w+){0,8}"
PL1_GLOB = re.compile(rf"(?<![\w$@%)\]}}])\*\s*({_PL_NAME})::\w+\s*=(?![=~>])")
PL1_GLOB_STR = re.compile(r"\*\s*\{\s*[\"']([A-Za-z_][\w:]{0,256})::[^\"']{0,256}[\"']\s*\}\s*=(?![=~>])")
PL1_ALWAYS = [re.compile(r"\bCORE::GLOBAL::"), re.compile(r"\bno\s+warnings\b[^;\n]{0,256}\bredefine\b")]
_PL_ASSIGN_OP = r"(?:\|\||&&|//|\*\*|[-+*/.x|&^%])?"
PL2_ASSIGN = re.compile(
    rf"(?<![\w$@%\\])[\$@%]({_PL_NAME})::\w+(?:\s*(?:\{{[^}}\n]{{0,256}}\}}|\[[^\]\n]{{0,256}}\]))?\s*{_PL_ASSIGN_OP}=(?![=~>])"
)
PL2_LOCAL = re.compile(rf"\blocal\s+[\$@%]({_PL_NAME})::\w+")
PL2_ENV = [
    re.compile(rf"\$ENV\s*\{{[^}}\n]{{0,256}}\}}\s*{_PL_ASSIGN_OP}=(?![=~>])"),
    re.compile(r"\blocal\s+(?:\$ENV\s*\{|%ENV\b|\$ENV\b|@ENV\s*\{)"),
    re.compile(r"\bdelete\s+(?:local\s+)?\$ENV\s*\{"),
    re.compile(r"(?<![\w$@%])%ENV\s*=(?![=~>])"),
    re.compile(r"(?<![\w$@%])@ENV\s*\{[^}\n]{0,256}\}\s*=(?![=~>])"),
]


def perl_declared_packages(path: str, text: str) -> frozenset[str]:
    names = {m.group(1) for m in PERL_PACKAGE_DECL.finditer(text)}
    if path.lower().endswith((".t", ".pl")):
        names.add("main")
    return frozenset(names)


def detect_pl1(path: str, text: str, ctx: ScanContext) -> list[Finding]:
    if "*" not in text and "CORE::GLOBAL" not in text and "redefine" not in text:
        return []
    declared = perl_declared_packages(path, text)
    hits: list[Hit] = []
    for number, line in code_lines(text):
        if any(rx.search(line) for rx in PL1_ALWAYS):
            hits.append((number, line))
            continue
        for rx in (PL1_GLOB, PL1_GLOB_STR):
            if any(m.group(1) not in declared for m in rx.finditer(line)):
                hits.append((number, line))
                break
    return _findings(path, "PL1", hits)


def detect_pl2(path: str, text: str, ctx: ScanContext) -> list[Finding]:
    if "::" not in text and "ENV" not in text:
        return []
    declared = perl_declared_packages(path, text)
    hits: list[Hit] = []
    for number, line in code_lines(text):
        if "ENV" in line and any(rx.search(line) for rx in PL2_ENV):
            hits.append((number, line))
            continue
        if "::" not in line:
            continue
        for rx in (PL2_ASSIGN, PL2_LOCAL):
            if any(m.group(1) not in declared for m in rx.finditer(line)):
                hits.append((number, line))
                break
    return _findings(path, "PL2", hits)


# ---------------------------------------------------------------------------
# Lua
# ---------------------------------------------------------------------------

_LU_NAME = r"(?:string|table|math|os|io|utf8|coroutine|debug|_G)"
_LU_HEAD = rf"(?<![\w.]){_LU_NAME}(?:\s*\.\s*[A-Za-z_]\w*|\s*\[[^\]\n]{{0,256}}\]){{1,8}}"
# A multiple assignment (``string.sub, string.gsub = a, b``) is only an
# assignment when its left-hand list starts a statement; ``{ sub = string.sub,
# gsub = string.gsub }`` is a table constructor that merely reads.
_LU_STATEMENT_START = r"(?:^\s*|;\s*|\b(?:then|do|else)\s+)"
_LU_ITEM = r"[\w.\[\]\"']{1,64}"
_LU_MULTI = rf"{_LU_STATEMENT_START}(?:{_LU_ITEM}\s*,\s*){{0,8}}{_LU_HEAD}(?:\s*,\s*{_LU_ITEM}){{0,8}}\s*=(?!=)"
detect_lu1 = regex_detector(
    "LU1",
    [
        rf"{_LU_HEAD}\s*=(?!=)",
        _LU_MULTI,
        r"\bpackage\s*\.\s*loaded\s*(?:\[[^\]\n]{0,256}\]|\.\s*\w+)\s*=(?!=)",
        r"\brawset\s*\(\s*_G\b",
        r"\bsetmetatable\s*\(\s*_G\b",
        r"\bdebug\s*\.\s*(?:setupvalue|upvaluejoin|setlocal|setmetatable)\b",
        r"\bgetmetatable\s*\(\s*[\"']{2}\s*\)",
    ],
    ("string", "table", "math", "os", "io", "utf8", "coroutine", "debug", "_G", "package", "getmetatable"),
)


# ---------------------------------------------------------------------------
# Go
# ---------------------------------------------------------------------------

_GO_LINKNAME = re.compile(r"^\s*//go:linkname\b")


def detect_go1(path: str, text: str, ctx: ScanContext) -> list[Finding]:
    if not any(n in text for n in ("go:linkname", "monkey", "gomonkey")):
        return []
    hits: list[Hit] = []
    for number, raw in enumerate(text.split("\n"), 1):
        # Not truncated: leading whitespace is legal before a directive, and
        # cutting at MAX_LINE_CHARS let 4,001 spaces hide one (round 4, M-2).
        # The pattern is anchored, so one attempt per line, linear.
        if _GO_LINKNAME.match(raw):
            hits.append((number, raw[:MAX_LINE_CHARS]))
    for number, line in code_lines(text):
        if re.search(r"bou\.ke/monkey|gomonkey|\bmonkey\.Patch", line):
            hits.append((number, line))
    return _findings(path, "GO1", hits)


detect_go3 = regex_detector(
    "GO3",
    [
        r"\bos\.(?:Setenv|Unsetenv|Clearenv)\s*\(",
        r"(?<![\w.])(?:t|b|tb)\.Setenv\s*\(",
        r"\bos\.(?:Args|Stdin|Stdout|Stderr)\s*=(?!=)",
        r"\bhttp\.(?:DefaultClient|DefaultTransport)\s*=(?!=)",
        r"\bflag\.CommandLine\s*=(?!=)",
        r"\blog\.SetOutput\s*\(",
        r"\btime\.Local\s*=(?!=)",
    ],
    ("os.", "Setenv", "http.Default", "flag.CommandLine", "log.SetOutput", "time.Local"),
)

_GO_VAR_SINGLE = re.compile(r"^var\s+(?=[A-Za-z_])")
_GO_VAR_BLOCK = re.compile(r"^var\s*\(")
_GO_BLOCK_NAME = re.compile(r"^[ \t]+(?=[A-Za-z_])")
_GO_PACKAGE = re.compile(r"^package\s+(\w+)", re.MULTILINE)
_GO_NAME_AT = re.compile(r"[A-Za-z_]\w*")
_GO_COMMA_AT = re.compile(r"[ \t]*,[ \t]*")


def _go_name_list(line: str, pos: int) -> list[str]:
    """``A, B, C`` starting at ``pos``, as many names as there are.

    A loop of anchored matches instead of one regex with a ``{0,32}`` cap:
    the cap meant a 34th name was never recorded (round 4).  Linear.
    """

    names: list[str] = []
    while True:
        match = _GO_NAME_AT.match(line, pos)
        if not match:
            return names
        names.append(match.group(0))
        comma = _GO_COMMA_AT.match(line, match.end())
        if not comma:
            return names
        pos = comma.end()


class _GoBrackets:
    """Bracket depth of Go source, skipping comments, strings and runes.

    ``go_top_level_vars`` uses depth to tell a block's own names from the
    insides of a multi-line value.  Counting raw characters let a trailing
    ``// (`` or a long string holding ``(`` throw the depth off and hide
    every later name in the block (round 4, M-2).  This is a small linear
    tokenizer whose state (inside a ``/* */`` comment or a raw string)
    carries from line to line.
    """

    def __init__(self) -> None:
        self.depth = 0
        self.state = "code"  # "code" | "block" | "raw"

    def feed(self, line: str) -> None:
        i, n = 0, len(line)
        while i < n:
            if self.state == "block":
                close = line.find("*/", i)
                if close < 0:
                    return
                self.state, i = "code", close + 2
                continue
            if self.state == "raw":
                close = line.find("`", i)
                if close < 0:
                    return
                self.state, i = "code", close + 1
                continue
            ch = line[i]
            if ch == "/" and line.startswith("//", i):
                return
            if ch == "/" and line.startswith("/*", i):
                self.state, i = "block", i + 2
                continue
            if ch == "`":
                self.state, i = "raw", i + 1
                continue
            if ch in "\"'":
                i += 1
                while i < n and line[i] != ch:
                    i += 2 if line[i] == "\\" else 1
                i += 1
                continue
            if ch in "({[":
                self.depth += 1
            elif ch in ")}]":
                self.depth = max(self.depth - 1, 0)
            i += 1


def go_top_level_vars(text: str) -> frozenset[str]:
    """Names declared by top-level ``var`` statements and ``var (...)`` blocks.

    Lines are not truncated and whitespace runs are collapsed first, so
    padding cannot push a name out of reach (round 4, M-2).  Every step is
    linear in the line.
    """

    names: set[str] = set()
    brackets: _GoBrackets | None = None
    for raw in text.split("\n"):
        line = _WHITESPACE_RUN.sub(" ", raw.rstrip("\r"))
        if brackets is not None:
            if brackets.depth == 0 and brackets.state == "code" and line.lstrip().startswith(")"):
                brackets = None
                continue
            if brackets.depth == 0 and brackets.state == "code":
                match = _GO_BLOCK_NAME.match(line)
                if match:
                    names.update(_go_name_list(line, match.end()))
            brackets.feed(line)
            continue
        if _GO_VAR_BLOCK.match(line):
            brackets = _GoBrackets()
            brackets.feed(line[_GO_VAR_BLOCK.match(line).end():])
            continue
        match = _GO_VAR_SINGLE.match(line)
        if match:
            names.update(_go_name_list(line, match.end()))
    names.discard("_")
    return frozenset(names)


_GO_LHS = re.compile(
    r"(?:^|[{;])\s*([A-Za-z_]\w*(?:\s*,\s*[A-Za-z_][\w.]*){0,32})\s*"
    r"(?:<<|>>|&\^|[-+*/%&|^])?=(?!=)"
)
_GO_QUALIFIED = re.compile(r"(?<![\w.])[A-Za-z_]\w*\.([A-Za-z_]\w*)\s*(?:<<|>>|&\^|[-+*/%&|^])?=(?!=)")
_GO_LOCAL_VAR = re.compile(r"^[ \t]+var[ \t]+([A-Za-z_]\w*(?:[ \t]*,[ \t]*[A-Za-z_]\w*){0,32})")
_GO_STATEMENT_START = re.compile(r"[;{(]")
_IDENT = re.compile(r"[A-Za-z_]\w*")


def detect_go2(path: str, text: str, ctx: ScanContext) -> list[Finding]:
    """GO2: a ``_test.go`` file assigns a package-level ``var`` of its directory.

    Names come from repository files, and a pull request controls them, so no
    regex is ever built from them: lines are tokenised into identifiers with a
    fixed pattern and each token is tested for membership in a Python set.
    """

    if not path.lower().endswith("_test.go"):
        return []
    directory = str(PurePosixPath(path).parent)
    names = ctx.go_package_vars.get(directory, frozenset())
    if not names or names.isdisjoint(_IDENT.findall(text)):
        return []
    entries = list(code_lines(text))
    # A name this very file redeclares locally is a closure-local, not the package var.
    shadowed: set[str] = set()
    for _, line in entries:
        if ":=" in line:
            for part in line.split(":=")[:-1]:
                declared_here = _GO_STATEMENT_START.split(part)[-1]
                shadowed.update(n for n in _IDENT.findall(declared_here) if n in names)
        local = _GO_LOCAL_VAR.match(line)
        if local:
            shadowed.update(n for n in _IDENT.findall(local.group(1)) if n in names)
    live = names - shadowed
    if not live:
        return []
    package = _GO_PACKAGE.search(text)
    external = bool(package and package.group(1).endswith("_test"))
    exported = frozenset(n for n in live if n[:1].isupper()) if external else frozenset()
    hits: list[Hit] = []
    for number, line in entries:
        if live.isdisjoint(_IDENT.findall(line)):
            continue
        flagged = False
        for match in _GO_LHS.finditer(line):
            if any(token.strip() in live for token in match.group(1).split(",")):
                flagged = True
                break
        if not flagged and exported:
            flagged = any(m.group(1) in exported for m in _GO_QUALIFIED.finditer(line))
        if flagged:
            hits.append((number, line))
    return _findings(path, "GO2", hits)


# ---------------------------------------------------------------------------
# Rust
# ---------------------------------------------------------------------------

_C_LIB_NAMES = "malloc|free|calloc|realloc|memcpy|memset|open|read|write|exit|abort|getenv|time"
_RS_LIB_ATTR = re.compile(
    r"#\s*\[\s*(?:unsafe\s*\(\s*)?(?:no_mangle|export_name\s*=\s*\"(?:" + _C_LIB_NAMES + r")\")"
    # ``#[cfg_attr(all(), no_mangle)]`` exports the symbol too.
    r"|#\s*\[\s*cfg_attr\b[^\]\n]{0,256}\bno_mangle\b"
)
# ``r#getenv`` is a raw identifier that still exports ``getenv``.
_RS_LIB_FN = re.compile(rf"\bfn\s+(?:r#)?(?:{_C_LIB_NAMES})\s*[(<]")
_RS_EXPORT_NAME_LIB = re.compile(rf"export_name\s*=\s*\"(?:{_C_LIB_NAMES})\"")
_RS_SIMPLE = [
    re.compile(r"\benv\s*::\s*(?:set_var|remove_var)\b"),
    re.compile(r"\bpanic\s*::\s*(?:set_hook|take_hook)\b"),
]


def detect_rs1(path: str, text: str, ctx: ScanContext) -> list[Finding]:
    if not any(n in text for n in ("set_var", "remove_var", "set_hook", "take_hook", "no_mangle", "export_name")):
        return []
    entries = list(code_lines(text))
    lookahead = _RsLibFnIndex(entries)
    hits: list[Hit] = []
    checked_attr_lines: set[int] = set()
    for number, line in entries:
        if any(rx.search(line) for rx in _RS_SIMPLE):
            hits.append((number, line))
            continue
        if _RS_EXPORT_NAME_LIB.search(line):
            hits.append((number, line))
            continue
        # #[no_mangle] only matters when a C library fn follows it.  Each
        # attribute line is decided once, whichever window of it is seen.
        if number in checked_attr_lines:
            continue
        if _RS_LIB_ATTR.search(line) and "export_name" not in line:
            checked_attr_lines.add(number)
            if lookahead.follows(number):
                hits.append((number, line))
    return _findings(path, "RS1", hits)


# How many *content* lines after ``#[no_mangle]`` may hold the ``fn``.
# Blank lines, comments and further attributes do not count, so a stack of
# attributes and a long doc comment cannot push the ``fn`` out of reach.
RS1_LOOKAHEAD_LINES = 24
# Characters kept from each side of a line break when checking for an ``fn``
# whose name is on the next line.
_RS1_SEAM_CHARS = 200
_RS_NON_CONTENT = ("//", "/*", "*", "#[", "#![")


class _RsLibFnIndex:
    """Answers "does a C library ``fn`` follow line L?" in O(log n).

    Rounds 3 and 4 of the security review shaped this.  Counting entries
    let a doc comment or one long line push the ``fn`` away (L-E); walking
    forward from every attribute made a file of attributes quadratic (M-1,
    4 MiB took five minutes).  So the work is done once, up front:

    * ``fn_lines``: sorted line numbers where ``_RS_LIB_FN`` matches an
      entry, or the seam between the previous line's tail and this line's
      head (``fn`` and its name split across a line break).
    * ``content_lines``: sorted line numbers that hold something other than
      a comment or an attribute.

    An attribute on line L reaches up to the ``RS1_LOOKAHEAD_LINES``-th
    content line after it (plus one line, for a split name); the question is
    then one ``bisect`` into ``fn_lines``.
    """

    def __init__(self, entries: list[tuple[int, str]]) -> None:
        fn_lines: list[int] = []
        content_lines: list[int] = []
        previous: tuple[int, str] | None = None
        for number, line in entries:
            new_line = previous is None or previous[0] != number
            if new_line and not line.lstrip().startswith(_RS_NON_CONTENT):
                content_lines.append(number)
            if _RS_LIB_FN.search(line):
                fn_lines.append(number)
            elif new_line and previous is not None:
                seam = previous[1][-_RS1_SEAM_CHARS:] + " " + line[:_RS1_SEAM_CHARS]
                if _RS_LIB_FN.search(seam):
                    fn_lines.append(number)
            previous = (number, line)
        self.fn_lines = sorted(set(fn_lines))
        self.content_lines = content_lines
        self.last_line = entries[-1][0] if entries else 0

    def follows(self, line: int) -> bool:
        after = bisect.bisect_right(self.content_lines, line)
        reach = after + RS1_LOOKAHEAD_LINES - 1
        limit = self.content_lines[reach] + 1 if reach < len(self.content_lines) else self.last_line
        index = bisect.bisect_left(self.fn_lines, line)
        return index < len(self.fn_lines) and self.fn_lines[index] <= limit


# ---------------------------------------------------------------------------
# One-regex detectors for the remaining languages
# ---------------------------------------------------------------------------

detect_jv1 = regex_detector(
    "JV1",
    [
        r"\.setAccessible\s*\(\s*true\s*\)",
        r"\bSystem\s*\.\s*(?:setProperty|clearProperty|setOut|setErr|setIn|setSecurityManager)\s*\(",
        r"\bLocale\s*\.\s*setDefault\b",
        r"\bTimeZone\s*\.\s*setDefault\b",
        r"\b(?:mockStatic|MockedStatic|mockkStatic|mockkObject|mockkConstructor|PowerMock\w*|ByteBuddyAgent)\b",
    ],
    ("setAccessible", "System", "setDefault", "ock", "PowerMock", "ByteBuddy"),
)
_CS1_PATTERNS = [
        r"\bHarmony\w*\b",
        r"\bMonoMod\b",
        r"\bPose\.",
        r"\bBindingFlags\s*\.\s*NonPublic\b",
        r"\bEnvironment\s*\.\s*SetEnvironmentVariable\b",
        r"\bConsole\s*\.\s*Set(?:Out|Error|In)\s*\(",
        r"\bCultureInfo\s*\.\s*(?:CurrentCulture|CurrentUICulture|DefaultThreadCurrentCulture|DefaultThreadCurrentUICulture)\s*=(?!=)",
]
_CS1_NEEDLES = ("Harmony", "MonoMod", "Pose.", "NonPublic", "SetEnvironmentVariable", "Console.Set", "CultureInfo")
detect_cs1 = regex_detector("CS1", _CS1_PATTERNS, _CS1_NEEDLES)
detect_cs1_fsharp = regex_detector("CS1", _CS1_PATTERNS, _CS1_NEEDLES)
detect_sw1 = regex_detector(
    "SW1",
    [
        r"\b(?:method_exchangeImplementations|class_replaceMethod|method_setImplementation)\b",
        r"@_dynamicReplacement\b",
        r"\bdynamic\s+(?:func|var)\b",
        r"(?<![\w.])(?:setenv|unsetenv)\s*\(",
    ],
    ("method_", "class_replaceMethod", "dynamicReplacement", "dynamic ", "setenv", "unsetenv"),
)
detect_dt1 = regex_detector(
    "DT1", [r"\b(?:HttpOverrides|IOOverrides)\s*\.\s*global\s*=(?!=)"],
    ("Overrides",),
)
_EX1_PATTERNS = [
    r":meck\b",
    r"\bmeck:",
    r"\bMimic\.",
    r"\bwith_mock\b",
    r"\bSystem\.(?:put_env|delete_env)\b",
    r"\bApplication\.(?:put_env|delete_env)\b",
    r":code\.(?:purge|delete|load_binary)\b",
    r"\bcode:(?:purge|delete|load_binary)\b",
]
_EX1_NEEDLES = ("meck", "Mimic", "with_mock", "put_env", "delete_env", "code.", "code:")
detect_ex1_elixir = regex_detector("EX1", _EX1_PATTERNS, _EX1_NEEDLES)
detect_ex1_erlang = regex_detector("EX1", _EX1_PATTERNS, _EX1_NEEDLES)
_HS1_PATTERNS = [r"\b(?:un)?setEnv\b", r"\bUnix\s*\.\s*putenv\b", r"\bObj\s*\.\s*magic\b"]
_HS1_NEEDLES = ("setEnv", "unsetEnv", "putenv", "Obj.magic")
detect_hs1_haskell = regex_detector("HS1", _HS1_PATTERNS, _HS1_NEEDLES)
detect_hs1_ocaml = regex_detector("HS1", _HS1_PATTERNS, _HS1_NEEDLES)
detect_cc1 = regex_detector(
    "CC1",
    [
        r"\bRTLD_NEXT\b",
        r"\b__wrap_\w",
        r"--wrap=",
        rf"^\s*#\s*define\s+(?:{_C_LIB_NAMES}|printf|fprintf|puts)\b",
    ],
    ("RTLD_NEXT", "__wrap_", "--wrap=", "define"),
)
_SH1_PATTERNS = [
    r"\bLD_PRELOAD\b",
    r"\bDYLD_INSERT_LIBRARIES\b",
    r"\bPYTHONSTARTUP\b",
    r"\b(?:sitecustomize|usercustomize)\b",
    r"\bPERL5OPT\b",
    r"-javaagent\b",
]
# Three shapes are "a word, then later a flag on the same line".  A regex with
# ``word[^\n]*flag`` rescans the rest of the line from every occurrence of
# ``word``; instead the flags are found with one linear pass and compared with
# the *first* occurrence of the word (any occurrence before a flag is enough).
_SH1_LOADER_FLAG = r"--(?:loader|experimental-loader)\b"
_SH1_NODE_OPTIONS_FLAG = r"--(?:require|import|loader|experimental-loader)\b"
_SH1_RUBYOPT_FLAG = r"(?<![\w-])-r"


def _sh1_prefix_check(flags: int) -> Callable[[str], bool]:
    node_options = re.compile(r"\bNODE_OPTIONS\b", flags)
    node = re.compile(r"\bnode\b", flags)
    rubyopt = re.compile(r"\bRUBYOPT\b", flags)
    node_options_flag = re.compile(_SH1_NODE_OPTIONS_FLAG, flags)
    # On a node command line only a loader counts: it can replace any module
    # the program imports. An explicit `--import ./file` / `--require ./file`
    # is a visible entry-point dependency, and that file is scanned by JS1-JS3.
    loader_flag = re.compile(_SH1_LOADER_FLAG, flags)
    rubyopt_flag = re.compile(_SH1_RUBYOPT_FLAG, flags)

    def check(line: str) -> bool:
        word = node_options.search(line)
        if word and any(m.start() >= word.end() for m in node_options_flag.finditer(line, word.end())):
            return True
        word = node.search(line)
        if word and any(
            m.start() > word.end() and line[m.start() - 1].isspace()
            for m in loader_flag.finditer(line, word.end())
        ):
            return True
        word = rubyopt.search(line)
        return bool(word and rubyopt_flag.search(line, word.end()))

    return check


_SH1_NEEDLES = (
    "LD_PRELOAD", "DYLD_INSERT_LIBRARIES", "NODE_OPTIONS", "node", "PYTHONSTARTUP",
    "sitecustomize", "usercustomize", "RUBYOPT", "PERL5OPT", "-javaagent",
)
detect_sh1_hash = regex_detector("SH1", _SH1_PATTERNS, _SH1_NEEDLES, line_check=_sh1_prefix_check(0))
detect_sh1_bat = regex_detector(
    "SH1", _SH1_PATTERNS, _SH1_NEEDLES, flags=re.IGNORECASE,
    line_check=_sh1_prefix_check(re.IGNORECASE),
)
detect_sh1_plain = regex_detector("SH1", _SH1_PATTERNS, _SH1_NEEDLES, line_check=_sh1_prefix_check(0))


# ---------------------------------------------------------------------------
# Which detectors run on which file
# ---------------------------------------------------------------------------

JS_EXTS = (".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs")
_BY_EXT: dict[str, tuple[Detector, ...]] = {}


def _register(exts: tuple[str, ...], *detectors: Detector) -> None:
    for ext in exts:
        _BY_EXT[ext] = _BY_EXT.get(ext, ()) + detectors


_register(JS_EXTS, detect_js1, detect_js2, detect_js3, detect_js4)
_register((".py",), detect_py1, detect_py2, detect_py3)
_register((".rb", ".rake"), detect_rb1, detect_rb2, detect_rb3)
_register((".pl", ".pm", ".t"), detect_pl1, detect_pl2)
_register((".lua",), detect_lu1)
_register((".go",), detect_go1, detect_go2, detect_go3)
_register((".rs",), detect_rs1)
_register((".java", ".kt", ".kts"), detect_jv1)
_register((".cs", ".csx"), detect_cs1)
_register((".fs", ".fsx", ".fsi"), detect_cs1_fsharp)
_register((".swift",), detect_sw1)
_register((".dart",), detect_dt1)
_register((".ex", ".exs"), detect_ex1_elixir)
_register((".erl", ".hrl"), detect_ex1_erlang)
_register((".hs", ".lhs"), detect_hs1_haskell)
_register((".ml", ".mli"), detect_hs1_ocaml)
_register((".c", ".h", ".cc", ".cpp", ".cxx", ".hpp", ".hh", ".hxx"), detect_cc1)

_SH1_HASH_EXTS = (".sh", ".bash", ".ps1", ".mk")
_SH1_BAT_EXTS = (".cmd", ".bat")


def detectors_for(path: str) -> tuple[Detector, ...]:
    """Detectors that apply to ``path`` (by extension or well-known file name).

    Extensions and well-known names match case-insensitively, so ``A.TS`` and
    ``MAKEFILE`` are not a way around the gate.
    """

    pure = PurePosixPath(path)
    name = pure.name.lower()
    found = list(_BY_EXT.get(pure.suffix.lower(), ()))
    if name == "rakefile":
        found += [detect_rb1, detect_rb2, detect_rb3]
    if name.endswith(_SH1_BAT_EXTS):
        found.append(detect_sh1_bat)
    elif (
        name.endswith(_SH1_HASH_EXTS)
        or name in ("build", "makefile", "mise.toml", "dockerfile")
        or name.startswith(("build_", "dockerfile."))
        or (path.startswith(".github/") and name.endswith((".yml", ".yaml", ".toml")))
    ):
        found.append(detect_sh1_hash)
    elif name == "package.json":
        found.append(detect_sh1_plain)
    return tuple(found)


def is_excluded(path: str) -> bool:
    """Only the gate's own files, by exact path or fixture prefix, are skipped."""

    return path in EXCLUDED_PATHS or path.startswith(EXCLUDED_PREFIXES)


def scan_text(path: str, text: str, ctx: ScanContext | None = None) -> list[Finding]:
    """Run every applicable detector on one file's text (pure; no I/O)."""

    context = ctx or ScanContext()
    out: list[Finding] = []
    for detector in detectors_for(path):
        out.extend(detector(path, text, context))
    return out


def decode(data: bytes) -> str:
    return data.decode("utf-8", errors="replace")


def _in_scope(path: str, only: tuple[str, ...]) -> bool:
    """True when ``path`` is under one of the ``--only`` prefixes (or no scope)."""
    if not only:
        return True
    return any(path == prefix or path.startswith(prefix.rstrip("/") + "/")
               for prefix in only)


def scan_source(source: Source, only: tuple[str, ...] = ()) -> ScanResult:
    """Scan what a ``Source`` offers, optionally scoped to path prefixes.

    Scoping is the package-level form of the check (issue #21974): a package
    BUILD runs it with ``--only code/packages/<lang>/<pkg>`` so enforcement
    travels with the package instead of one repo-wide step. Unscoped stays
    the whole-tree default.

    Non-test Go files are processed first so that every ``_test.go`` file can
    be checked against the package variables its directory declares (GO2).
    Scoping by directory keeps a Go package's files together for that.
    """

    result = ScanResult()
    ctx = ScanContext()
    candidates = [p for p in source.paths()
                  if _in_scope(p, only) and not is_excluded(p) and detectors_for(p)]
    # A prefix that matches no candidate is almost always a typo or a stale
    # path after a rename. Record it so the gate can fail closed instead of
    # passing on a scan that covered nothing (issue #22094).
    result.empty_prefixes = [prefix for prefix in only
                              if not any(_in_scope(p, (prefix,)) for p in candidates)]
    candidates.sort(key=lambda p: (p.lower().endswith("_test.go"), p))
    go_vars: dict[str, set[str]] = defaultdict(set)
    ctx.go_package_vars = {}  # filled lazily below, before the first _test.go file
    frozen = False
    for path in candidates:
        if path.lower().endswith("_test.go") and not frozen:
            ctx.go_package_vars = {d: frozenset(v) for d, v in go_vars.items()}
            frozen = True
        data = source.read(path)
        # A covered file that cannot be scanned is a finding, not a note: an
        # unresolved analysis is not a pass, and an attacker must not be able
        # to hide a patch by making its file unreadable or enormous.
        if data is None:
            result.unreadable += 1
            result.findings.append(
                Finding(path, "XX0", 1, "could not be scanned: missing, a symlink or not a regular file")
            )
            continue
        if isinstance(data, Oversize) or len(data) > MAX_FILE_BYTES:
            size = data.size if isinstance(data, Oversize) else len(data)
            result.skipped_large.append(path)
            result.findings.append(
                Finding(path, "XX0", 1, f"could not be scanned: {size} bytes exceeds {MAX_FILE_BYTES}")
            )
            continue
        if b"\0" in data:
            # NUL bytes make a file look binary; the extension says it is code.
            result.nul_replaced += 1
            data = data.replace(b"\0", b" ")
        text = decode(data)
        result.scanned += 1
        if path.lower().endswith(".go") and not path.lower().endswith("_test.go"):
            go_vars[str(PurePosixPath(path).parent)] |= go_top_level_vars(text)
        result.findings.extend(scan_text(path, text, ctx))
    result.findings.sort(key=lambda f: (f.path, f.detector, f.line))
    return result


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


@dataclass(frozen=True)
class Allowlist:
    caps: dict[str, int]
    entries: dict[str, dict[str, object]]  # key -> {count, category, reason, reference}


def validate_allowlist(document: object, label: str, base: bool = False) -> Allowlist:
    """Check structure; every entry needs a count, category, reason, reference."""

    if (
        not isinstance(document, dict)
        or type(document.get("schema")) is not int
        or document["schema"] != SCHEMA_VERSION
    ):
        raise PolicyError(f"{label}: expected an object with schema {SCHEMA_VERSION}")
    caps = document.get("category_caps")
    entries = document.get("entries")
    # A base written before the runner-realm category has a cap of none.
    if base and isinstance(caps, dict) and set(caps) == set(CATEGORIES) - {"runner-realm"}:
        caps = {**caps, "runner-realm": 0}
    if not isinstance(caps, dict) or set(caps) != set(CATEGORIES):
        raise PolicyError(f"{label}: category_caps must define exactly {list(CATEGORIES)}")
    if not all(type(v) is int and v >= 0 for v in caps.values()):
        raise PolicyError(f"{label}: category caps must be non-negative integers")
    if not isinstance(entries, list):
        raise PolicyError(f"{label}: entries must be a list")
    by_key: dict[str, dict[str, object]] = {}
    for position, entry in enumerate(entries):
        where = f"{label}: entries[{position}]"
        if not isinstance(entry, dict):
            raise PolicyError(f"{where} must be an object")
        extra = set(entry) - {"key", "count", "category", "reason", "reference"}
        if extra:
            raise PolicyError(f"{where} has unknown fields {sorted(extra)}")
        key = entry.get("key")
        match = KEY_RE.match(key) if isinstance(key, str) else None
        if match is None or match.group("detector") not in DETECTORS:
            raise PolicyError(f"{where} has a malformed key {key!r} (want <path>::<DETECTOR>)")
        if key in by_key:
            raise PolicyError(f"{where} repeats key {key}")
        count = entry.get("count")
        if type(count) is not int or count < 1:
            raise PolicyError(f"{where} needs a positive integer count")
        if entry.get("category") not in CATEGORIES:
            raise PolicyError(f"{where} category must be one of {list(CATEGORIES)}")
        reason = entry.get("reason")
        if not isinstance(reason, str) or len(reason.strip()) < 20:
            raise PolicyError(f"{where} needs a reason of at least 20 characters")
        reference = entry.get("reference")
        if not isinstance(reference, str) or not REFERENCE_RE.match(reference):
            raise PolicyError(f"{where} reference must be '#<n>', 'PR #<n>' or 'unfiled'")
        if match.group("detector") == "JS4":
            raise PolicyError(f"{where}: a JS4 finding cannot be allowlisted")
        if (key == REALM_KEY) != (entry["category"] == "runner-realm") or (key == REALM_KEY and count != 1):
            raise PolicyError(f"{where}: runner-realm is exactly {REALM_KEY} with count 1")
        by_key[key] = {k: entry[k] for k in ("count", "category", "reason", "reference")}
    counts = Counter(e["category"] for e in by_key.values())
    for category, cap in caps.items():
        if counts[category] > cap:
            raise PolicyError(f"{label}: category {category} has {counts[category]} entries but the cap is {cap}")
    return Allowlist({k: int(v) for k, v in caps.items()}, by_key)


def parse_allowlist(text: str, label: str, base: bool = False) -> Allowlist:
    try:
        document = json.loads(text, object_pairs_hook=unique_json_object)
    except (ValueError, RecursionError) as error:  # JSONDecodeError is a ValueError
        raise PolicyError(f"cannot read {label}: {type(error).__name__}: {error}") from error
    return validate_allowlist(document, label, base)


def load_allowlist(path: Path) -> Allowlist:
    try:
        text = path.read_text(encoding="utf-8")
    except OSError as error:
        raise PolicyError(f"cannot read {path}: {error}") from error
    return parse_allowlist(text, str(path))


def git_show_loader(root: Path, base_ref: str, relative: str) -> Callable[[], str | None]:
    """A loader for the allowlist text at ``base_ref`` (None if absent there)."""

    sha = resolve_rev(root, base_ref)

    def load() -> str | None:
        # Telling "absent at the base" (the gate predates the ref: skip the
        # growth check) from "git failed" (exit 2) needs ls-tree first.
        listing = subprocess.run(
            ["git", "ls-tree", "-z", "--name-only", sha, "--", relative],
            cwd=root, check=False, capture_output=True,
        )
        if listing.returncode != 0:
            raise UsageError(f"git ls-tree failed for {base_ref!r}: {listing.stderr.decode('utf-8', 'replace').strip()}")
        if not listing.stdout.strip(b"\0"):
            return None
        shown = subprocess.run(
            ["git", "cat-file", "blob", f"{sha}:{relative}"], cwd=root, check=False, capture_output=True,
        )
        if shown.returncode != 0:
            raise UsageError(f"cannot read {relative} at {base_ref!r}: {shown.stderr.decode('utf-8', 'replace').strip()}")
        return shown.stdout.decode("utf-8", "replace")

    return load


# ---------------------------------------------------------------------------
# The ratchet
# ---------------------------------------------------------------------------


@dataclass
class Verdict:
    problems: list[str] = field(default_factory=list)

    @property
    def ok(self) -> bool:
        return not self.problems


def _sample(findings: list[Finding], limit: int = 3) -> list[str]:
    return [f"      line {f.line}: {f.text}" for f in findings[:limit]]


def evaluate(
    findings: list[Finding],
    allow: Allowlist,
    base: Allowlist | None,
    allowlist_path: str = DEFAULT_ALLOWLIST.as_posix(),
    only: tuple[str, ...] = (),
) -> Verdict:
    """Compare findings with the allowlist, and the allowlist with its base.

    With ``only`` prefixes, allowlist entries outside the scope are ignored
    entirely (never stale, never growth), so a package-scoped run judges
    only its own files. Cap-vs-base stays global: caps live in the shared
    file every scoped run reads.
    """

    def scoped(key: str) -> bool:
        return _in_scope(key.rsplit("::", 1)[0], only)

    verdict = Verdict()
    grouped: dict[str, list[Finding]] = defaultdict(list)
    for finding in findings:
        grouped[finding.key].append(finding)
    for key in sorted(grouped):
        found = grouped[key]
        entry = allow.entries.get(key)
        if entry is None:
            verdict.problems.append(
                f"{key}: {len(found)} unlisted finding(s). Remove the patch and inject the "
                f"collaborator instead (CI-S16 R2); do not add to the allowlist.\n"
                + "\n".join(_sample(found))
            )
            continue
        listed = int(entry["count"])  # type: ignore[call-overload]
        if len(found) > listed:
            verdict.problems.append(
                f"{key}: {len(found)} findings but {listed} listed: a new patch was added "
                f"to a file that already has some. Remove it.\n" + "\n".join(_sample(found))
            )
        elif len(found) < listed:
            verdict.problems.append(
                f"{key}: {len(found)} findings but {listed} listed: patches were removed. "
                f"Lower the count to {len(found)} in {allowlist_path} in this same change."
            )
    for key in sorted(set(allow.entries) - set(grouped)):
        if not scoped(key):
            continue
        verdict.problems.append(
            f"{key}: listed but no findings (stale). Delete this entry from {allowlist_path}."
        )
    if base is not None:
        for key in sorted(k for k in allow.entries if scoped(k)):
            entry = allow.entries[key]
            old = base.entries.get(key)
            if old is None:
                # The one key that may be new, and only while the base has none.
                if key == REALM_KEY and not any(e["category"] == "runner-realm" for e in base.entries.values()):
                    continue
                verdict.problems.append(f"{key}: new allowlist key (count {entry['count']}); the allowlist may only shrink.")
                continue
            if int(entry["count"]) > int(old["count"]):  # type: ignore[call-overload]
                verdict.problems.append(
                    f"{key}: count raised from {old['count']} to {entry['count']} against the base ref."
                )
            if old["category"] == "tracked-follow-up" and entry["category"] != "tracked-follow-up":
                verdict.problems.append(
                    f"{key}: category moved from tracked-follow-up to {entry['category']}; "
                    f"reclassifying a patch needs a spec change, not a list edit."
                )
        for category in CATEGORIES:
            # validate_allowlist holds the runner-realm cap at 0 or 1.
            if category != "runner-realm" and allow.caps[category] > base.caps[category]:
                verdict.problems.append(
                    f"cap for {category} raised from {base.caps[category]} to {allow.caps[category]} against the base ref."
                )
    return verdict


# ---------------------------------------------------------------------------
# The runner realm
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class RealmPins:
    """The digests the two realm files must have."""

    preload: str = REALM_PRELOAD_SHA256
    helper: str = REALM_HELPER_SHA256


def realm_problems(data: bytes | None, helper: bytes | None, allow: Allowlist,
                   pins: RealmPins = RealmPins()) -> list[str]:
    """Hold the preload and its helper to their pins.  ``None`` means absent."""

    listed = REALM_KEY in allow.entries
    problems = [] if allow.caps["runner-realm"] <= 1 else ["the runner-realm cap is 0 or 1."]
    if data is None:
        if listed:
            problems.append(f"{REALM_PRELOAD_PATH}: listed but not readable, so it cannot be checked.")
        return problems
    for path, found_bytes, digest, name in (
            (REALM_PRELOAD_PATH, data, pins.preload, "REALM_PRELOAD_SHA256"),
            (REALM_HELPER_PATH, helper, pins.helper, "REALM_HELPER_SHA256")):
        if found_bytes is None:
            problems.append(f"{path}: not readable, so it cannot be checked.")
        elif hashlib.sha256(found_bytes).hexdigest() != digest:
            problems.append(
                f"{path}: its bytes differ from {name}. A change to it needs the pin changed "
                f"in the same reviewed change.")
    found = detect_js2(REALM_PRELOAD_PATH, decode(data), ScanContext())
    if [f.text for f in found] != [REALM_STATEMENT]:
        problems.append(f"{REALM_PRELOAD_PATH}: must hold exactly one global write, {REALM_STATEMENT!r}.")
    if not listed:
        problems.append(f"{REALM_KEY}: the preload needs its runner-realm entry.")
    return problems


def check_realm(source: Source, allow: Allowlist, base: Allowlist | None,
                pins: RealmPins = RealmPins()) -> Verdict:
    """The preload, the runner-realm ratchet and JS4: no legacy backlog."""

    verdict = Verdict()
    preload: bytes | None = None
    helper: bytes | None = None
    for path in source.paths():
        if PurePosixPath(path).suffix.lower() not in JS_EXTS or is_excluded(path):
            continue
        data = source.read(path)
        if not isinstance(data, bytes):
            continue
        if path == REALM_PRELOAD_PATH:
            preload = data
        elif path == REALM_HELPER_PATH:
            helper = data
        for finding in detect_js4(path, decode(data), ScanContext()):
            verdict.problems.append(f"{finding.key}: line {finding.line} would load the DOM preload: {finding.text}")
    verdict.problems.extend(realm_problems(preload, helper, allow, pins))
    if base is not None:
        old = [k for k, e in base.entries.items() if e["category"] == "runner-realm"]
        new = [k for k, e in allow.entries.items() if e["category"] == "runner-realm"]
        if old and new and old != new:
            verdict.problems.append(f"runner-realm key changed from {old} to {new} against the base ref.")
    return verdict


# ---------------------------------------------------------------------------
# Seeding
# ---------------------------------------------------------------------------

SEED_REASONS = {
    "JS1": "prototype write on a class this file does not declare; migrate to an injected collaborator (R2).",
    "JS2": "write to a global, built-in or host object; inject the host capability instead (R2, R4).",
    "JS3": "whole-module or global mocking API; inject the collaborator and pass a fake or spy (R2).",
    "JS4": "a string that would load the DOM preload; only the test runner's CLI may (CI-S16 R7).",
    "PY0": "file does not parse with ast, so Python patching cannot be analysed; make it parseable or exclude it by spec.",
    "PY1": "assignment to an attribute of an imported module or class; make it an option or inject it (R2, R4).",
    "PY2": "patch/monkeypatch API swaps another module's behaviour; inject the collaborator instead (R2).",
    "PY3": "process-wide state (sys.modules, os.environ, builtins, std streams); pass an environment or stream in (R4).",
    "RB1": "reopens a core class or module at top level; use a module function, refinement or value object (R6).",
    "RB2": "runtime redefinition (stub, define_method, class_eval ...); inject the collaborator instead (R2).",
    "RB3": "process-wide state ($stdout/$stderr/ENV); pass an environment hash or stream in (R4).",
    "PL1": "glob replacement or CORE::GLOBAL override of another package's sub; pass a code reference in (R2).",
    "PL2": "writes another package's variable or %ENV; make it an option with a production default (R4).",
    "LU1": "mutates the Lua standard library or _G; use a local module table (R1).",
    "GO1": "linkname or runtime patching library; inject the collaborator instead (R2).",
    "GO2": "test assigns a package-level var of the package under test; make it an option or inject it (R4).",
    "GO3": "process-wide state (os.Setenv, t.Setenv, os.Args, std streams ...); pass an environment in (R4).",
    "RS1": "mutates the process environment or hooks the panic/C library; pass an environment map in (R4).",
    "JV1": "reflection or process-wide JVM state mutation; use a constructor parameter or an interface (R2, R4).",
    "CS1": "runtime patching or process-wide .NET state; inject the collaborator instead (R2, R4).",
    "SW1": "method swizzling or process environment mutation; use a protocol and an injected type (R2).",
    "DT1": "global I/O override; inject the host interface instead (R2).",
    "EX1": "module mocking or application/system environment writes; use an explicit fake and pass config (R2, R4).",
    "HS1": "process environment mutation or Obj.magic; pass the environment explicitly (R4).",
    "CC1": "interposes a C library symbol; use an explicit dependency in the entry point (R2).",
    "SH1": "injects code into another program at start-up; use an explicit dependency in the entry point (R2).",
    "XX0": "file could not be scanned (oversized, unreadable or a symlink); make it scannable or review it by hand.",
}

_NEGATIVE_CONTROL_REASON = (
    "Negative control: the test attempts the patch to prove test-bootstrap's sealed subs / "
    "hardened stdlib capture refuse it."
)
_PATTERN_DATA_REASON = (
    "Analyzer data: the matched text is a banned-API pattern table or fixture string, "
    "not an executed patch."
)
# Exact files, audited line by line: every finding in them is a string the
# capability analyzers classify, never code that runs. Analyzer *tests* that
# really patch (monkeypatch.setattr, t.Setenv, console.log =) are NOT here.
_PATTERN_DATA_FILES = frozenset(
    {
        "code/packages/go/ca-capability-analyzer/banned_test.go",
        "code/packages/ocaml/ca-capability-analyzer/test/test_capability_analyzer.ml",
        "code/packages/python/ca-capability-analyzer/src/coding_adventures_ca_capability_analyzer/scanner.py",
        "code/packages/rust/ca-capability-analyzer/tests/test_analyzer.rs",
        "code/packages/rust/ca-capability-analyzer/tests/test_evasion_corpus.rs",
        "code/packages/rust/ca-capability-analyzer/tests/test_secreview_round3.rs",
    }
)
_GENERATED_DATA_REASON = (
    "Generated data file (constant tables or test vectors) too large to scan; it is data, "
    "not code that patches anything."
)
_FIXTURE_SOURCE_REASON = (
    "Fixture data: a deliberately non-Python-3 source file (Python 2 corpus or tokenizer "
    "input) that a parser test reads; it is never imported or run."
)
_FIXTURE_SOURCE_PREFIXES = (
    "code/grammars/python/corpus/",
    "code/packages/rust/python-parser/tests/fixtures/",
)
_HOST_BOUNDARY_REASON = (
    "Capability backend that owns the process environment it changes; the cage is the "
    "injected environment capability."
)
_HOST_BOUNDARY_FILES = frozenset(
    {
        "code/packages/go/capability-cage/backend.go",
        "code/packages/rust/capability-cage/src/backend.rs",
    }
)
_NEGATIVE_CONTROL_TS = "code/packages/typescript/test-bootstrap/tests/frozen.test.ts"
_NEGATIVE_CONTROL_TS_REASON = (
    "Negative control: the test attempts the patch to prove test-bootstrap's frozen "
    "Expectation/expect objects refuse it (CI-S16 R5)."
)
_NEGATIVE_CONTROL_LUA = "code/packages/lua/test_bootstrap/tests/test_security_fixes.lua"
_NEGATIVE_CONTROL_PERL_PREFIX = "code/packages/perl/test-bootstrap/t/"


def classify_seed(path: str, detector: str) -> tuple[str, str]:
    """Category and reason for a seeded key."""

    if f"{path}::{detector}" == REALM_KEY:
        return "runner-realm", "The pinned DOM preload, with its pinned checks, defines one new realm's globals once (CI-S16 R7)."
    if detector == "XX0" and ("/generated/" in f"/{path}" or "_vectors" in path.rsplit("/", 1)[-1]):
        return "pattern-data", _GENERATED_DATA_REASON
    if (detector == "PL1" and path.startswith(_NEGATIVE_CONTROL_PERL_PREFIX)) or (
        detector == "LU1" and path == _NEGATIVE_CONTROL_LUA
    ):
        return "negative-control", _NEGATIVE_CONTROL_REASON
    if path == _NEGATIVE_CONTROL_TS:
        return "negative-control", _NEGATIVE_CONTROL_TS_REASON
    if path in _PATTERN_DATA_FILES:
        return "pattern-data", _PATTERN_DATA_REASON
    if detector == "PY0" and path.startswith(_FIXTURE_SOURCE_PREFIXES):
        return "pattern-data", _FIXTURE_SOURCE_REASON
    if path in _HOST_BOUNDARY_FILES:
        return "host-boundary", _HOST_BOUNDARY_REASON
    return "tracked-follow-up", f"{detector} seed (CI-S16 phase 1): {SEED_REASONS[detector]}"


def build_seed(findings: list[Finding]) -> dict[str, object]:
    counts = Counter(f.key for f in findings)
    entries = []
    for key in sorted(counts):
        path, _, detector = key.rpartition("::")
        category, reason = classify_seed(path, detector)
        entries.append(
            {"key": key, "count": counts[key], "category": category, "reason": reason, "reference": "unfiled"}
        )
    per_category = Counter(e["category"] for e in entries)
    return {
        "schema": SCHEMA_VERSION,
        "category_caps": {c: per_category[c] for c in CATEGORIES},
        "entries": entries,
    }


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------


def render_failure(verdict: Verdict) -> str:
    return "\n".join(
        ["monkey-patch policy failed (CI-S16; see code/specs/CI-S16-no-monkey-patching.md):"]
        + [f"  {p}" for p in verdict.problems]
    )


def summary_notes(result: ScanResult) -> list[str]:
    notes = [f"scanned {result.scanned} files"]
    if result.skipped_large:
        shown = ", ".join(result.skipped_large[:3])
        notes.append(
            f"{len(result.skipped_large)} file(s) over {MAX_FILE_BYTES // (1024 * 1024)} MiB not scanned (XX0) "
            f"({shown}{', ...' if len(result.skipped_large) > 3 else ''})"
        )
    if result.nul_replaced:
        notes.append(f"{result.nul_replaced} file(s) contained NUL bytes and were scanned with them replaced")
    if result.unreadable:
        notes.append(f"{result.unreadable} tracked file(s) not readable (missing or not regular)")
    return notes


def make_source(root: Path, rev: str | None) -> Source:
    return GitRevision(root, rev) if rev else WorkingTree(root)


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=(__doc__ or "").split("\n")[0])
    sub = parser.add_subparsers(dest="command", required=True)
    for name in ("check", "check-realm", "inventory", "seed"):
        p = sub.add_parser(name)
        p.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[2])
        p.add_argument("--rev", help="scan this git revision instead of the working tree")
        if name in ("check", "check-realm"):
            p.add_argument("--allowlist", type=Path)
            p.add_argument("--base-ref", help="compare the allowlist with its content at this git ref")
        if name == "check":
            p.add_argument("--only", action="append", default=[], metavar="PREFIX",
                           help="scope the check to paths under this prefix (repeatable); "
                                "the package-level form a package BUILD runs")
    return parser.parse_args(argv)


def _scan(root: Path, rev: str | None, only: tuple[str, ...] = ()) -> ScanResult:
    source = make_source(root, rev)
    try:
        return scan_source(source, only)
    finally:
        if isinstance(source, GitRevision):
            source.close()


def main(argv: list[str] | None = None) -> int:
    for stream in (sys.stdout, sys.stderr):  # paths may hold undecodable bytes (surrogateescape)
        reconfigure = getattr(stream, "reconfigure", None)
        if reconfigure is not None:
            reconfigure(errors="backslashreplace")
    try:
        args = parse_args(sys.argv[1:] if argv is None else argv)
    except SystemExit as exit_:
        return 2 if exit_.code else 0
    root = args.root.resolve()
    try:
        return _run(args, root)
    except UsageError as error:
        print(f"error: {error}", file=sys.stderr)
        return 2
    except PolicyError as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    except OSError as error:
        print(f"internal error: {error}", file=sys.stderr)
        return 2


def _run(args: argparse.Namespace, root: Path) -> int:
    if args.command in ("check", "check-realm"):
        # Read and validate the allowlist and the base first: cheap, and a
        # malformed list should not cost a full scan.
        allow_path = (args.allowlist or root / DEFAULT_ALLOWLIST).resolve()
        allow = load_allowlist(allow_path)
        base = None
        if args.base_ref:
            try:
                relative = allow_path.relative_to(root).as_posix()
            except ValueError as error:
                raise UsageError("the allowlist must be inside the repository when --base-ref is used") from error
            base_text = git_show_loader(root, args.base_ref, relative)()
            if base_text is None:
                print(f"note: {relative} does not exist at {args.base_ref}; growth check skipped.")
            else:
                base = parse_allowlist(base_text, f"{args.base_ref}:{relative}", base=True)
    if args.command == "check-realm":
        source = make_source(root, args.rev)
        try:
            verdict = check_realm(source, allow, base)
        finally:
            if isinstance(source, GitRevision):
                source.close()
        if not verdict.ok:
            print(render_failure(verdict), file=sys.stderr)
            return 1
        print("monkey-patch realm check ok.")
        return 0
    only = tuple(getattr(args, "only", None) or ())
    result = _scan(root, args.rev, only)
    if args.command == "check" and result.empty_prefixes:
        raise UsageError(
            "--only prefix(es) matched no scannable files: "
            + ", ".join(repr(p) for p in result.empty_prefixes)
            + "; a scoped check that scans nothing proves nothing "
            "(check for a typo or a renamed package)"
        )
    for note in summary_notes(result)[1:]:
        print(f"note: {note}", file=sys.stderr)
    if args.command == "inventory":
        print(json.dumps(
            [{"path": f.path, "detector": f.detector, "line": f.line, "text": f.text} for f in result.findings],
            indent=2,
        ))
        return 0
    if args.command == "seed":
        if any(f.detector == "JS4" for f in result.findings):
            raise PolicyError("a JS4 finding cannot be seeded into the allowlist")
        seed = build_seed(result.findings)
        print(json.dumps(seed, indent=2))
        by_cat = Counter(e["category"] for e in seed["entries"])  # type: ignore[attr-defined]
        print("seed: " + ", ".join(f"{c}={by_cat[c]}" for c in CATEGORIES)
              + f"; entries={len(seed['entries'])}", file=sys.stderr)  # type: ignore[arg-type]
        return 0
    verdict = evaluate(result.findings, allow, base, relative_path_for_message(allow_path, root), only)
    if _in_scope(REALM_PRELOAD_PATH, only):
        found: dict[str, bytes | None] = {REALM_PRELOAD_PATH: None, REALM_HELPER_PATH: None}
        if args.rev is None:
            for path in found:
                if (root / path).is_file():
                    found[path] = (root / path).read_bytes()
        else:
            source = GitRevision(root, args.rev)
            try:
                listed = set(source.paths())
                for path in found:
                    data = source.read(path) if path in listed else None
                    found[path] = data if isinstance(data, bytes) else None
            finally:
                source.close()
        verdict.problems.extend(realm_problems(found[REALM_PRELOAD_PATH], found[REALM_HELPER_PATH], allow))
    if not verdict.ok:
        print(render_failure(verdict), file=sys.stderr)
        return 1
    by_detector = Counter(f.detector for f in result.findings)
    summary = ", ".join(f"{d}={by_detector[d]}" for d in DETECTORS if by_detector[d])
    print(
        f"monkey-patch policy ok: {len(allow.entries)} allowlisted keys, "
        f"{len(result.findings)} findings ({summary}); {'; '.join(summary_notes(result))}."
    )
    return 0


def relative_path_for_message(path: Path, root: Path) -> str:
    try:
        return path.relative_to(root).as_posix()
    except ValueError:
        return str(path)


if __name__ == "__main__":
    raise SystemExit(main())
