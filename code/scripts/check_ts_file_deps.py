#!/usr/bin/env python3
"""TypeScript ``file:`` dependency install order gate (CI-S24).

Why this exists
===============

A pull request's CI can pass on build output that *another* package's BUILD
left behind in the same workspace.  #23913 pointed ``directed-graph``'s plain
``import`` entry at ``dist/``.  Its PR was green, and from a clean checkout 102
consumers failed with ``ERR_MODULE_NOT_FOUND`` (#24070), because consumers
link ``file:`` dependencies and never build them::

    consumer/node_modules/@x/lib  ->  ../../lib          (a symlink, no build)
    lib/package.json: "import": "./dist/index.js"        (not there when clean)

Nothing here runs npm.  The check reads ``package.json`` and BUILD files as
data and answers two questions for every TypeScript package and program:

1. Does each BUILD install the whole ``file:`` closure, leaves first, before
   its own install or test step?
2. Is every closure member whose plain entry is build output actually built
   before the consumer loads it?

``code/specs/CI-S24-typescript-file-dependency-install-order.md`` has the rules.

The shape of the code
=====================

::

    Snapshot (files(), read())  --->  find_violations()  --->  [Violation]
        ^                                                        |
        |  GitTree (working tree)                                v
        |  GitRef  (a commit)          baseline shards  --->  ratchet()

The analysis only sees the :class:`Snapshot` it is handed, so tests pass a
dictionary and no code below reaches for the filesystem on its own.  Only the
two adapters and :func:`main`, at the bottom, touch the host.

The ratchet
===========

Violations that predate the gate are listed in
``code/specs/data/ts-file-deps/``, one JSON shard per consumer directory so
that two pull requests fixing two packages never edit the same file.  The set
may only shrink: an unlisted violation fails, a listed one that no longer
occurs fails, and with ``--base-ref`` a shard may not gain a key.  That last
rule holds at every ref that contains this script, even one whose baseline is
empty; only a ref from before the gate is exempt.

Usage::

    python3 code/scripts/check_ts_file_deps.py [--base-ref origin/main]
    python3 code/scripts/check_ts_file_deps.py --report          # all findings
    python3 code/scripts/check_ts_file_deps.py --write-baseline  # shrink only

Standard library only.
"""

from __future__ import annotations

import argparse
import json
import posixpath
import re
import shlex
import subprocess
import sys
from collections import Counter
from collections.abc import Iterable, Mapping
from dataclasses import dataclass
from pathlib import Path
from typing import Protocol, TextIO

BASELINE_DIR = "code/specs/data/ts-file-deps"

#: This script's own path.  A base ref that has it has the gate.
GATE_SCRIPT = "code/scripts/check_ts_file_deps.py"

#: The command that rewrites the shards, quoted in every message that needs it.
REGENERATE = (
    "python3 code/scripts/check_ts_file_deps.py --write-baseline "
    f"&& git add {BASELINE_DIR}"
)

#: Directories whose packages are checked.  Dependencies may live anywhere.
CONSUMER_ROOTS = ("code/packages/typescript/", "code/programs/typescript/")

#: The BUILD files the build tool runs.  BUILD_windows alone runs under cmd.
BUILD_NAMES = ("BUILD", "BUILD_linux", "BUILD_mac", "BUILD_mac_and_linux", "BUILD_windows")

#: Every table npm can turn into a link: `npm ci` installs optional and peer
#: `file:` dependencies too.
DEPENDENCY_SECTIONS = (
    "dependencies",
    "devDependencies",
    "optionalDependencies",
    "peerDependencies",
)

#: Export conditions a plain ``import`` under Node matches.
PLAIN_CONDITIONS = ("node", "import", "default")

#: Directory names that hold compiler output.
OUTPUT_DIRS = ("dist", "build", "lib", "out")

KINDS = (
    "missing-install",
    "late-install",
    "install-order",
    "unbuilt-entry",
    "unresolved-dependency",
)

#: A repository file larger than this is hostile or generated; refuse it.
MAX_FILE_BYTES = 8 * 1024 * 1024

MAX_SHELL_DEPTH = 4


class CheckError(Exception):
    """The gate's inputs are unusable (bad JSON, bad baseline, bad ref)."""


class Snapshot(Protocol):
    """The only view of a repository the analysis needs."""

    def files(self) -> Iterable[str]:
        """Every tracked path, repository-relative with forward slashes."""

    def read(self, path: str) -> str:
        """The text of one tracked file."""


@dataclass(frozen=True, order=True)
class Violation:
    """One broken rule.

    ``build`` is the BUILD file at fault and ``subject`` the dependency (for
    ``install-order``, ``dependent>dependency``).  Together with ``kind`` they
    form the ratchet key, which holds no line number so that unrelated edits
    do not disturb the baseline.
    """

    build: str
    kind: str
    subject: str

    @property
    def consumer(self) -> str:
        return posixpath.dirname(self.build)

    @property
    def key(self) -> str:
        return f"{self.kind} {posixpath.basename(self.build)} {self.subject}"


# ---------------------------------------------------------------------------
# BUILD files as a sequence of events
# ---------------------------------------------------------------------------
#
# Only three things matter about a command: *which directory* it runs in and
# whether it installs, builds or merely runs something there.
#
#   npm ci                      install   (cwd)
#   npm ci --prefix ../x        install   (../x)
#   cd ../x && npm ci           install   (../x)
#   npm run build               build     (cwd)
#   npx tsc -p ../x             build     (../x)
#   npm test, npx vitest, node  run       (cwd)
#   npx tsc --noEmit            run       (type-check: emits nothing)
#   echo npm ci                 nothing   (not the command)


@dataclass(frozen=True)
class Event:
    action: str  # "install" | "build" | "run"
    directory: str
    scripts: bool = True  # False under `npm ci --ignore-scripts`


_KEYWORDS = frozenset(
    {"call", "then", "else", "elif", "do", "if", "while", "until", "!", "{", "}",
     "exec", "time", "command", "env"}
)
_ASSIGNMENT = re.compile(r"[A-Za-z_][A-Za-z0-9_]*=")
_PUNCTUATION = set("();<>|&")


def _tokens(line: str) -> list[str]:
    """Shell words of one BUILD line, with punctuation as separate tokens."""
    lexer = shlex.shlex(line, posix=True, punctuation_chars=True)
    lexer.whitespace_split = True
    lexer.commenters = "#"
    try:
        return list(lexer)
    except ValueError:  # unbalanced quote: nothing can be shown to run
        return []


def _join(base: str, target: str) -> str:
    return posixpath.normpath(posixpath.join(base, target.strip('"')))


def _option(words: list[str], names: tuple[str, ...]) -> tuple[str | None, list[str]]:
    """Pull ``--prefix X`` / ``--prefix=X`` out of ``words``."""
    value, rest, i = None, [], 0
    while i < len(words):
        word = words[i]
        if word in names and i + 1 < len(words):
            value, i = words[i + 1], i + 2
            continue
        head, equals, tail = word.partition("=")
        if equals and head in names:
            value = tail
        else:
            rest.append(word)
        i += 1
    return value, rest


def _tsc_events(args: list[str], cwd: str) -> list[Event]:
    if "--noEmit" in args or "--version" in args:
        return [Event("run", cwd)]
    project, _ = _option(args, ("-p", "--project", "-b", "--build"))
    directory = cwd
    if project is not None and not project.startswith("-"):
        target = _join(cwd, project)
        directory = posixpath.dirname(target) if target.endswith(".json") else target
    return [Event("build", directory or ".")]


def _npm_events(args: list[str], cwd: str) -> list[Event]:
    prefix, args = _option(args, ("--prefix", "-C"))
    directory = _join(cwd, prefix) if prefix is not None else cwd
    words = [a for a in args if not a.startswith("-")]
    if not words:
        return []
    verb, rest = words[0], words[1:]
    if verb in ("ci", "install", "i"):
        # `-g` installs a tool elsewhere; `install <pkg>` is a one-off tool.
        if "-g" in args or "--global" in args or rest:
            return []
        return [Event("install", directory, "--ignore-scripts" not in args)]
    if verb in ("run", "run-script") and rest:
        script = rest[0]
        action = "build" if script == "build" or script.startswith("build:") else "run"
        return [Event(action, directory)]
    if verb in ("test", "t", "start"):
        return [Event("run", directory)]
    if verb == "exec" and rest:
        return _tool_events(rest[0], args[args.index(rest[0]) + 1 :], directory)
    return []


def _tool_events(tool: str, args: list[str], cwd: str) -> list[Event]:
    """``npx <tool>`` / ``npm exec -- <tool>``."""
    if tool == "tsc":
        return _tsc_events(args, cwd)
    if tool == "vite" and args[:1] == ["build"]:
        return [Event("build", cwd)]
    return [Event("run", cwd)]


def _command_events(words: list[str], cwd: str, windows: bool, depth: int) -> list[Event]:
    """Events of one simple command (no operators)."""
    # cmd's `if [not] exist PATH command`: the command follows the path.
    if windows and words[:1] == ["if"]:
        rest = words[1:]
        if rest[:1] == ["not"]:
            rest = rest[1:]
        words = rest[2:] if rest[:1] == ["exist"] else rest
    while words and (words[0] in _KEYWORDS or _ASSIGNMENT.match(words[0])):
        words = words[1:]
    if not words:
        return []
    head = posixpath.basename(words[0]).removesuffix(".cmd").removesuffix(".exe")
    args = words[1:]
    if head == "npm":
        return _npm_events(args, cwd)
    if head == "npx":
        _, args = _option(args, ("--prefix",))
        positional = [i for i, a in enumerate(args) if not a.startswith("-")]
        if not positional:
            return []
        return _tool_events(args[positional[0]], args[positional[0] + 1 :], cwd)
    if head == "tsc":
        return _tsc_events(args, cwd)
    if head == "vitest":
        return [Event("run", cwd)]
    if head == "node":
        if args[:1] and args[0] in ("-e", "--eval", "-p", "--version", "-v"):
            return []
        for i, arg in enumerate(args):
            if arg.endswith("typescript/bin/tsc"):
                return _tsc_events(args[i + 1 :], cwd)
        return [Event("run", cwd)]
    if head in ("bash", "sh") and args[:1] == ["-c"] and len(args) > 1:
        return line_events(args[1], cwd, windows=False, depth=depth + 1)
    return []


def line_events(line: str, build_dir: str, *, windows: bool, depth: int = 0) -> list[Event]:
    """Events of one BUILD line.

    The build tool runs each line in a fresh shell that starts in the package
    directory.  In ``sh`` a ``( cd x && ... )`` subshell forgets its ``cd`` on
    exit; ``cmd.exe`` parentheses are only grouping, so there it persists.
    """
    if depth > MAX_SHELL_DEPTH:
        return []
    if windows:
        line = line.replace("\\", "/")
    events: list[Event] = []
    stack = [build_dir]
    pushed: list[str] = []  # pushd / popd
    previous = build_dir  # what `cd -` returns to
    command: list[str] = []

    def flush() -> None:
        nonlocal previous
        if not command:
            return
        words = list(command)
        command.clear()
        while words and words[0] in _KEYWORDS - {"if"}:
            words = words[1:]
        if words[:1] == ["popd"]:
            if pushed:
                stack[-1] = pushed.pop()
            return
        if words[:1] in (["cd"], ["pushd"]):
            if words[0] == "pushd":
                pushed.append(stack[-1])
            targets = [w for w in words[1:] if w.lower() != "/d"]
            if targets:
                before = stack[-1]
                stack[-1] = previous if targets[0] == "-" else _join(before, targets[0])
                previous = before
            return
        events.extend(_command_events(words, stack[-1], windows, depth))

    redirected = False  # the next word is a redirect target, not an argument
    for token in _tokens(line):
        if token and set(token) <= _PUNCTUATION:
            if token.startswith((">", "<")):
                if command and command[-1].isdigit():  # the `2` of `2>&1`
                    command.pop()
                redirected = True
                continue
            flush()
            if not windows:
                for char in token:
                    if char == "(":
                        stack.append(stack[-1])
                    elif char == ")" and len(stack) > 1:
                        stack.pop()
        elif redirected:
            redirected = False
        else:
            command.append(token)
    flush()
    return events


# -- Starlark BUILD files ----------------------------------------------------
#
# A Starlark BUILD is evaluated, not run line by line.  Its `ts_library` rule
# (code/packages/starlark/library-rules/typescript_library.star) installs only
# the package's own directory, then tests it: `deps` orders *builds*, it does
# not install anything.

_STARLARK_FIRST = re.compile(r"(?:load\(|def |[a-z]+_(?:library|binary)\()")
_NODE_RUNNER = re.compile(r"""test_runner\s*=\s*["']node["']""")


def build_events(text: str, build_dir: str, name: str) -> list[Event]:
    """Every event of a whole BUILD file, in execution order."""
    lines = [
        line.strip()
        for line in text.splitlines()
        if line.strip() and not line.strip().startswith("#")
    ]
    if lines and _STARLARK_FIRST.match(lines[0]):
        events = [Event("install", build_dir)]
        if _NODE_RUNNER.search(text):
            events.append(Event("build", build_dir))
        events.append(Event("run", build_dir))
        return events
    windows = name == "BUILD_windows"
    return [
        event
        for line in lines
        for event in line_events(line, build_dir, windows=windows)
    ]


# ---------------------------------------------------------------------------
# package.json: the dependency graph and the plain entry point
# ---------------------------------------------------------------------------


class Manifests:
    """Lazily parsed ``package.json`` files of one snapshot."""

    def __init__(self, snapshot: Snapshot) -> None:
        self.snapshot = snapshot
        self.tracked = frozenset(snapshot.files())
        self._cache: dict[str, dict | None] = {}

    def get(self, directory: str) -> dict | None:
        if directory not in self._cache:
            path = posixpath.join(directory, "package.json")
            data = None
            if path in self.tracked:
                try:
                    data = json.loads(self.snapshot.read(path))
                except (ValueError, RecursionError) as error:
                    raise CheckError(
                        f"{path}: unreadable JSON ({type(error).__name__}: {error})"
                    ) from error
                if not isinstance(data, dict):
                    raise CheckError(f"{path}: not a JSON object")
            self._cache[directory] = data
        return self._cache[directory]

    def file_dependencies(self, directory: str) -> list[str]:
        """Directories named by ``file:`` specifiers, sorted, without repeats."""
        package = self.get(directory) or {}
        found: set[str] = set()
        for section in DEPENDENCY_SECTIONS:
            table = package.get(section)
            if not isinstance(table, dict):
                continue
            for spec in table.values():
                if isinstance(spec, str) and spec.startswith("file:"):
                    found.add(_join(directory, spec[len("file:") :]))
        found.discard(directory)
        return sorted(found)

    def closure(self, directory: str) -> dict[str, list[str]]:
        """``{package: its direct file deps}`` reachable from ``directory``."""
        graph: dict[str, list[str]] = {}
        pending = [directory]
        while pending:
            current = pending.pop()
            if current not in graph:
                graph[current] = self.file_dependencies(current)
                pending.extend(graph[current])
        return graph

    def built_entry(self, directory: str) -> bool:
        """Whether a plain ``import`` of this package needs a build first."""
        package = self.get(directory)
        if package is None:
            return False
        try:
            target = plain_entry(package)
        except RecursionError as error:
            raise CheckError(f"{directory}/package.json: nested too deeply") from error
        if target is None:
            return False
        path = _join(directory, target)
        relative = posixpath.relpath(path, directory)
        first = relative.split("/", 1)[0]
        output = first in OUTPUT_DIRS or first.startswith("dist-")
        return output and path not in self.tracked


def _match_conditions(node: object) -> str | None:
    """Node's rule: the first key, in file order, that applies wins."""
    if isinstance(node, str):
        return node
    if isinstance(node, list):
        for item in node:
            found = _match_conditions(item)
            if found is not None:
                return found
        return None
    if isinstance(node, dict):
        for key, value in node.items():
            if key in PLAIN_CONDITIONS:
                found = _match_conditions(value)
                if found is not None:
                    return found
    return None


def plain_entry(package: Mapping) -> str | None:
    """The file ``import "name"`` resolves to under plain Node, if declared.

    ``exports`` hides ``main``.  Its ``"."`` entry may be written directly
    (``"exports": "./x.js"`` or a bare condition object) or under ``"."``.
    """
    exports = package.get("exports")
    if exports is not None:
        if isinstance(exports, dict) and any(k.startswith(".") for k in exports):
            exports = exports.get(".")
        return _match_conditions(exports)
    main = package.get("main")
    return main if isinstance(main, str) else None


# ---------------------------------------------------------------------------
# The rules
# ---------------------------------------------------------------------------


def _reaches(graph: Mapping[str, list[str]], start: str, goal: str) -> bool:
    seen, pending = set(), [start]
    while pending:
        current = pending.pop()
        if current == goal:
            return True
        if current not in seen:
            seen.add(current)
            pending.extend(graph.get(current, ()))
    return False


def check_build(build: str, manifests: Manifests) -> list[Violation]:
    """Apply every rule to one BUILD file."""
    consumer = posixpath.dirname(build)
    graph = manifests.closure(consumer)
    dependencies = sorted(d for d in graph if d != consumer)
    if not dependencies:
        return []
    events = build_events(
        manifests.snapshot.read(build), consumer, posixpath.basename(build)
    )

    installed: dict[str, int] = {}  # directory -> index of first install
    built: dict[str, int] = {}
    own_step: int | None = None  # first own install, build or run
    own_load: int | None = None  # first own build or run: code gets loaded
    for index, event in enumerate(events):
        where = event.directory
        if event.action == "install":
            installed.setdefault(where, index)
            scripts = (manifests.get(where) or {}).get("scripts")
            if event.scripts and isinstance(scripts, dict) and "prepare" in scripts:
                built.setdefault(where, index)
        elif event.action == "build":
            built.setdefault(where, index)
        if where == consumer:
            own_step = index if own_step is None else own_step
            if event.action != "install" and own_load is None:
                own_load = index

    violations: list[Violation] = []
    for dependency in dependencies:
        if manifests.get(dependency) is None:
            violations.append(Violation(build, "unresolved-dependency", dependency))
            continue
        if dependency not in installed:
            violations.append(Violation(build, "missing-install", dependency))
        elif own_step is not None and installed[dependency] > own_step:
            violations.append(Violation(build, "late-install", dependency))
        if manifests.built_entry(dependency):
            when = built.get(dependency)
            if when is None or (own_load is not None and when > own_load):
                violations.append(Violation(build, "unbuilt-entry", dependency))

    for dependent in dependencies:
        for dependency in graph[dependent]:
            if (
                dependency != consumer
                and dependent in installed
                and dependency in installed
                and installed[dependent] < installed[dependency]
                and not _reaches(graph, dependency, dependent)  # cycles: no order
            ):
                violations.append(
                    Violation(build, "install-order", f"{dependent}>{dependency}")
                )
    return violations


def find_violations(snapshot: Snapshot) -> list[Violation]:
    """Every violation in the snapshot, sorted."""
    manifests = Manifests(snapshot)
    violations: list[Violation] = []
    for path in sorted(manifests.tracked):
        directory, name = posixpath.split(path)
        if (
            name in BUILD_NAMES
            and path.startswith(CONSUMER_ROOTS)
            and manifests.get(directory) is not None
        ):
            violations.extend(check_build(path, manifests))
    return sorted(violations)


# ---------------------------------------------------------------------------
# The ratchet
# ---------------------------------------------------------------------------


def shard_path(consumer: str) -> str:
    """``code/packages/typescript/x`` -> ``<BASELINE_DIR>/packages--typescript--x.json``."""
    return f"{BASELINE_DIR}/{consumer.removeprefix('code/').replace('/', '--')}.json"


def shard_text(consumer: str, keys: Iterable[str]) -> str:
    data = {"schema": 1, "consumer": consumer, "violations": sorted(keys)}
    return json.dumps(data, indent=2) + "\n"


def load_baseline(snapshot: Snapshot) -> set[tuple[str, str]]:
    """``{(consumer, key)}`` from every shard; malformed shards are errors."""
    entries: set[tuple[str, str]] = set()
    for path in sorted(snapshot.files()):
        if not (path.startswith(BASELINE_DIR + "/") and path.endswith(".json")):
            continue
        try:
            data = json.loads(snapshot.read(path))
            consumer, keys = data["consumer"], data["violations"]
            valid = (
                data["schema"] == 1
                and isinstance(consumer, str)
                and shard_path(consumer) == path
                and isinstance(keys, list)
                and bool(keys)
                and all(isinstance(k, str) for k in keys)
                and keys == sorted(set(keys))
            )
        except (ValueError, RecursionError, KeyError, TypeError, AttributeError):
            valid = False
        if not valid:
            raise CheckError(
                f"{path}: a shard is {{schema: 1, consumer, violations}} with a "
                "non-empty sorted list, in the file named after its consumer. "
                f"Do not merge shards by hand; regenerate with: {REGENERATE}"
            )
        entries.update((consumer, key) for key in keys)
    return entries


def ratchet(
    violations: Iterable[Violation],
    baseline: set[tuple[str, str]],
    base: set[tuple[str, str]] | None = None,
) -> list[str]:
    """Messages for every way the baseline and reality disagree.

    ``base`` is the baseline at the base ref, or None when that ref has no
    baseline yet (the change that introduces the gate).
    """
    current = {(v.consumer, v.key) for v in violations}
    problems = [f"NEW {c}: {k}" for c, k in sorted(current - baseline)]
    problems += [
        f"STALE {c}: {k} no longer happens; delete it from {shard_path(c)}"
        for c, k in sorted(baseline - current)
    ]
    if base is not None:
        problems += [
            f"GREW {c}: {k} is not in the baseline at the base ref; fix the BUILD"
            for c, k in sorted(baseline - base)
        ]
    return problems


# ---------------------------------------------------------------------------
# The boundary: the only code that touches the host
# ---------------------------------------------------------------------------


def _git(root: Path, *args: str) -> bytes:
    try:
        return subprocess.run(
            ["git", *args], cwd=root, check=True, capture_output=True
        ).stdout
    except (OSError, subprocess.CalledProcessError) as error:
        raise CheckError(f"git {' '.join(args)} failed in {root}") from error


class GitTree:
    """The tracked files of a checkout, as they are on disk."""

    def __init__(self, root: Path) -> None:
        self.root = root

    def files(self) -> list[str]:
        out = _git(self.root, "ls-files", "-z").decode("utf-8", "replace")
        # A file deleted but not yet staged is not part of the tree any more.
        return [f for f in out.split("\0") if f and (self.root / f).exists()]

    def read(self, path: str) -> str:
        target = self.root / path
        if target.is_symlink():  # could point outside the checkout
            raise CheckError(f"{path}: symlinks are not read")
        with target.open("rb") as handle:
            data = handle.read(MAX_FILE_BYTES + 1)
        if len(data) > MAX_FILE_BYTES:
            raise CheckError(f"{path}: larger than {MAX_FILE_BYTES} bytes")
        return data.decode("utf-8", "replace")


class GitRef:
    """The baseline shards as of a commit."""

    def __init__(self, root: Path, ref: str) -> None:
        if ref.startswith("-"):
            raise CheckError(f"bad ref {ref!r}")
        self.root, self.ref = root, ref
        _git(root, "rev-parse", "--verify", "--quiet", f"{ref}^{{commit}}")

    def files(self) -> list[str]:
        out = _git(self.root, "ls-tree", "-r", "-z", "--name-only", self.ref,
                   "--", BASELINE_DIR)
        return [f for f in out.decode("utf-8", "replace").split("\0") if f]

    def has(self, path: str) -> bool:
        """Whether the commit contains ``path``."""
        return bool(_git(self.root, "ls-tree", "--name-only", self.ref, "--", path))

    def read(self, path: str) -> str:
        return _git(self.root, "show", f"{self.ref}:{path}").decode("utf-8", "replace")


def advice(problems: Iterable[str]) -> list[str]:
    """What the author should run, chosen by the kinds of problem present."""
    found = {problem.split(" ", 1)[0] for problem in problems}
    lines = []
    if found & {"NEW", "GREW"}:
        lines.append(
            "NEW/GREW: fix the BUILD file (install every file: dependency leaf "
            "first; build the ones reported as unbuilt-entry). Do not baseline "
            "them: CI rejects a baseline that grows."
        )
    if "STALE" in found:
        after = " (after fixing the NEW findings)" if "NEW" in found else ""
        lines.append(f"STALE: regenerate the baseline{after}, then commit it: {REGENERATE}")
    lines.append(
        "Rules: code/specs/CI-S24-typescript-file-dependency-install-order.md"
    )
    return lines


_CONTROL = re.compile(r"[\x00-\x1f\x7f-\x9f\u2028\u2029]")


def printable(text: str) -> str:
    """``text`` made safe for a CI log.

    Paths and ``file:`` specifiers come from the pull request.  A newline in
    one would start a line of the attacker's choosing, and GitHub Actions
    obeys lines that begin with ``::`` (and ``##[`` anywhere in a line).
    """
    escaped = _CONTROL.sub(lambda m: m[0].encode("unicode_escape").decode(), text)
    return escaped.replace("##[", "##\\[")


def refuse_symlinks(root: Path) -> None:
    """Raise before a write could leave the checkout through a symlink.

    Git can commit symlinks.  If the baseline directory, one of its parents or
    a shard is one, rewriting the baseline would delete or overwrite whatever
    it points at.  ``is_symlink`` looks at the link itself (``lstat``).
    """
    path = root
    for part in BASELINE_DIR.split("/"):
        path = path / part
        if path.is_symlink():
            raise CheckError(f"{path}: is a symlink; nothing was written")
        if path.exists() and not path.is_dir():
            raise CheckError(f"{path}: is not a directory; nothing was written")
    for shard in path.glob("*.json"):
        if shard.is_symlink() or not shard.is_file():
            raise CheckError(f"{shard}: is not a regular file; nothing was written")


def write_baseline(root: Path, violations: Iterable[Violation]) -> None:
    refuse_symlinks(root)  # all of it, before the first write or unlink
    grouped: dict[str, set[str]] = {}
    for violation in violations:
        grouped.setdefault(violation.consumer, set()).add(violation.key)
    directory = root / BASELINE_DIR
    directory.mkdir(parents=True, exist_ok=True)
    wanted = {shard_path(c): shard_text(c, keys) for c, keys in grouped.items()}
    for old in directory.glob("*.json"):
        if f"{BASELINE_DIR}/{old.name}" not in wanted:
            old.unlink()
    for path, text in wanted.items():
        (root / path).write_text(text, encoding="utf-8")


def main(
    argv: list[str] | None = None,
    out: TextIO | None = None,
    err: TextIO | None = None,
) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[2])
    parser.add_argument("--base-ref", help="fail if the baseline grew since REF")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--report", action="store_true", help="print every violation")
    mode.add_argument("--write-baseline", action="store_true",
                      help="regenerate the shards from the current violations")
    args = parser.parse_args(argv)
    out = out or sys.stdout
    err = err or sys.stderr

    try:
        tree = GitTree(args.root)
        violations = find_violations(tree)
        counts = Counter(v.kind for v in violations)
        summary = ", ".join(f"{k} {counts[k]}" for k in KINDS)
        if args.report:
            for violation in violations:
                line = f"{violation.build}: {violation.kind} {violation.subject}"
                print(printable(line), file=out)
            print(f"{len(violations)} violation(s): {summary}", file=out)
            return 0
        if args.write_baseline:
            write_baseline(args.root, violations)
            print(f"baseline written: {summary}", file=out)
            print(f"`git add {BASELINE_DIR}`: only tracked shards are read", file=out)
            return 0
        base = None
        if args.base_ref:
            ref = GitRef(args.root, args.base_ref)
            # No gate at the ref: this change introduces it.  With the gate
            # there, an empty baseline is a real baseline: nothing may be added.
            base = load_baseline(ref) if ref.has(GATE_SCRIPT) else None
        problems = ratchet(violations, load_baseline(tree), base)
    except CheckError as error:
        print(printable(f"check_ts_file_deps: {error}"), file=err)
        return 2
    if problems:
        print(f"check_ts_file_deps: {len(problems)} problem(s)", file=err)
        for problem in problems:
            print(printable(f"  {problem}"), file=err)
        for line in advice(problems):
            print(line, file=err)
        return 1
    print(f"check_ts_file_deps: ok (baselined: {summary})", file=out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
