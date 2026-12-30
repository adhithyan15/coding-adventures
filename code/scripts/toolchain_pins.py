#!/usr/bin/env python3
"""Keep every toolchain version exact, and keep CI agreeing with mise.toml.

Why this exists
===============

A CI result is only worth caching (or trusting at all) if the same commit
always builds with the same compiler. A workflow that says
``python-version: '3.13'`` or ``toolchain: stable`` silently takes whatever
upstream released last night, so a commit that was green yesterday can turn red
today with no change in the repository. The cure is boring: every version is
exact, and there is one place to change it.

The one place
=============

::

    mise.toml [tools]                      what a developer installs locally
    code/specs/data/toolchain-pins.json    CI-only tools mise does not manage,
                                           and the few deliberate exceptions

Every ``with:`` input in ``.github/workflows/*.yml`` that names a toolchain
version is mapped to one of those entries:

====================================  =====================  ===============
workflow input                        action                 canonical name
====================================  =====================  ===============
``go-version``                        actions/setup-go       ``go``
``python-version``                    actions/setup-python   ``python``
``node-version``                      actions/setup-node     ``node``
``ruby-version``                      ruby/setup-ruby        ``ruby``
``ghc-version`` / ``cabal-version``   haskell-actions/setup  ``ghc`` / ``cabal``
``sdk``                               dart-lang/setup-dart   ``dart``
``version``                           local setup-uv         ``uv``
``toolchain``                         local rust-toolchain   ``rust``
``elixir-version`` / ``otp-version``  erlef/setup-beam       pins.json
``flutter-version``                   subosito/flutter-action pins.json
``dotnet-version``                    actions/setup-dotnet   pins.json
====================================  =====================  ===============

A value that differs from its canonical version must be listed, with a reason,
in ``deviations`` in the pins file (for example a matrix that deliberately tests
Python 3.10, or a release workflow that ships with an older Rust). A deviation
must still be exact, and an entry that no longer matches anything is an error,
so the list cannot quietly rot.

Shell steps are checked too. ``rustup run stable``, ``+stable``, an undated
``nightly`` and an unversioned ``gem install bundler`` all float, so they are
rejected in workflows, in ``code/scripts/**/*.sh`` and in every BUILD file.

Rust inside ``run:`` scripts
----------------------------

A ``run:`` script can choose a compiler without any action, so every ``run:``
in a workflow (and in every composite action the repository tracks) is read
command by command. Each toolchain it names must be the pinned version, the
dated nightly, or ``RUST_VERSION`` (whose values are checked):

====================================  =========================================
command                               what must be pinned
====================================  =========================================
``rustup default X``                  ``X``
``rustup toolchain install X ...``    every ``X`` (also ``update``, ``install``)
``rustup override set X``             ``X``
``rustup run X cmd``                  ``X``
``--toolchain X``                     ``X``
``cargo +X`` / ``rustc +X``           ``X``
``RUSTUP_TOOLCHAIN=X`` (or ``env:``)  ``X``
====================================  =========================================

``RUST_VERSION`` may be written ``${{ env.RUST_VERSION }}`` anywhere, but the
shell spellings only where that shell runs the step: ``$RUST_VERSION`` in sh,
``$env:RUST_VERSION`` in PowerShell, ``%RUST_VERSION%`` in cmd. (PowerShell
reads ``$RUST_VERSION`` as an unset local, leaving a bare ``rustup default``.)
A name the checker cannot know (``$VERSION``, ``$(cat file)``, a matrix
expression) is a finding: fail closed. A different exact version needs a
deviation whose ``input`` is ``rustup``.

``RUST_VERSION`` is only trustworthy if no step rewrites it while the job runs.
``echo RUST_VERSION=stable >> $GITHUB_ENV`` beats the checked ``env:`` value,
so writing it (or ``RUSTUP_TOOLCHAIN``) there is rejected, and a job that
selects its compiler from ``RUST_VERSION`` may not have earlier steps that
touch ``GITHUB_ENV`` at all: what they write cannot be decided from the text.

A script may only *read* those two variables: assigning one (``RUST_VERSION=x``,
``read``, ``for``) would change what the later words mean. The rustup installer
(``rustup-init``, ``sh.rustup.rs``) must be given ``--default-toolchain`` in the
same command (pipeline).

Shells disagree about comments, continuations and redirections, and the checker
does not know which one will run a script. Where they differ it reads the text
more than one way and reports whatever any reading selects.

This reads text; it does not run a shell. It cannot see: a program started by
``run:`` that itself calls rustup or writes ``GITHUB_ENV``; a command, variable
name or option assembled at run time (``$RUSTUP default``, ``eval``, base64);
a ``rust-toolchain`` file written by a script; a command held in a matrix or
``env:`` value and expanded into part of a script; or what a third-party action
does. In particular a third-party action, or a name built at run time, can put
``RUSTUP_TOOLCHAIN`` in ``GITHUB_ENV`` for later plain ``cargo`` steps.

How workflows are read
======================

YAML has many ways to write one thing. ``uses : x``, ``"uses": x``,
``- {uses: x}``, a block scalar, an anchor or a tag all run the same step, and
a scanner that matches lines of text misses some of them without a word. So the
workflow is parsed with a real YAML parser and the check walks what GitHub
would see. It walks the parser's *nodes* rather than ``yaml.safe_load``'s
objects because a node keeps two things the objects lose: its line number, for
the error message, and the text as written (``3.10`` stays ``3.10`` instead of
becoming the number 3.1).

An input that belongs to one action (``toolchain``, uv's ``version``, Dart's
``sdk``) is read only from that step's ``with:``; the same word under ``env:``
reaches nothing.

Dependency: this needs PyYAML, as ``check_release_workflow_actions.py`` does.
Nothing in the repository installs it; the ``contracts`` CI job runs both with
the runner image's system ``python3``, which ships it.
"""

from __future__ import annotations

import argparse
import json
import posixpath
import re
import subprocess
import sys
from collections.abc import Iterable, Iterator
from dataclasses import dataclass
from pathlib import Path

import tomllib
import yaml

REPO_ROOT = Path(__file__).resolve().parents[2]
MISE_TOML = Path("mise.toml")
PINS_JSON = Path("code/specs/data/toolchain-pins.json")
WORKFLOWS = Path(".github/workflows")

# How our own actions are spelled when referred to as if they were somebody
# else's: `owner/repo/path@ref` reaches the same code as `./path`.
REPOSITORY = "adhithyan15/coding-adventures"

# Our own composite actions, which replaced third-party Rust and uv setup actions.
RUST_ACTION = "./.github/actions/rust-toolchain"
UV_ACTION = "./.github/actions/setup-uv"

# (workflow input key, action that owns it or None for "any") -> canonical name.
# `None` covers inputs that also appear in a job's `strategy.matrix`, where the
# value is not inside the step that consumes it.
INPUTS: dict[tuple[str, str | None], str] = {
    ("go-version", None): "go",
    ("python-version", None): "python",
    ("node-version", None): "node",
    ("ruby-version", None): "ruby",
    ("ghc-version", None): "ghc",
    ("cabal-version", None): "cabal",
    ("elixir-version", None): "elixir",
    ("otp-version", None): "erlang",
    ("flutter-version", None): "flutter",
    ("dotnet-version", None): "dotnet",
    ("sdk", "dart-lang/setup-dart"): "dart",
    ("version", UV_ACTION): "uv",
    ("toolchain", RUST_ACTION): "rust",
}

# Actions that install a toolchain and float unless given an explicit version.
REQUIRED_INPUT = {
    RUST_ACTION: "toolchain",
    UV_ACTION: "version",
}

# An exact version: dotted numbers (two or more parts), optionally a
# pre-release/OTP suffix mise uses, e.g. `1.18.4-otp-27`.
EXACT = re.compile(r"^\d+(?:\.\d+)+(?:-otp-\d+)?$")
# Tools whose upstream publishes x.y.z releases: x.y alone is a range.
NEEDS_PATCH = {"go", "python", "node", "ruby", "rust", "dart", "ghc", "uv",
               "lua", "elixir", "erlang", "flutter", "dotnet", "kotlin"}
DATED_NIGHTLY = re.compile(r"^nightly-\d{4}-\d{2}-\d{2}$")

FLOATING_SHELL = [
    (re.compile(r"rustup\s+run\s+stable\b"),
     ("`rustup run stable` runs the floating stable channel; call `cargo` "
     "(the pinned default toolchain) instead")),
    (re.compile(r"(?:cargo|rustc|rustup)\s+\+stable\b"),
     "`+stable` selects the floating stable channel"),
    (re.compile(r"\+nightly(?!-\d{4}-\d{2}-\d{2})\b"),
     "`+nightly` floats; name the dated nightly from toolchain-pins.json"),
    (re.compile(r"rustup\s+toolchain\s+install\s+(?:stable|nightly(?!-\d))\b"),
     "installing an undated channel floats; install the pinned version"),
    (re.compile(r"gem\s+install\s+bundler(?![^\n]*(?:--version|-v)\s+\d)"),
     "`gem install bundler` without `--version` floats"),
]

# The one expression a Rust `toolchain:` input may use: the variable whose
# literal values are checked below. Any other could resolve to any version.
RUST_VERSION_EXPRESSION = re.compile(r"\$\{\{\s*env\.RUST_VERSION\s*\}\}")


# ── Patterns for `run:` scripts ──────────────────────────────────────

# Programs that accept a `+toolchain` first argument.
RUSTUP_PROXIES = {"cargo", "rustc", "rustdoc", "rustfmt", "cargo-clippy", "cargo-fmt",
                  "cargo-miri", "rust-analyzer", "rustup"}
# A `+X` that can only be a toolchain, whatever program precedes it, so that
# `"$CARGO" +beta` is still seen.
CHANNEL_ARGUMENT = re.compile(r"^\+(?:stable|beta|nightly|\d+\.\d+)(?:[.-]|$)")
# Options of `rustup toolchain install` whose next word is their value.
VALUE_OPTIONS = {"--profile", "--component", "-c", "--target", "-t"}
# `-x86_64-unknown-linux-gnu` and the like, after a pinned version.
HOST_TRIPLE = r"(?:-(?:x86_64|i686|aarch64|arm\w*)(?:-[a-z0-9_]+){2,3})?"
# The spellings of "read RUST_VERSION", after `normalise` has been applied:
# the expression is substituted by GitHub itself; the others depend on a shell.
RUST_VERSION_EXPRESSION_WORD = "\u00a7env.RUST_VERSION\u00a7"
SHELL_RUST_VERSION_WORDS = {
    "bash": "$RUST_VERSION", "sh": "$RUST_VERSION",
    "pwsh": "$env:RUST_VERSION", "powershell": "$env:RUST_VERSION",
    "cmd": "%RUST_VERSION%",
}
# `RUSTUP_TOOLCHAIN=x`, `$env:RUSTUP_TOOLCHAIN = "x"`, but not `==`.
RUSTUP_ASSIGNMENT = re.compile(
    r"""RUSTUP_TOOLCHAIN["'}]?[ \t]*=(?!=)[ \t]*["']?([^\s"';&|)]*)""", re.IGNORECASE)
# Every way of naming the file that carries variables to later steps.
GITHUB_ENV_REFERENCE = re.compile(
    r"GITHUB_ENV|github\s*(?:\.\s*env\b|\[\s*[\"']?env)|::set-env|exportVariable",
    re.IGNORECASE)
COMPILER_VARIABLE = re.compile(r"RUST_VERSION|RUSTUP_TOOLCHAIN", re.IGNORECASE)
# The same names where a script does something other than read them. A read is
# `$X`, `$env:X`, `%X%` or an expression's `env.X`, none followed by `=`; and
# `RUSTUP_TOOLCHAIN=value` is judged by its value (RUSTUP_ASSIGNMENT).
VARIABLE_WRITE = re.compile(
    r"(?<![$%.\w])(?<!\$env:)RUST_VERSION(?!\w)"
    r"|(?<![$%.\w])(?<!\$env:)RUSTUP_TOOLCHAIN(?![\w=]|[\"'}]?[ \t]*=)"
    r"|(?:\$|\$env:)RUST_VERSION[ \t]*:?=(?!=)"
    # PowerShell also assigns with `+=` and friends, and several at once.
    r"|\$env:(?:RUST_VERSION|RUSTUP_TOOLCHAIN)[ \t]*(?:[-+*/%]|\?\?)="
    r"|\$env:(?:RUST_VERSION|RUSTUP_TOOLCHAIN)[ \t]*,[ \t]*\$[^;=]*=(?!=)"
    r"|,[ \t]*\$env:(?:RUST_VERSION|RUSTUP_TOOLCHAIN)[^;=\"']*=(?!=)", re.IGNORECASE)
# Ways of fetching or starting the rustup installer, which defaults to stable.
INSTALLER = re.compile(r"rustup-init|(?:sh|win)\.rustup\.rs|static\.rust-lang\.org/rustup",
                       re.IGNORECASE)

# `$(command -v rustup)`, `` `which rustup` `` and `(Get-Command rustup).Source`
# all mean the program they look up.
PROGRAM_LOOKUP = re.compile(
    r"(?:\$\(|\(|`)\s*(?:command\s+-v|which|type\s+-[pP]|Get-Command)\s+([^\s()`]+)\s*"
    r"(?:\)(?:\.(?:Source|Path))?|`)", re.IGNORECASE)
# A backstop for spellings of the program that the word-by-word reading misses
# (`$RUSTUP default stable`): a floating channel after a rustup verb, in a
# script that mentions rustup at all.
FLOATING_CHANNEL = re.compile(
    r"(?<![\w-])(?:default|toolchain\s+(?:install|add|update)|override\s+(?:set|add))"
    r"\s+(stable|beta|nightly)(?![-\w])")
# YAML aliases and merge keys copy one node into another, and copies of copies
# grow exponentially: twenty lines can ask for millions of pairs. The largest
# real workflow needs tens of thousands, so this leaves ample room.
MAX_NODE_VISITS = 200_000


class PinError(Exception):
    """The repository's toolchain pins are inconsistent."""


@dataclass(frozen=True)
class Finding:
    path: str
    line: int
    message: str

    def __str__(self) -> str:
        return f"{self.path}:{self.line}: {self.message}"


@dataclass(frozen=True)
class Pins:
    canonical: dict[str, str]
    nightly: str
    bundler: str
    deviations: frozenset[tuple[str, str, str]]


# ── Loading the sources of truth ─────────────────────────────────────


def load_pins(root: Path) -> tuple[Pins, list[Finding]]:
    """Merge mise.toml and toolchain-pins.json into one canonical table."""

    findings: list[Finding] = []
    mise = tomllib.loads((root / MISE_TOML).read_text(encoding="utf-8"))
    tools = mise.get("tools", {})
    canonical: dict[str, str] = {}
    for name, value in tools.items():
        if not isinstance(value, str):
            findings.append(Finding(str(MISE_TOML), 0, f"{name}: version must be a string"))
            continue
        problem = exactness_problem(name, value)
        if problem:
            findings.append(Finding(str(MISE_TOML), 0, f"{name} = {value!r}: {problem}"))
        canonical[name] = value

    data = json.loads((root / PINS_JSON).read_text(encoding="utf-8"))
    if data.get("schema_version") != 1:
        raise PinError(f"{PINS_JSON}: unsupported schema_version")
    for name, value in data.get("ci_only", {}).items():
        if name in canonical:
            findings.append(Finding(str(PINS_JSON), 0,
                                    f"{name} is pinned in both mise.toml and ci_only; keep one"))
            continue
        problem = exactness_problem(name, value)
        if problem:
            findings.append(Finding(str(PINS_JSON), 0, f"{name} = {value!r}: {problem}"))
        canonical[name] = value

    nightly = data.get("rust_nightly", "")
    if not DATED_NIGHTLY.match(nightly):
        findings.append(Finding(str(PINS_JSON), 0, "rust_nightly must be nightly-YYYY-MM-DD"))
    bundler = data.get("bundler", "")
    if not EXACT.match(bundler):
        findings.append(Finding(str(PINS_JSON), 0, "bundler must be an exact version"))

    deviations = set()
    for entry in data.get("deviations", []):
        if not entry.get("reason"):
            findings.append(Finding(str(PINS_JSON), 0,
                                    f"deviation {entry!r} needs a reason"))
        deviations.add((entry["file"], entry["input"], entry["value"]))
    return Pins(canonical, nightly, bundler, frozenset(deviations)), findings


def exactness_problem(name: str, value: str) -> str | None:
    if not EXACT.match(value):
        return "not an exact version (no latest/stable/lts or ranges)"
    if name in NEEDS_PATCH and value.split("-")[0].count(".") < 2:
        return "missing the patch component, so it is a range"
    return None


def canonical_for(name: str, value: str, pins: Pins) -> str | None:
    """Map a canonical name to the form a workflow input writes it in."""

    wanted = pins.canonical.get(name)
    if wanted is None:
        return None
    if name == "elixir":
        # mise spells it `1.18.4-otp-27`; setup-beam takes `1.18.4`.
        return wanted.split("-otp-")[0]
    return wanted


# ── Reading workflows ────────────────────────────────────────────────


@dataclass(frozen=True)
class Input:
    line: int
    key: str
    value: str


def parse_workflow(text: str) -> yaml.Node | None:
    """The node tree of a workflow, refusing anything ``safe_load`` refuses.

    Constructing the document is what rejects unknown tags and applies merge
    keys (``<<: *name``) to the nodes we then walk. Applying them is also the
    step that can take forever, so their cost is measured first.
    """

    loader = yaml.SafeLoader(text)
    try:
        node = loader.get_single_node()
        if node is not None:
            check_expansion(node)
            loader.construct_document(node)
        return node
    finally:
        loader.dispose()


def check_expansion(root: yaml.Node) -> None:
    """Refuse a document that expands past ``MAX_NODE_VISITS`` nodes.

    The expanded size of a node is one plus the sizes of its children, where a
    child reached through an alias (or ``<<: *name``) is counted *each time*.
    Both PyYAML's merging and our walk over jobs and steps cost at most that.
    Each node's size is computed once and reused, so measuring stays cheap even
    when the expansion would not be. A node that contains itself has no finite
    size. The stack is explicit, so deep nesting cannot overflow Python's.
    """

    def parts(node: yaml.Node) -> list[yaml.Node]:
        if isinstance(node, yaml.MappingNode):
            return [part for pair in node.value for part in pair]
        return node.value if isinstance(node, yaml.SequenceNode) else []

    sizes: dict[int, int] = {}
    entered: set[int] = set()
    stack: list[tuple[yaml.Node, bool]] = [(root, False)]
    while stack:
        node, ready = stack.pop()
        if not ready:
            if id(node) not in entered:
                entered.add(id(node))
                stack.append((node, True))
                stack.extend((part, False) for part in parts(node))
            continue
        # A child not yet measured contains this very node.
        # Text weighs too: a long script aliased many times is read each time.
        weight = 1 + (len(node.value) // 100 if isinstance(node, yaml.ScalarNode) else 0)
        sizes[id(node)] = weight + sum(
            sizes.get(id(part), MAX_NODE_VISITS) for part in parts(node))
        if sizes[id(node)] > MAX_NODE_VISITS:
            raise ValueError(f"aliases and merge keys (`<<`) expand past {MAX_NODE_VISITS} "
                             "nodes; write the values out")


def mapping(node: yaml.Node | None) -> dict[str, yaml.Node]:
    """``key -> value node`` of a mapping (the last duplicate wins)."""

    if not isinstance(node, yaml.MappingNode):
        return {}
    return {k.value: v for k, v in node.value if isinstance(k, yaml.ScalarNode)}


def items(node: yaml.Node | None) -> list[yaml.Node]:
    return node.value if isinstance(node, yaml.SequenceNode) else []


def text_of(node: yaml.Node | None) -> str:
    """A scalar as written; empty for a missing, null or non-scalar node."""

    if not isinstance(node, yaml.ScalarNode) or node.tag.endswith(":null"):
        return ""
    return node.value.strip()


def scalar_inputs(root: yaml.Node | None) -> Iterator[Input]:
    """Every ``key: scalar`` (or list of scalars) anywhere, in file order.

    This is what reaches matrix cells, ``env:`` blocks and the inputs of
    reusable workflows, none of which belong to a particular step. Each node is
    visited once, so an alias (even a self-referencing one) cannot loop.
    """

    pending, seen = [root], set()
    while pending:
        node = pending.pop()
        if node is None or id(node) in seen:
            continue
        seen.add(id(node))
        if isinstance(node, yaml.SequenceNode):
            pending.extend(reversed(node.value))
        if not isinstance(node, yaml.MappingNode):
            continue
        for key, value in node.value:
            for leaf in items(value) or [value]:
                if isinstance(key, yaml.ScalarNode) and text_of(leaf):
                    yield Input(leaf.start_mark.line + 1, key.value, text_of(leaf))
        pending.extend(reversed([value for _, value in node.value]))


def local_path(path: str) -> str:
    """A repository path as the most forgiving runner would resolve it.

    Windows runners accept ``\\`` for ``/``, ignore case, and drop trailing
    dots and spaces from each part of a path.
    """

    parts = path.replace("\\", "/").split("/")
    cleaned = [part if part in (".", "..") else part.rstrip(". ") for part in parts]
    return posixpath.normpath("/".join(cleaned).lstrip("/")).lower()


def action_name(uses: str) -> str:
    """One name for every way of writing the same action.

    A local action is a path, so ``./a//b``, ``./a/./b``, ``.\\a\\b`` and ``./A/B``
    are all ``./a/b``. A remote one is ``owner/repo[/path]@ref``; GitHub ignores
    the case of owner and repository. A remote reference to *this* repository is
    one of our local actions under another name, at whatever ref.
    """

    name = uses.strip()
    if name.replace("\\", "/").startswith("./"):
        local = "./" + local_path(name.replace("\\", "/")[2:])
        # A checkout into a subdirectory puts our actions one level down.
        for ours in (RUST_ACTION, UV_ACTION):
            if local.endswith(ours[1:]):
                return ours
        return local
    name = name.replace("\\", "/").partition("@")[0].rstrip("/").lower()
    owner, repo, *rest = [*name.split("/"), "", ""]
    if f"{owner}/{repo}" == REPOSITORY and any(rest):
        return "./" + local_path("/".join(rest))
    return name


def check_workflow(path: str, text: str, pins: Pins,
                   seen_deviations: set[tuple[str, str, str]]) -> Iterator[Finding]:
    """A workflow, or one of our composite actions (which have steps too)."""

    try:
        root = parse_workflow(text)
    # PyYAML raises assorted built-in errors for malformed tags (`!!bool x`,
    # `!!int ""`), and every one of them means "cannot check this file".
    except Exception as error:  # noqa: BLE001 - fail closed, report the file
        mark = getattr(error, "problem_mark", None)
        yield Finding(path, mark.line + 1 if mark else 0,
                      f"cannot parse this workflow: {' '.join(str(error).split())}")
        return

    # Inputs that mean the same thing wherever they are written.
    for entry in scalar_inputs(root):
        # Workflow-level env such as `RUST_VERSION: "1.97.0"` feeds `${{ env.* }}`.
        # Windows treats environment names without regard to case.
        if entry.key.upper() == "RUST_VERSION":
            yield from check_value(path, entry, "rust", pins, seen_deviations)
        # rustup obeys this variable over every default and toolchain file.
        if entry.key.upper() == "RUSTUP_TOOLCHAIN" and not (
                RUST_VERSION_EXPRESSION.fullmatch(entry.value)):
            yield from check_toolchain_word(path, entry, pins, seen_deviations)
        name = INPUTS.get((entry.key, None))
        # An expression is resolved from a matrix or env value; those literals
        # are checked where they are written (matrix keys share the input's name).
        if name and not entry.value.startswith("${{"):
            yield from check_value(path, entry, name, pins, seen_deviations)

    # Inputs that belong to one action, read from that step's `with:`.
    document = mapping(root)
    jobs = [mapping(node) for node in mapping(document.get("jobs")).values()]
    # A composite action keeps its steps under `runs:` and behaves like a job.
    if "runs" in document:
        jobs.append(mapping(document.get("runs")))
    for job in jobs:
        steps = items(job.get("steps"))
        # `defaults.run.shell` runs for every `run:` step that names no shell.
        for scope in (document, job):
            shell = mapping(mapping(scope.get("defaults")).get("run")).get("shell")
            if text_of(shell):
                known = version_is_defined((job.get("env"), document.get("env")))
                accepted = version_words(None, known)
                yield from check_run(path, shell, accepted, pins, seen_deviations)
        # A whole `env:` computed at run time can set RUSTUP_TOOLCHAIN unseen.
        for env in [document.get("env"), job.get("env"),
                    *(mapping(step).get("env") for step in steps)]:
            if text_of(env):
                yield Finding(path, env.start_mark.line + 1,
                              "an `env:` that is an expression cannot be checked")
        for step_node in steps:
            step = mapping(step_node)
            action = action_name(text_of(step.get("uses")))
            options = mapping(step.get("with"))
            required = REQUIRED_INPUT.get(action)
            uses = text_of(step.get("uses")).replace("\\", "/")
            if required and not uses.startswith("./"):
                yield Finding(path, step_node.start_mark.line + 1,
                              f"use {action} by its local path; a ref may run other code")
            if required and not text_of(options.get(required)):
                yield Finding(path, step_node.start_mark.line + 1,
                              f"{action} without `{required}:` installs a floating version")
            scopes = (step.get("env"), job.get("env"), document.get("env"))
            defined = version_is_defined(scopes)
            for scope in scopes:
                value = mapping(scope).get("RUSTUP_TOOLCHAIN")
                # An undefined variable expands to nothing, which rustup ignores.
                if RUST_VERSION_EXPRESSION.fullmatch(text_of(value)) and not defined:
                    yield Finding(path, value.start_mark.line + 1,
                                  "RUSTUP_TOOLCHAIN reads env.RUST_VERSION, which is not set")
            for (key, owner), name in INPUTS.items():
                value = text_of(options.get(key))
                if owner != action or not value:
                    continue
                entry = Input(options[key].start_mark.line + 1, key, value)
                if name == "rust":
                    yield from check_rust(path, entry, scopes, pins, seen_deviations)
                elif not value.startswith("${{"):
                    yield from check_value(path, entry, name, pins, seen_deviations)
            if re.fullmatch(r"(?:\$\{\{[^{}]*\}\}\s*)+", text_of(step.get("run"))):
                yield Finding(path, step_node.start_mark.line + 1,
                              "a `run:` that is only an expression cannot be checked")
            # `shell:` is a command line too (`shell: rustup run X bash {0}`).
            shells = (step, mapping(mapping(job.get("defaults")).get("run")),
                      mapping(mapping(document.get("defaults")).get("run")))
            shell = next((text_of(s.get("shell")) for s in shells if "shell" in s),
                         default_shell(job.get("runs-on")))
            for script, words in ((step.get("run"), version_words(shell, defined)),
                                  (step.get("shell"), version_words(None, defined))):
                if text_of(script):
                    yield from check_run(path, script, words, pins, seen_deviations)
        inherited = [text_of(value) for scope in (job.get("env"), document.get("env"))
                     for value in mapping(scope).values()]
        # Under another name the env file cannot be followed into scripts.
        for scope in (job.get("env"), document.get("env"),
                      *(mapping(step).get("env") for step in steps)):
            for value in mapping(scope).values():
                if re.search(r"github\s*(?:\.\s*env\b|\[\s*.env)", text_of(value)):
                    yield Finding(path, value.start_mark.line + 1,
                                  "do not pass `github.env` around under another name")
        default_shells = [
            text_of(mapping(mapping(scope.get("defaults")).get("run")).get("shell"))
            for scope in (document, job)]
        yield from check_environment_writes(path, steps, inherited, default_shells)


# ── Reading `run:` scripts ───────────────────────────────────────────


def normalise(line: str) -> str:
    """Rewrite what would otherwise be torn apart when splitting into words.

    ``${{ a.b }}`` becomes ``\u00a7a.b\u00a7`` and ``${X}`` becomes ``$X``: both
    stay one word, still visibly not a literal. Redirections are dropped, so
    that ``2>&1`` is not mistaken for a toolchain name.
    """

    line = re.sub(r"\$\{\{([^{}]*)\}\}",
                  lambda m: "\u00a7" + "".join(m[1].split()) + "\u00a7", line)
    line = re.sub(r"\$\{([^{}]*)\}", lambda m: "$" + "".join(m[1].split()), line)
    line = re.sub(r"(?<!\d)\d*>&\d*|&?(?<!\d)\d*>>?\s*[^\s;|&()<>`]+", " ", line)
    # A backquote, `(` or `{` that starts a word substitutes or expands to
    # something we cannot know: leave a `$` where the word was, so that
    # `rustup default `cmd`` and `rustup default {a,b}` are not "bare".
    line = re.sub(r"(?<=\s)[(`{]|(?<=[\"'])`", " $( ", line)
    # Input redirection goes too (`rustup </dev/null default X`), but not the
    # `<<` of a here-document or the `<#` of a PowerShell comment.
    return re.sub(r"(?<![<\d])\d*<(?![<#(&])\s*[^\s;|&()<>`]+", " ", line)


def logical_lines(script: str) -> Iterator[tuple[int, str]]:
    """``(offset of first line, text)``: continued lines joined, and more.

    A ``#`` line is a comment, but it may also close a quoted string or a
    PowerShell ``<# ... #>`` block opened earlier, and what follows the closer
    runs. So whatever follows a quote or ``#>`` on such a line is read, and all
    of it when the line before continues onto it. Comments go before joining:
    in a shell, a backslash at the end of one does not continue it. A continuation is ``\\`` (sh), a backquote (PowerShell) or ``^`` (cmd) --
    but only in that shell (``cd C:\\`` ends nothing in PowerShell), so every
    line that was joined onto another is also yielded on its own.
    """

    start, text = 0, ""
    for offset, line in enumerate(script.split("\n")):
        stripped = line.strip()
        if stripped.startswith("#") and not text:
            closer = re.search(r"""["']|#>""", stripped)
            if not closer:
                continue
            line = stripped[closer.end():]
        continues = stripped.endswith(("\\", "`", "^"))
        # sh joins `rust\<newline>up` into one word; the others separate.
        body = line.rstrip()[:-1] if continues else line
        if not text:
            start = offset
        else:
            yield offset, body
        if continues:
            text += body + ("" if stripped.endswith("\\") else " ")
            continue
        yield start, text + line
        text = ""
    if text:
        yield start, text


def readings(line: str) -> list[str]:
    """One line as the shells might see it.

    First with each redirection and its target removed (``rustup default >log x``
    selects ``x``), then with ``>`` ending a command instead, because in
    PowerShell ``<# c #> rustup ...`` runs what follows the ``>``.
    """

    line = PROGRAM_LOOKUP.sub(r"\1", line)
    # `Start-Process rustup -ArgumentList default,stable` passes two words.
    if re.search(r"-Arg(?:ument)?(?:List|s)\b", line, re.IGNORECASE):
        line = re.sub(r"-Arg(?:ument)?(?:List|s)\b|,", " ", line, flags=re.IGNORECASE)
    split = re.sub(r"(?<!\d)\d*>+&?\d*", " ; ", line)
    # ``ru`stup`` (PowerShell) and ``ru^stup`` (cmd) are escapes inside a word.
    unescaped = re.sub(r"(?<=\w)[`^](?=\w)", "", line)
    return [normalise(form) for form in dict.fromkeys((line, split, unescaped))]


def program(word: str) -> str:
    """``/x/y/Rustup.exe`` and ``rustup`` name the same program."""

    return re.split(r"[/\\]", word)[-1].lower().removesuffix(".exe")


def named_toolchains(words: list[str], fed_by_xargs: bool) -> Iterator[str]:
    """Every word of one command that selects a Rust toolchain.

    The program may appear anywhere (``sudo rustup``, ``bash -c "rustup ..."``),
    so each word is examined, not only the first. An empty string means "a
    toolchain is chosen here but none is written down".
    """

    for index, word in enumerate(words):
        following = words[index + 1:index + 2]
        if CHANNEL_ARGUMENT.match(word):
            yield word[1:]
        elif (program(word) in RUSTUP_PROXIES and following and following[0].startswith("+")
              and not CHANNEL_ARGUMENT.match(following[0])):
            yield following[0][1:]
        flag, equals, value = word.partition("=")
        if flag in ("--toolchain", "--default-toolchain"):
            value = value if equals else next(iter(following), "")
            # The installer can be told to install no toolchain at all.
            if not (flag == "--default-toolchain" and value == "none"):
                yield value
        if program(word) == "rustup":
            yield from rustup_toolchains(words[index + 1:], fed_by_xargs)


def rustup_toolchains(arguments: list[str], fed_by_xargs: bool) -> Iterator[str]:
    """The toolchains named by the words that follow ``rustup``."""

    # A trailing comment ends the command; global flags precede the subcommand.
    for index, word in enumerate(arguments):
        if word.startswith("#"):
            arguments = arguments[:index]
            break
    while arguments and arguments[0].startswith(("-", "+")):
        arguments = arguments[1:]
    if not arguments:
        return
    command, rest = arguments[0], arguments[1:]
    if command in ("toolchain", "override"):
        while rest and rest[0].startswith("-"):
            rest = rest[1:]
    if command in ("toolchain", "override") and rest:
        command, rest = f"{command} {rest[0]}", rest[1:]
    positional, skip = [], False
    for word in rest:
        if not skip and not word.startswith("-"):
            positional.append(word)
        skip = word in VALUE_OPTIONS

    if command in ("toolchain install", "toolchain add", "toolchain update",
                   "toolchain upgrade", "install", "update", "upgrade"):
        # With no name, rustup updates every channel or obeys a toolchain file.
        yield from positional or [""]
    elif command in ("default", "override set", "override add"):
        # A bare `rustup default` only prints; `xargs` supplies the name unseen.
        if positional or fed_by_xargs or command != "default":
            yield positional[0] if positional else ""
    elif command == "run":
        yield positional[0] if positional else ""
    elif command.startswith(("$", "\u00a7")):
        yield command  # an unknown subcommand could be any of the above


def check_toolchain_word(path: str, entry: Input, pins: Pins,
                         seen_deviations: set[tuple[str, str, str]]) -> Iterator[Finding]:
    """One literal toolchain name: the pin, the dated nightly or a deviation."""

    pinned = [pins.nightly, pins.canonical.get("rust", "")]
    if any(p and re.fullmatch(re.escape(p) + HOST_TRIPLE, entry.value) for p in pinned):
        return
    key = (path, entry.key, entry.value)
    if EXACT.match(entry.value) and key in pins.deviations:
        seen_deviations.add(key)
        return
    yield Finding(path, entry.line,
                  f"{entry.key}: toolchain {entry.value!r} is not the pinned "
                  f"rust {pinned[1]!r} or {pins.nightly!r}")


def default_shell(runs_on: yaml.Node | None) -> str:
    """The shell GitHub picks for a step that names none; "" if it depends.

    Only a plain runner label tells the operating system.
    """

    label = text_of(runs_on).lower()
    if label.startswith(("ubuntu-", "macos-")):
        return "bash"
    return "pwsh" if label.startswith("windows-") else ""


def version_words(shell: str | None, defined: bool) -> set[str]:
    """The words that certainly mean the checked ``RUST_VERSION`` here."""

    if not defined:
        return set()
    # `bash --noprofile {0}` is still bash; an unknown shell adds nothing.
    family = SHELL_RUST_VERSION_WORDS.get((shell or "").split(" ")[0])
    return {RUST_VERSION_EXPRESSION_WORD, *([family] if family else [])}


def check_run(path: str, node: yaml.Node, accepted: set[str], pins: Pins,
              seen_deviations: set[tuple[str, str, str]]) -> Iterator[Finding]:
    """Every Rust toolchain a ``run:`` script selects must be pinned."""

    # A block scalar's text starts on the line after its `|` or `>`.
    first = node.start_mark.line + (2 if node.style in ("|", ">") else 1)
    seen: set[tuple[int, str]] = set()
    mentions_rustup = "rustup" in node.value.replace('"', "").replace("'", "").lower()
    for offset, raw in logical_lines(node.value):
        names: list[str] = []
        written = False
        for line in readings(raw):
            # `RUST_VERSI""ON=x` and `RUST_VERSI\ON=x` assign RUST_VERSION.
            unquoted = line.replace('"', "").replace("'", "")
            for form in (line, unquoted, unquoted.replace("\\", "")):
                written = written or bool(VARIABLE_WRITE.search(form))
                if mentions_rustup:
                    names.extend(match[1] for match in FLOATING_CHANNEL.finditer(form))
                names.extend(match[1] for match in RUSTUP_ASSIGNMENT.finditer(form))
            # The installer's flag must be in its own command; a pipeline is one
            # (`curl ... | sh -s -- --default-toolchain X`). A flag after `#`
            # does not count, but a `#` may be inside quotes, so the installer
            # itself is looked for in the whole text.
            for pipeline in re.split(r";|&&|\|\|", line):
                flags = re.sub(r"(^|\s)#.*", "", pipeline)
                if INSTALLER.search(pipeline) and "--default-toolchain" not in flags:
                    names.append("")
            # Commands are split first, then quotes removed: `"rustup" default`
            # and `ru""stup default` are both `rustup default`.
            # `xargs -I{} rustup default {}` splits apart below, so look first.
            xargs = "xargs" in line
            for command in re.split(r"[;|&(){}`]", line):
                bare = command.replace('"', "").replace("'", "")
                names.extend(named_toolchains(bare.split(), xargs))
                # `ru\stup def\ault` is `rustup default` to sh. Windows paths
                # need their backslashes, so read the command both ways.
                if "\\" in bare:
                    names.extend(named_toolchains(bare.replace("\\", "").split(), xargs))
        if written:
            yield Finding(path, first + offset,
                          "a script may only read RUST_VERSION or RUSTUP_TOOLCHAIN; "
                          "assigning one changes which compiler later words select")
        for name in dict.fromkeys(names):
            if (offset, name) in seen:
                continue
            seen.add((offset, name))
            if name in accepted:
                continue
            # A rustup-action script passes its already validated input.
            if path == f"{RUST_ACTION[2:]}/action.yml" and name == "$TOOLCHAIN":
                continue
            entry = Input(first + offset, "rustup", name)
            yield from check_toolchain_word(path, entry, pins, seen_deviations)


def check_environment_writes(path: str, steps: list[yaml.Node],
                             inherited: list[str],
                             default_shells: list[str]) -> Iterator[Finding]:
    """No step may change which compiler a later step gets through GITHUB_ENV.

    Two rules. A step that touches GITHUB_ENV and mentions ``RUST_VERSION`` or
    ``RUSTUP_TOOLCHAIN`` (in its script, or in a step, job or workflow ``env:``
    value it could echo) is rejected. And in a job that reads ``RUST_VERSION``,
    no earlier step may touch GITHUB_ENV at all, because a name assembled at
    run time (``echo "$NAME=..."``) cannot be checked. A local action other
    than our two setup actions counts as touching it: its steps run in this job.
    """

    writers: list[int] = []
    for step_node in steps:
        step = mapping(step_node)
        line = step_node.start_mark.line + 1
        run = text_of(step.get("run"))
        values = [text_of(value) for key in ("env", "with")
                  for value in mapping(step.get(key)).values()]
        script = "\n".join(text for _, text in logical_lines(run))
        script = script.replace('"', "").replace("'", "").replace("\\", "")
        shells = [text_of(step.get("shell"))] if "shell" in step else default_shells
        everything = (run, script, *(shells if run else ()), *values)
        if writers and any("rust_version" in text.lower() for text in everything):
            for writer in writers:
                yield Finding(path, writer, "this job selects its compiler from RUST_VERSION, "
                              "so what an earlier step writes to GITHUB_ENV cannot be checked")
            writers = []
        if GITHUB_ENV_REFERENCE.search("\n".join([script, *values])):
            if COMPILER_VARIABLE.search("\n".join([script, *values, *inherited])):
                yield Finding(path, line, "writing RUST_VERSION or RUSTUP_TOOLCHAIN to "
                              "GITHUB_ENV overrides the checked pin")
            writers.append(line)
        action = action_name(text_of(step.get("uses")))
        # Only our actions at their real path are exempt: a look-alike in
        # another directory is somebody else's code.
        uses = text_of(step.get("uses")).replace("\\", "/")
        ours = uses.startswith("./") and "./" + local_path(uses[2:]) in (RUST_ACTION, UV_ACTION)
        if action.startswith("./") and not ours:
            writers.append(line)


def version_is_defined(scopes: Iterable[yaml.Node | None]) -> bool:
    """Is ``env.RUST_VERSION`` certainly one of the literals checked above?

    An ``env:`` that is itself an expression can supply or override any name,
    so it makes the answer "no".
    """

    scopes = tuple(scopes)
    values = [mapping(scope)["RUST_VERSION"] for scope in scopes
              if "RUST_VERSION" in mapping(scope)]
    # An empty value would shadow an outer pin with "whatever is the default".
    return (not any(text_of(scope) for scope in scopes)
            and bool(values) and all(text_of(value) for value in values))


def check_rust(path: str, entry: Input, env_scopes: Iterable[yaml.Node | None],
               pins: Pins, seen_deviations: set[tuple[str, str, str]]) -> Iterator[Finding]:
    """The Rust action's `toolchain:`: the pin, the dated nightly or a deviation."""

    if entry.value.startswith("${{"):
        defined = version_is_defined(env_scopes)
        if not (defined and RUST_VERSION_EXPRESSION.fullmatch(entry.value)):
            yield Finding(path, entry.line,
                          f"toolchain: {entry.value!r} cannot be checked; write the "
                          "version, or `${{ env.RUST_VERSION }}` with RUST_VERSION in env")
    elif entry.value.startswith("nightly"):
        if entry.value != pins.nightly:
            yield Finding(path, entry.line,
                          f"rust nightly {entry.value!r} is not {pins.nightly!r}")
    else:
        yield from check_value(path, entry, "rust", pins, seen_deviations)


def check_value(path: str, entry: Input, name: str, pins: Pins,
                seen_deviations: set[tuple[str, str, str]]) -> Iterator[Finding]:
    problem = exactness_problem(name, entry.value)
    if problem:
        yield Finding(path, entry.line, f"{entry.key}: {entry.value!r} is {problem}")
        return
    wanted = canonical_for(name, entry.value, pins)
    if wanted is None or entry.value == wanted:
        return
    key = (path, entry.key, entry.value)
    if key in pins.deviations:
        seen_deviations.add(key)
        return
    yield Finding(path, entry.line,
                  f"{entry.key}: {entry.value!r} differs from {name} = {wanted!r} "
                  f"(change it, or record a reasoned deviation in {PINS_JSON})")


def check_shell(path: str, text: str) -> Iterator[Finding]:
    for number, line in enumerate(text.splitlines(), start=1):
        stripped = line.lstrip()
        if stripped.startswith(("#", "::")) or stripped.lower().startswith("rem "):
            continue
        for pattern, message in FLOATING_SHELL:
            if pattern.search(line):
                yield Finding(path, number, message)


# ── Driver ───────────────────────────────────────────────────────────


def tracked_files(root: Path, patterns: Iterable[str]) -> list[str]:
    result = subprocess.run(
        ["git", "ls-files", "-z", "--", *patterns],
        cwd=root, check=True, capture_output=True,
    )
    return [p for p in result.stdout.decode("utf-8").split("\0") if p]


def check(root: Path) -> list[Finding]:
    pins, findings = load_pins(root)
    seen: set[tuple[str, str, str]] = set()
    # Composite actions run steps inside the caller's job, so read them too.
    step_files = tracked_files(root, [f"{WORKFLOWS}/*.yml", f"{WORKFLOWS}/*.yaml",
                                      "action.yml", "action.yaml",
                                      "*/action.yml", "*/action.yaml"])
    for rel in sorted(set(step_files)):
        try:
            text = (root / rel).read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as error:
            findings.append(Finding(rel, 0, f"cannot read this file: {type(error).__name__}"))
            continue
        findings.extend(check_workflow(rel, text, pins, seen))
        findings.extend(check_shell(rel, text))
    shell_files = tracked_files(root, ["*BUILD", "*BUILD_windows", "code/scripts/*.sh",
                                       "code/scripts/**/*.sh"])
    for rel in sorted(set(shell_files)):
        path = root / rel
        if not path.is_file():
            continue
        try:
            text = path.read_text(encoding="utf-8")
        except UnicodeDecodeError:
            continue
        findings.extend(check_shell(rel, text))
    for stale in sorted(pins.deviations - seen):
        findings.append(Finding(str(PINS_JSON), 0,
                                f"deviation {stale!r} matches nothing; remove it"))
    return findings


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("command", choices=["check"])
    parser.add_argument("--root", type=Path, default=REPO_ROOT)
    args = parser.parse_args(argv)
    findings = check(args.root.resolve())
    for finding in findings:
        print(finding, file=sys.stderr)
    if findings:
        print(f"toolchain_pins: {len(findings)} problem(s)", file=sys.stderr)
        return 1
    print("toolchain_pins: every toolchain version is exact and agrees with mise.toml")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
