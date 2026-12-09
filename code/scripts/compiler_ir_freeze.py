#!/usr/bin/env python3
"""Compiler-IR freeze gate (LANG106 phase 0).

Why this exists
===============

The repository has two routes from a language to machine code.  *Route A*
("compiler-IR") builds an ``IrProgram`` and hands it to one lowering crate per
target; *Route B* ("IIR") builds an ``IIRModule`` that any backend can serve.
LANG106 retires Route A in Rust and *freezes* it everywhere else: the packages
that exist today keep working, but nothing new may be built on top of them.  A
freeze that nobody enforces is a wish, so this script is the enforcement.  See
``code/specs/LANG106-retire-compiler-ir-route.md``.

What it does
============

``check`` walks every *tracked* package directory under ``code/packages/<lang>/``
and ``code/programs/<lang>/``, reads each package's manifests, and works out
which Route-A packages it depends on.  The result is compared with the
allowlist ``code/specs/data/compiler-ir-freeze/allowlist.json``, which is a
*ratchet* in the style of ``third_party_dependency_policy.py``:

* a package that depends on Route A and is not listed fails (a **new
  dependent**: build on Route B instead);
* a package that gains a Route-A dependency it was not listed with fails;
* a listed package (or a listed dependency) that is no longer there fails (a
  **stale** entry), so the list only ever shrinks, and shrinks in the very
  change that removes the dependency;
* with ``--base-ref REF`` the allowlist is also compared with its content at
  ``REF``: any new package, new dependency or flag turned on fails.  That stops
  a PR from satisfying the first rule by editing the second.  A ref that does
  not contain the allowlist yet is a bootstrap and is allowed (and said so).

What counts as Route A
======================

Names are normalised across ecosystems (``coding-adventures-compiler-ir``,
``@coding-adventures/compiler-ir``, ``coding_adventures_compiler_ir``,
``CodingAdventures::CompilerIr``, a Go module path ending ``/compiler-ir`` and a
``path = "../compiler-ir"`` all become ``compiler-ir``).  A normalised name is
Route A when it is

* ``compiler-ir``, ``ir-optimizer`` or ``cir-to-compiler-ir``;
* ``ir-to-<anything>`` (``ir-to-wasm-compiler``, ``ir-to-jvm-class-file``,
  ``ir-to-beam``...).  ``iir-to-*`` is Route B and is not matched: the pattern
  is anchored at the start of the name;
* a Route-A frontend: ``brainfuck-ir-compiler``, ``nib-ir-compiler``,
  ``oct-ir-compiler``, ``algol-ir-compiler``, and ``dartmouth-basic-ir-compiler``
  **only in Rust, Python and Go**.  In TypeScript, Ruby, Perl and Lua that
  package emits IIR (Route B), and ``twig-ir-compiler`` emits IIR everywhere;
  both are naming traps and are deliberately not matched;
* a Route-A *wrapper* (``nib-compiler``, ``brainfuck-wasm-compiler``,
  ``intel-4004-ir-validator``...) that itself depends on Route A.  Wrappers are
  found by a fixed-point pass, so depending on one is depending on Route A.

``compiler-source-map`` is *not* Route A: it is a neutral position table.  It
is listed in the allowlist only when its own manifest depends on Route A (see
the inventory in the spec).

A package directory whose name ends in ``-ir-compiler`` but is in neither list
above fails the gate until somebody classifies it, so a new frontend cannot
dodge the freeze by being named something the gate has not seen.  A package that
*is* Route A by name (for example a freshly added ``ir-to-foo`` with no
dependencies yet) is listed with ``"route_a": true`` and is likewise a new
dependent.

Where dependencies are read from
================================

====================  ========================================================
Cargo.toml            every table whose key ends ``dependencies`` (also under
                      ``target.*`` and ``workspace``); ``package =`` renames and
                      ``path =`` targets count
pyproject.toml        project.dependencies, optional-dependencies,
                      dependency-groups, build-system.requires and
                      tool.uv.sources (keys and ``path`` targets: in this repo a
                      source entry is how a package installs another one)
package.json          dependencies, devDependencies, peerDependencies,
                      optionalDependencies; ``file:`` targets count
go.mod                every ``require`` (including ``// indirect``) and every
                      ``replace`` (both sides)
*.gemspec / Gemfile   add_*dependency calls and ``gem "x"``/``path:``
Makefile.PL/cpanfile  PREREQ_PM style keys / ``requires`` lines
*.rockspec            dependencies-style tables
mix.exs               ``{:dep, ...}`` tuples and ``path:`` targets
*.cabal               ``build-depends`` fields
====================  ========================================================

Manifests with no structured parser here (``pom.xml``, Gradle, ``Package.swift``,
``*.csproj``/``*.fsproj``, ``pubspec.yaml``, dune files, ``CMakeLists.txt``)
get a coarse token scan, because those ecosystems have no Route A today and the
scan is only there to catch the first one.

What it does NOT do (honest limits)
===================================

* **Direct dependencies only.**  Depending on a package that depends on Route A
  (``codegen-core``, say) is not flagged; the freeze covers the Route-A names.
* **Manifests, not BUILD files.**  A dependency that exists only as an install
  line in a ``BUILD`` file, or only as an ``import`` in source, is invisible.
  The build tool's own graph is built from manifests, so a working package
  declares the dependency in one of them; this is a second line of defence, not
  the first.
* Only packages under ``code/packages/<lang>/<name>`` and
  ``code/programs/<lang>/<name>`` are considered.  Manifests deeper than two
  directories below a package root (fixtures) are ignored.
* ``requirements*.txt``, ``Cargo.lock``, ``go.work`` and lockfiles are ignored.
* Files that are symlinks, special files or larger than 1 MiB are an error, not
  a skip.

Usage::

    python3 code/scripts/compiler_ir_freeze.py check [--base-ref origin/main]
    python3 code/scripts/compiler_ir_freeze.py seed          # regenerate allowlist
    python3 code/scripts/compiler_ir_freeze.py inventory     # JSON on stdout

Standard library only.
"""

from __future__ import annotations

import argparse
import json
import posixpath
import re
import stat
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path, PurePosixPath

import tomllib

DEFAULT_ALLOWLIST = Path("code/specs/data/compiler-ir-freeze/allowlist.json")
SPEC_PATH = "code/specs/LANG106-retire-compiler-ir-route.md"
SCHEMA_VERSION = 1
MAX_MANIFEST_BYTES = 1024 * 1024
PACKAGE_ROOTS = ("packages", "programs")
# Manifests may sit at the package root or up to two directories below it
# (Rust workspaces keep member crates one level down).
MAX_MANIFEST_DEPTH = 2


class FreezeError(Exception):
    """A problem with the gate's own inputs (bad allowlist, bad ref, bad file)."""


# ---------------------------------------------------------------------------
# What is Route A
# ---------------------------------------------------------------------------

ROUTE_A_CORE = frozenset({"compiler-ir", "ir-optimizer", "cir-to-compiler-ir"})
# `*-ir-compiler` frontends that emit IrProgram in every language they exist in.
ROUTE_A_FRONTENDS = frozenset(
    {"brainfuck-ir-compiler", "nib-ir-compiler", "oct-ir-compiler", "algol-ir-compiler"}
)
# Emits IrProgram only in these languages; IIR (Route B) elsewhere.
DARTMOUTH = "dartmouth-basic-ir-compiler"
DARTMOUTH_ROUTE_A_LANGUAGES = frozenset({"rust", "python", "go"})
# Emits IIR everywhere.
IIR_FRONTENDS = frozenset({"twig-ir-compiler"})
# Wrapper packages named by LANG106.  They are Route A only where they really
# depend on Route A, which the fixed-point pass in `analyse` decides.
WRAPPER_NAMES = frozenset(
    {
        "nib-compiler",
        "nib-clr-compiler",
        "nib-jvm-compiler",
        "nib-wasm-compiler",
        "brainfuck-clr-compiler",
        "brainfuck-jvm-compiler",
        "brainfuck-wasm-compiler",
        "dartmouth-basic-ge225-compiler",
        "intel-4004-ir-validator",
        "intel-8008-ir-validator",
    }
)


def is_route_a_name(name: str, language: str, wrappers: frozenset[str] = frozenset()) -> bool:
    """Is the *normalised* ``name`` a Route-A package in ``language``?"""

    if name in ROUTE_A_CORE or name in ROUTE_A_FRONTENDS or name in wrappers:
        return True
    if name.startswith("ir-to-"):  # anchored: `iir-to-wasm` does not match
        return True
    return name == DARTMOUTH and language in DARTMOUTH_ROUTE_A_LANGUAGES


def is_classified_frontend(name: str) -> bool:
    return name in ROUTE_A_FRONTENDS or name in IIR_FRONTENDS or name == DARTMOUTH


# ---------------------------------------------------------------------------
# Name normalisation
# ---------------------------------------------------------------------------

_CAMEL_PREFIX_RE = re.compile(r"^CodingAdventures(?:[:.\-_/]+|(?=[A-Z]))")
_CAMEL_SPLIT_RE = re.compile(r"(?<=[a-z0-9])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z])")


def canonical(raw: str) -> str:
    """Map any ecosystem spelling of a package name onto kebab-case.

    ``CodingAdventures::IrToWasmCompiler``, ``coding_adventures_ir_to_wasm_compiler``,
    ``@coding-adventures/ir-to-wasm-compiler`` and ``ir-to-wasm-compiler`` are all
    ``ir-to-wasm-compiler``.  Anything with a ``/`` is reduced to its last
    segment first (Go module paths, ``file:../x``, ``path = "../x"``).
    """

    text = raw.strip().strip("\"'`")
    # npm-style protocol prefixes.  ``npm:@scope/name@1`` aliases another
    # package, so drop the version after the last ``@`` (but keep a leading
    # scope ``@``); the other protocols name a path.
    for prefix in ("file:", "link:", "workspace:", "portal:"):
        text = text.removeprefix(prefix)
    if text.startswith("npm:"):
        text = text.removeprefix("npm:")
        at = text.rfind("@")
        if at > 0:
            text = text[:at]
    if "/" in text:
        # Resolve the path text before taking its last segment, so that
        # ``../compiler-ir/.`` and ``../x/../compiler-ir`` still name
        # ``compiler-ir`` (the security review showed a trailing ``/.``
        # made the name vanish).  ``.``/``..``/empty segments never name a
        # package, so they are dropped rather than returned.
        segments = [
            segment
            for segment in posixpath.normpath(text).split("/")
            if segment not in ("", ".", "..")
        ]
        # Go major-version suffix: ``example.com/x/compiler-ir/v2``.
        if len(segments) > 1 and re.fullmatch(r"v[0-9]+", segments[-1]):
            segments.pop()
        text = segments[-1] if segments else ""
    if re.search(r"[A-Z]", text):
        text = _CAMEL_PREFIX_RE.sub("", text)
        text = _CAMEL_SPLIT_RE.sub("-", text)
    # ``[-_.]+`` is one separator (PEP 503), so ``compiler_-ir`` and
    # ``compiler.-ir`` are ``compiler-ir`` too (security review, round 2).
    text = re.sub(r"[-_.:\s]+", "-", text.lower()).strip("-")
    text = text.removeprefix("coding-adventures-")
    return text


# ---------------------------------------------------------------------------
# Manifest parsers.  Each returns the raw names a manifest mentions as
# dependencies; `canonical` is applied by the caller.
# ---------------------------------------------------------------------------

_REQ_NAME_RE = re.compile(r"[A-Za-z0-9][A-Za-z0-9._\-]*")


def _toml(text: str, label: str) -> dict:
    try:
        return tomllib.loads(text)
    except tomllib.TOMLDecodeError as error:
        raise FreezeError(f"{label}: invalid TOML: {error}") from error


def _cargo_table(table: object, out: list[str]) -> None:
    if not isinstance(table, dict):
        return
    for key, value in table.items():
        out.append(str(key))
        if isinstance(value, dict):
            for field in ("package", "path"):
                if isinstance(value.get(field), str):
                    out.append(value[field])


def _cargo_walk(node: object, out: list[str]) -> None:
    """Visit every ``*dependencies`` table at any depth (target.*, workspace)."""

    if not isinstance(node, dict):
        return
    for key, value in node.items():
        if isinstance(key, str) and key.endswith(("dependencies", "dev-dependencies", "build-dependencies")):
            _cargo_table(value, out)
        elif isinstance(value, dict):
            _cargo_walk(value, out)


def parse_cargo(text: str, label: str) -> list[str]:
    out: list[str] = []
    _cargo_walk(_toml(text, label), out)
    return out


def _requirement_name(spec: object) -> str | None:
    if not isinstance(spec, str):
        return None
    match = _REQ_NAME_RE.match(spec.strip())
    return match.group(0) if match else None


def parse_pyproject(text: str, label: str) -> list[str]:
    doc = _toml(text, label)
    out: list[str] = []
    project = doc.get("project", {}) if isinstance(doc.get("project"), dict) else {}
    specs: list[object] = list(project.get("dependencies", []) or [])
    optional = project.get("optional-dependencies", {})
    if isinstance(optional, dict):
        for group in optional.values():
            specs.extend(group if isinstance(group, list) else [])
    groups = doc.get("dependency-groups", {})
    if isinstance(groups, dict):
        for group in groups.values():
            specs.extend(group if isinstance(group, list) else [])
    build = doc.get("build-system", {})
    if isinstance(build, dict):
        specs.extend(build.get("requires", []) or [])
    tool = doc.get("tool", {}) if isinstance(doc.get("tool"), dict) else {}
    uv = tool.get("uv", {}) if isinstance(tool.get("uv"), dict) else {}
    specs.extend(uv.get("dev-dependencies", []) or [])
    for spec in specs:
        name = _requirement_name(spec)
        if name:
            out.append(name)
    sources = uv.get("sources", {})
    if isinstance(sources, dict):
        for key, value in sources.items():
            out.append(str(key))
            if isinstance(value, dict) and isinstance(value.get("path"), str):
                out.append(value["path"])
    return out


NPM_TABLES = ("dependencies", "devDependencies", "peerDependencies", "optionalDependencies")


def parse_package_json(text: str, label: str) -> list[str]:
    try:
        doc = json.loads(text)
    except json.JSONDecodeError as error:
        raise FreezeError(f"{label}: invalid JSON: {error}") from error
    out: list[str] = []
    if not isinstance(doc, dict):
        return out
    for table_name in NPM_TABLES:
        table = doc.get(table_name)
        if isinstance(table, dict):
            for key, value in table.items():
                out.append(str(key))
                # The key of an npm alias is arbitrary, so every value is
                # read too: ``file:``/``link:`` paths, bare ``../x`` paths,
                # ``workspace:`` and ``npm:`` aliases.  Version ranges
                # canonicalise to junk that names no package, so reading
                # them only risks a false positive, which fails closed.
                if isinstance(value, str):
                    out.append(value)
    return out


def strip_line_comment(line: str, marker: str, quotes: str) -> str:
    """Drop a trailing comment that starts *outside* a quoted string.

    ``line.split(marker, 1)[0]`` is not enough: the security review showed
    that a marker inside a string (``"x--"`` in Lua, ``"#"`` in Elixir) would
    hide the rest of the line from the gate.  Here a marker only counts when
    no quote is open.  Backslash escapes are honoured inside quotes.
    """

    open_quote = ""
    index = 0
    while index < len(line):
        char = line[index]
        if open_quote:
            if char == "\\" and open_quote != "`":
                index += 2
                continue
            if char == open_quote:
                open_quote = ""
        elif char in quotes:
            open_quote = char
        elif line.startswith(marker, index):
            return line[:index]
        index += 1
    return line


# Go accepts tabs as separators and quoted module paths and versions
# (``require x "v1.0.0"``), so neither the keyword nor the version is
# matched literally (security review, round 2).
_GO_TOKEN = r"""(?:"[^"]*"|`[^`]*`|[^\s"`]+)"""
_GO_KEYWORD_RE = re.compile(r"^(require|replace)\s+\S")
_GO_REQUIRE_RE = re.compile(rf"^\s*(?:require\s+)?({_GO_TOKEN})\s+\S")
_GO_REPLACE_RE = re.compile(rf"^\s*(?:replace\s+)?({_GO_TOKEN})(?:\s+{_GO_TOKEN})?\s*=>\s*({_GO_TOKEN})")


def parse_go_mod(text: str, label: str) -> list[str]:
    out: list[str] = []
    block = ""
    for raw in text.splitlines():
        line = strip_line_comment(raw, "//", "\"`").strip()
        if not line:
            continue
        if block:
            if line == ")":
                block = ""
                continue
            body = line
        elif re.match(r"^(require|replace|exclude|retract)\s*\($", line):
            block = line.split("(")[0].strip()
            continue
        elif _GO_KEYWORD_RE.match(line):
            block = ""
            body = line
        else:
            continue
        kind = block or body.split()[0]
        if kind == "replace":
            match = _GO_REPLACE_RE.match(body)
            if match:
                out.extend(match.groups())
        elif kind == "require":
            match = _GO_REQUIRE_RE.match(body)
            if match:
                out.append(match.group(1))
    return out


# ``\s*(?:\(\s*)?`` rather than ``\s*\(?\s*``: two adjacent ``\s*`` made a
# long run of spaces quadratic (security review, round 2).
_GEMSPEC_RE = re.compile(
    r"""add(?:_runtime|_development)?_dependency\s*(?:\(\s*)?["']([^"']+)["']"""
)
# ``[ \t]`` rather than ``\s``: with MULTILINE, ``^\s*`` can run across
# newlines, which made a run of blank lines quadratic (security review).
_GEM_RE = re.compile(
    r"""^[ \t]*gem(?:[ \t]+|[ \t]*\([ \t]*)["']([^"'\n]+)["'](?:[^#\n]*?path:[ \t]*["']([^"'\n]+)["'])?""",
    re.MULTILINE,
)


def parse_ruby(text: str, label: str) -> list[str]:
    out = _GEMSPEC_RE.findall(text)
    for name, path in _GEM_RE.findall(text):
        out.append(name)
        if path:
            out.append(path)
    return out


_PERL_KEY_RE = re.compile(r"""['"]([A-Za-z][\w:]*)['"]\s*=>""")
_CPAN_RE = re.compile(r"""^\s*(?:requires|recommends|suggests|test_requires)\s+['"]([^'"]+)['"]""")


def parse_perl(text: str, label: str, name: str) -> list[str]:
    out: list[str] = []
    # Comments are not stripped: a commented-out dependency is a false
    # positive, which fails closed, whereas naive stripping let a ``#``
    # inside a string hide a real dependency (security review).
    for line in text.splitlines():
        if name == "cpanfile":
            match = _CPAN_RE.match(line)
            if match:
                out.append(match.group(1))
        else:
            out.extend(_PERL_KEY_RE.findall(line))
    return out


_ROCK_TABLE_RE = re.compile(r"\b(?:\w*dependencies)\s*=\s*\{([^{}]*)\}")
_QUOTED_RE = re.compile(r"""["']([^"']+)["']""")


def parse_rockspec(text: str, label: str) -> list[str]:
    # Comments are not stripped (fail closed; see parse_perl).
    out: list[str] = []
    for body in _ROCK_TABLE_RE.findall(text):
        for item in _QUOTED_RE.findall(body):
            name = _requirement_name(item)
            if name:
                out.append(name)
    return out


_MIX_DEP_RE = re.compile(r"\{\s*:([A-Za-z_][\w]*)\s*,")
_MIX_PATH_RE = re.compile(r"""path:\s*["']([^"']+)["']""")


def parse_mix(text: str, label: str) -> list[str]:
    out: list[str] = []
    # Comments are not stripped (fail closed; see parse_perl).
    for line in text.splitlines():
        out.extend(_MIX_DEP_RE.findall(line))
        out.extend(_MIX_PATH_RE.findall(line))
    return out


_CABAL_FIELD_RE = re.compile(r"^(\s*)build-depends\s*:(.*)$", re.IGNORECASE)


def parse_cabal(text: str, label: str) -> list[str]:
    """``build-depends`` fields; continuation lines are indented deeper."""

    out: list[str] = []
    # Cabal comments are whole lines starting with ``--``; a ``--`` later in
    # a line is not a comment, so it must not hide the rest of the line.
    lines = ["" if line.lstrip().startswith("--") else line.rstrip() for line in text.splitlines()]
    index = 0
    while index < len(lines):
        match = _CABAL_FIELD_RE.match(lines[index])
        index += 1
        if not match:
            continue
        indent = len(match.group(1).expandtabs())
        chunk = [match.group(2)]
        while index < len(lines):
            line = lines[index]
            if line.strip() and len(line) - len(line.lstrip()) <= indent:
                break
            chunk.append(line)
            index += 1
        for part in " ".join(chunk).split(","):
            name = _REQ_NAME_RE.match(part.strip())
            if name:
                out.append(name.group(0))
    return out


_GENERIC_TOKEN_RE = re.compile(r"[A-Za-z0-9_.:\-]+")
GENERIC_MANIFESTS = (
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "settings.gradle",
    "settings.gradle.kts",
    "Package.swift",
    "pubspec.yaml",
    "dune-project",
    "dune",
    "CMakeLists.txt",
)
GENERIC_SUFFIXES = (".csproj", ".fsproj", ".vbproj", ".opam")


def parse_generic(text: str, label: str) -> list[str]:
    """Coarse: every identifier-ish token (split on ``/``, quotes, brackets)."""

    return _GENERIC_TOKEN_RE.findall(text)


def parse_manifest(filename: str, text: str, label: str) -> list[str] | None:
    """Raw dependency names for a manifest, or None if it is not a manifest."""

    if filename == "Cargo.toml":
        return parse_cargo(text, label)
    if filename == "pyproject.toml":
        return parse_pyproject(text, label)
    if filename == "package.json":
        return parse_package_json(text, label)
    if filename == "go.mod":
        return parse_go_mod(text, label)
    if filename == "Gemfile" or filename.endswith(".gemspec"):
        return parse_ruby(text, label)
    if filename in ("Makefile.PL", "cpanfile"):
        return parse_perl(text, label, filename)
    if filename.endswith(".rockspec"):
        return parse_rockspec(text, label)
    if filename == "mix.exs":
        return parse_mix(text, label)
    if filename.endswith(".cabal"):
        return parse_cabal(text, label)
    if filename in GENERIC_MANIFESTS or filename.endswith(GENERIC_SUFFIXES):
        return parse_generic(text, label)
    return None


# ---------------------------------------------------------------------------
# Walking the tree
# ---------------------------------------------------------------------------


def tracked_files(root: Path) -> list[str]:
    # ``-s`` adds the mode so symlinks (120000) and gitlinks (160000) can be
    # refused: a symlinked package directory would let ``file:../alias``
    # name compiler-ir under another name, and a submodule's manifests are
    # invisible to this walk (security review).  None are tracked today.
    result = subprocess.run(
        ["git", "ls-files", "-s", "-z", "--", "code/packages", "code/programs"],
        cwd=root, check=False, capture_output=True,
    )
    if result.returncode != 0:
        raise FreezeError(f"git ls-files failed: {result.stderr.decode(errors='replace').strip()}")
    names: list[str] = []
    for entry in result.stdout.decode("utf-8").split("\0"):
        if not entry:
            continue
        meta, _, name = entry.partition("\t")
        mode = meta.split(" ", 1)[0]
        if mode in ("120000", "160000"):
            kind = "symlink" if mode == "120000" else "submodule"
            raise FreezeError(f"{name}: tracked {kind} under a package root is not allowed")
        names.append(name)
    return names


def read_manifest(root: Path, name: str) -> str | None:
    """Read a tracked file safely; None if it was deleted from the work tree."""

    path = root / name
    try:
        info = path.lstat()
    except OSError:
        return None
    if not stat.S_ISREG(info.st_mode):
        raise FreezeError(f"{name}: manifest is not a regular file (symlink or special file)")
    if info.st_size > MAX_MANIFEST_BYTES:
        raise FreezeError(f"{name}: {info.st_size} bytes exceeds the {MAX_MANIFEST_BYTES}-byte limit")
    with path.open("rb") as handle:
        data = handle.read(MAX_MANIFEST_BYTES + 1)
    if len(data) > MAX_MANIFEST_BYTES:
        raise FreezeError(f"{name}: grew past the size limit while being read")
    return data.decode("utf-8", errors="replace")


@dataclass(frozen=True)
class Package:
    path: str  # code/packages/<lang>/<name>
    language: str
    name: str  # canonical directory name
    deps: frozenset[str]  # canonical names of everything it declares, minus itself


def package_of(name: str) -> tuple[str, str, str, list[str]] | None:
    """Split a tracked path into (package path, language, dir name, rest)."""

    parts = PurePosixPath(name).parts
    if len(parts) < 5 or parts[0] != "code" or parts[1] not in PACKAGE_ROOTS:
        return None
    return "/".join(parts[:4]), parts[2], parts[3], list(parts[4:])


def collect_packages(root: Path) -> dict[str, Package]:
    raw: dict[str, set[str]] = {}
    info: dict[str, tuple[str, str]] = {}
    for name in tracked_files(root):
        located = package_of(name)
        if located is None:
            continue
        pkg_path, language, dirname, rest = located
        info.setdefault(pkg_path, (language, dirname))
        raw.setdefault(pkg_path, set())
        if len(rest) - 1 > MAX_MANIFEST_DEPTH:
            continue
        text = None
        filename = rest[-1]
        # Cheap pre-filter so we only open files that could be manifests.
        if not (
            filename in ("Cargo.toml", "pyproject.toml", "package.json", "go.mod", "Gemfile",
                         "Makefile.PL", "cpanfile", "mix.exs")
            or filename.endswith((".gemspec", ".rockspec", ".cabal", *GENERIC_SUFFIXES))
            or filename in GENERIC_MANIFESTS
        ):
            continue
        text = read_manifest(root, name)
        if text is None:
            continue
        names = parse_manifest(filename, text, name)
        if names:
            raw[pkg_path].update(canonical(item) for item in names)
    packages: dict[str, Package] = {}
    for pkg_path, deps in raw.items():
        language, dirname = info[pkg_path]
        own = canonical(dirname)
        packages[pkg_path] = Package(pkg_path, language, own, frozenset(deps - {own, ""}))
    return packages


@dataclass(frozen=True)
class Entry:
    """What the gate records for one package."""

    route_a: bool  # the package is itself Route A by name
    depends_on: tuple[str, ...]  # sorted Route-A names it declares

    def as_json(self, language: str) -> dict[str, object]:
        return {"language": language, "route_a": self.route_a, "depends_on": list(self.depends_on)}


def analyse(packages: dict[str, Package]) -> tuple[dict[str, Entry], list[str]]:
    """Return (entries for every package that touches Route A, classification errors)."""

    # Fixed point: a wrapper that depends on Route A is Route A for its language.
    wrappers: dict[str, set[str]] = {}
    changed = True
    while changed:
        changed = False
        for pkg in packages.values():
            known = frozenset(wrappers.get(pkg.language, set()))
            if pkg.name in WRAPPER_NAMES and pkg.name not in known and any(
                is_route_a_name(dep, pkg.language, known) for dep in pkg.deps
            ):
                wrappers.setdefault(pkg.language, set()).add(pkg.name)
                changed = True
    entries: dict[str, Entry] = {}
    problems: list[str] = []
    for pkg_path, pkg in sorted(packages.items()):
        known = frozenset(wrappers.get(pkg.language, set()))
        deps = tuple(sorted(d for d in pkg.deps if is_route_a_name(d, pkg.language, known)))
        itself = is_route_a_name(pkg.name, pkg.language, known)
        if pkg.name.endswith("-ir-compiler") and not is_classified_frontend(pkg.name):
            problems.append(
                f"{pkg_path}: unclassified `*-ir-compiler` package. Decide whether it emits "
                "IrProgram (Route A) or IIR (Route B) and add it to ROUTE_A_FRONTENDS or "
                "IIR_FRONTENDS in code/scripts/compiler_ir_freeze.py."
            )
        if deps or itself:
            entries[pkg_path] = Entry(itself, deps)
    return entries, problems


# ---------------------------------------------------------------------------
# Allowlist
# ---------------------------------------------------------------------------


def unique_json_object(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result: dict[str, object] = {}
    for key, value in pairs:
        if key in result:
            raise FreezeError(f"duplicate JSON key {key!r}")
        result[key] = value
    return result


_PATH_RE = re.compile(r"^code/(?:packages|programs)/[a-z0-9]+/[A-Za-z0-9_.\-]+$")
_NAME_RE = re.compile(r"^[a-z0-9][a-z0-9\-]*$")


def validate_allowlist(document: object, label: str) -> dict[str, Entry]:
    if not isinstance(document, dict) or document.get("schema") != SCHEMA_VERSION:
        raise FreezeError(f"{label}: expected an object with schema {SCHEMA_VERSION}")
    packages = document.get("packages")
    if not isinstance(packages, dict):
        raise FreezeError(f"{label}: `packages` must be an object")
    result: dict[str, Entry] = {}
    for path, body in packages.items():
        where = f"{label}: packages[{path!r}]"
        if not _PATH_RE.match(path):
            raise FreezeError(f"{where}: malformed package path")
        if not isinstance(body, dict) or set(body) != {"language", "route_a", "depends_on"}:
            raise FreezeError(f"{where}: needs exactly language, route_a, depends_on")
        if body["language"] != path.split("/")[2]:
            raise FreezeError(f"{where}: language does not match the path")
        if not isinstance(body["route_a"], bool):
            raise FreezeError(f"{where}: route_a must be a boolean")
        deps = body["depends_on"]
        if not isinstance(deps, list) or not all(isinstance(d, str) and _NAME_RE.match(d) for d in deps):
            raise FreezeError(f"{where}: depends_on must be a list of canonical names")
        if deps != sorted(set(deps)):
            raise FreezeError(f"{where}: depends_on must be sorted and unique")
        if not deps and not body["route_a"]:
            raise FreezeError(f"{where}: entry has neither dependencies nor route_a (delete it)")
        result[path] = Entry(body["route_a"], tuple(deps))
    return result


def render_allowlist(entries: dict[str, Entry]) -> str:
    document = {
        "schema": SCHEMA_VERSION,
        "spec": SPEC_PATH,
        "about": (
            "Every package that depends on, or is itself, a Route-A (compiler-IR) "
            "package. A ratchet: it may only shrink. See the spec and "
            "code/scripts/compiler_ir_freeze.py."
        ),
        "packages": {
            path: entry.as_json(path.split("/")[2]) for path, entry in sorted(entries.items())
        },
    }
    return json.dumps(document, indent=2) + "\n"


def load_allowlist(path: Path) -> dict[str, Entry]:
    try:
        text = path.read_text(encoding="utf-8")
        document = json.loads(text, object_pairs_hook=unique_json_object)
    except (OSError, json.JSONDecodeError) as error:
        raise FreezeError(f"cannot read {path}: {error}") from error
    return validate_allowlist(document, str(path))


def load_base_allowlist(root: Path, ref: str, path: Path) -> dict[str, Entry] | None:
    """The allowlist at a trusted ref, or None if that ref predates the gate."""

    if not ref or ref.startswith("-") or any(c.isspace() or ord(c) < 32 for c in ref):
        raise FreezeError(f"invalid freeze base ref {ref!r}")
    revision = subprocess.run(
        ["git", "rev-parse", "--verify", f"{ref}^{{commit}}"],
        cwd=root, check=False, capture_output=True, text=True,
    )
    if revision.returncode != 0:
        raise FreezeError(f"cannot resolve freeze base ref {ref!r}")
    sha = revision.stdout.strip()
    listing = subprocess.run(
        ["git", "ls-tree", "--name-only", sha, "--", path.as_posix()],
        cwd=root, check=True, capture_output=True, text=True,
    )
    if not listing.stdout.strip():
        return None
    shown = subprocess.run(
        ["git", "show", f"{sha}:{path.as_posix()}"],
        cwd=root, check=True, capture_output=True, text=True,
    )
    try:
        document = json.loads(shown.stdout, object_pairs_hook=unique_json_object)
    except json.JSONDecodeError as error:
        raise FreezeError(f"cannot read {ref}:{path}: {error}") from error
    return validate_allowlist(document, f"{ref}:{path}")


# ---------------------------------------------------------------------------
# The ratchet
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class Verdict:
    new_dependents: list[str]
    stale: list[str]
    growth: list[str]
    problems: list[str]

    @property
    def ok(self) -> bool:
        return not (self.new_dependents or self.stale or self.growth or self.problems)


def _describe(entry: Entry) -> str:
    parts = []
    if entry.depends_on:
        parts.append("depends on " + ", ".join(entry.depends_on))
    if entry.route_a:
        parts.append("is itself a Route-A package by name")
    return "; ".join(parts)


def evaluate(
    found: dict[str, Entry],
    allow: dict[str, Entry],
    base: dict[str, Entry] | None,
    problems: list[str] | None = None,
) -> Verdict:
    new: list[str] = []
    stale: list[str] = []
    for path, entry in sorted(found.items()):
        listed = allow.get(path)
        if listed is None:
            new.append(f"{path}: {_describe(entry)}")
            continue
        for dep in sorted(set(entry.depends_on) - set(listed.depends_on)):
            new.append(f"{path}: gained a dependency on {dep}")
        if entry.route_a and not listed.route_a:
            new.append(f"{path}: is now a Route-A package by name")
    for path, listed in sorted(allow.items()):
        entry = found.get(path)
        if entry is None:
            stale.append(f"{path}: no longer depends on Route A or no longer exists ({_describe(listed)})")
            continue
        for dep in sorted(set(listed.depends_on) - set(entry.depends_on)):
            stale.append(f"{path}: no longer depends on {dep}")
        if listed.route_a and not entry.route_a:
            stale.append(f"{path}: is no longer a Route-A package by name")
    growth: list[str] = []
    if base is not None:
        for path, entry in sorted(allow.items()):
            before = base.get(path)
            if before is None:
                growth.append(f"new allowlist entry {path}: {_describe(entry)}")
                continue
            for dep in sorted(set(entry.depends_on) - set(before.depends_on)):
                growth.append(f"{path}: allowlist gained {dep}")
            if entry.route_a and not before.route_a:
                growth.append(f"{path}: allowlist turned route_a on")
    return Verdict(new, stale, growth, list(problems or []))


def render_failure(verdict: Verdict) -> str:
    out = [f"compiler-IR freeze gate failed (LANG106; see {SPEC_PATH})."]
    if verdict.new_dependents:
        out.append(
            "\nNew dependents on Route A (compiler-ir, ir-optimizer, ir-to-*, Route-A "
            "*-ir-compiler). Route A is frozen: build on Route B (IIR) instead. Do NOT add "
            "the package to the allowlist to make this pass:"
        )
        out.extend(f"  {line}" for line in verdict.new_dependents)
    if verdict.stale:
        out.append(
            "\nStale allowlist entries (the dependency is gone; delete the entry in the same "
            "change so it cannot quietly return):"
        )
        out.extend(f"  {line}" for line in verdict.stale)
    if verdict.growth:
        out.append("\nThe allowlist grew relative to the base ref (it may only shrink):")
        out.extend(f"  {line}" for line in verdict.growth)
    if verdict.problems:
        out.append("\nUnclassified packages:")
        out.extend(f"  {line}" for line in verdict.problems)
    return "\n".join(out)


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = parser.add_subparsers(dest="command", required=True)
    for name in ("check", "seed", "inventory"):
        p = sub.add_parser(name)
        p.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[2])
        p.add_argument("--allowlist", type=Path)
        if name == "check":
            p.add_argument("--base-ref", help="compare the allowlist with its content at this git ref")
    return parser.parse_args(argv)


def run(args: argparse.Namespace) -> int:
    root = args.root.resolve()
    allow_path = args.allowlist or root / DEFAULT_ALLOWLIST
    packages = collect_packages(root)
    found, problems = analyse(packages)
    if args.command == "inventory":
        print(render_allowlist(found), end="")
        return 0
    if args.command == "seed":
        if problems:
            raise FreezeError("; ".join(problems))
        allow_path.parent.mkdir(parents=True, exist_ok=True)
        allow_path.write_text(render_allowlist(found), encoding="utf-8")
        print(f"wrote {len(found)} entries to {allow_path}")
        return 0
    allow = load_allowlist(allow_path)
    base = None
    if args.base_ref:
        try:
            relative = allow_path.resolve().relative_to(root)
        except ValueError as error:
            raise FreezeError("the allowlist must be inside the repository when --base-ref is used") from error
        base = load_base_allowlist(root, args.base_ref, relative)
        if base is None:
            print(
                f"note: {args.base_ref} has no compiler-IR freeze allowlist yet; "
                "treating this as the bootstrap and skipping the growth comparison."
            )
    verdict = evaluate(found, allow, base, problems)
    if not verdict.ok:
        print(render_failure(verdict), file=sys.stderr)
        return 1
    by_language: dict[str, int] = {}
    for path in allow:
        by_language[path.split("/")[2]] = by_language.get(path.split("/")[2], 0) + 1
    summary = ", ".join(f"{lang}={n}" for lang, n in sorted(by_language.items()))
    print(f"compiler-IR freeze ok: {len(allow)} frozen packages ({summary}).")
    return 0


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    try:
        return run(args)
    except FreezeError as error:
        print(error, file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
