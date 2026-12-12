"""Keep the source-input boundary, the language registry, and every copy in sync.

The problem this solves
=======================

``code/specs/fixtures/build-tool-v1/repository-source-input-boundary.json``
lists, for a few boundaries, *every package that has some property* (every Rust
crate that loads ``rust_library.star``, every TypeScript workspace root, ...).
Those lists are recomputed from the repository by
``build_tool_conformance.expected_repository_source_exact_roots`` and compared
against the fixture by the corpus test.  Every new package therefore changed:

1. the fixture itself,
2. the C# projection   (``SourceInputRegistries.Generated.cs``),
3. the Swift projection (``RepositorySourceInputBoundary.swift``),
4. the boundary digest, which is pinned in 27 files across five languages
   (and, since the registry digest feeds it, the registry digest and its
   copies; see below),
5. the summary and scalar boundary/input counts in the Python corpus test,
   plus the boundary, input, and distinct-path count assertions in Swift and C#.

Doing that by hand was error-prone (it needed four follow-up PRs) and, worse,
the corpus test only runs on PRs the CI gate thinks are relevant, so the PR that
*added* the package merged green and broke main.

The model
=========

Think of the boundary as a tiny build system with one input and many outputs::

    repository tree --(discovery)--> exact_roots --(json)--> fixture
                                                      |
                          +---------------------------+------------------+
                          v                           v                  v
                  C# / Swift projection         SHA-256 digest      scope counts
                                                      |
                                  6 digest pins in 5 languages + case fixtures

``plan()`` computes *every* output in memory and compares it with what is on
disk.  ``sync-boundary`` writes the differences; ``sync-boundary --check``
only reports them.  Because both use the same plan, "check passes" is exactly
"sync would change nothing".

The second digest: the language source-input registry
=====================================================

``language-source-input-registry.json`` is the canonical per-language table of
source-input rules.  Its domain-separated digest
(``build_tool_conformance.source_input_registry_digest``) is a second thing that
used to be copied by hand, and the boundary fixture pins it too
(``language_source_input_registry_sha256``).  A PR that added a registry entry
re-pinned it by hand; a later merge of ``main`` that "took main's side" quietly
reverted a hand pin, ``sync-boundary --check`` still passed, and the Swift and
C# tests failed only on the Windows full build (#20600, #20623).  So the same
command now owns it as well.  Three kinds of copy exist, handled differently
on purpose::

    kind                        examples                         what we do
    --------------------------  -------------------------------  -----------
    hand pins of the digest     SourceHashing.cs, Hasher.swift,  REWRITE
                                HashingSpec.hs, case fixtures
    byte copies of the JSON     perl/python/ruby/typescript      REWRITE
                                language_source_input_registry.json
    the Lua table               source_registry_data.lua         REWRITE
                                (rendered by render_lua_registry)
    generated data embeds       Go/Haskell/Swift/C# literals,    CHECK ONLY
                                Elixir base64

A generated embed carries the registry *data* in a language-specific form.
Rewriting the digest beside stale data would make the drift invisible, so those
files are only compared with the registry (parsed JSON equality; digest
equality where one sits beside the data) and a mismatch is an error that names
the generator to run.  Regenerate first, then run ``sync-boundary``.

Failing closed
==============

Each place we rewrite is located by an *exact, anchored* pattern that must
match exactly the expected number of times.  If a pattern finds nothing, or
finds something twice, or a file has moved, the tool stops with an error
instead of guessing.  It never does a blind search-and-replace of a digest
across the repository.  The one repository-wide safety net is a *bounded scan*
for the old digest in the build-tool lanes, which refuses to continue if the
digest is pinned somewhere this module does not know about.
"""

from __future__ import annotations

import argparse
import base64
import copy
import difflib
import json
import os
import re
import sys
import tempfile
from collections.abc import Callable, Iterable
from dataclasses import dataclass, field
from pathlib import Path

import build_tool_conformance as runner

#: The command a human runs to repair drift.  Quoted in every failure message.
SYNC_COMMAND = "python3 code/scripts/build_tool_conformance.py sync-boundary"

FIXTURE_DIR = Path("code/specs/fixtures/build-tool-v1")
FIXTURE_PATH = FIXTURE_DIR / "repository-source-input-boundary.json"
SCHEMA_PATH = FIXTURE_DIR / "repository-source-input-boundary.schema.json"
REGISTRY_PATH = FIXTURE_DIR / "language-source-input-registry.json"
CASES_DIR = FIXTURE_DIR / "cases"
PYTHON_TEST_PATH = Path("code/scripts/tests/test_build_tool_conformance_runner.py")

HEX64 = r"[0-9a-f]{64}"


class SyncError(Exception):
    """The boundary cannot be synchronised safely; a human must look."""


# --------------------------------------------------------------------------
# Where the digest is pinned.  Each entry is (path, anchored regex).  The regex
# has exactly three groups: text before the digest, the digest, text after.
# --------------------------------------------------------------------------
DIGEST_PINS: tuple[tuple[Path, str], ...] = (
    (
        Path("code/programs/go/build-tool/internal/graphdiff/graphdiff_test.go"),
        rf'(\tif digest != ")({HEX64})(" \{{\n\t\tt\.Fatalf\("boundary digest = %s", digest\))',
    ),
    (
        Path("code/programs/dotnet/build-tool-csharp/SourceHashing.cs"),
        rf'(public const string RepositorySourceInputBoundaryDigest =\n\s+")({HEX64})(";)',
    ),
    (
        Path(
            "code/programs/dotnet/build-tool-csharp/tests/BuildTool.CSharp.Tests/"
            "HasherConformanceTests.cs"
        ),
        rf'(Assert\.Equal\(\n\s+")({HEX64})(",\n\s+Hasher\.RepositorySourceInputBoundaryDigest\);)',
    ),
    (
        Path("code/programs/swift/build-tool/Sources/BuildToolCore/Hasher.swift"),
        rf'(static let repositorySourceInputBoundaryDigest =\n\s+")({HEX64})(")',
    ),
    (
        Path(
            "code/programs/swift/build-tool/Tests/BuildToolCoreTests/HasherTests.swift"
        ),
        rf'(Hasher\.repositorySourceInputBoundaryDigest\n\s+== ")({HEX64})(")',
    ),
    (
        PYTHON_TEST_PATH,
        rf'(runner\.repository_source_input_boundary_digest\(boundary\),\n\s+")({HEX64})(",)',
    ),
)

#: Every case fixture that pins the digest does so with this exact key.
CASE_PIN = rf'("boundary_sha256": ")({HEX64})(")'

#: ... and the registry digest with this one (quoted on both sides, so the
#: boundary fixture's ``language_source_input_registry_sha256`` is not a match).
REGISTRY_CASE_PIN = rf'("registry_sha256": ")({HEX64})(")'

_PROGRAMS = Path("code/programs")

#: Where the *registry* digest is pinned by hand: ``(path, anchored regex)``,
#: three groups as in ``DIGEST_PINS``.  Several files also pin the boundary
#: digest, so each pattern is anchored on the identifier of the registry
#: constant or accessor it sits beside.
REGISTRY_DIGEST_PINS: tuple[tuple[Path, str], ...] = (
    (
        _PROGRAMS / "dotnet/build-tool-csharp/SourceHashing.cs",
        rf'(public const string LanguageSourceInputRegistryDigest =\n\s+")({HEX64})(";)',
    ),
    (
        _PROGRAMS
        / "dotnet/build-tool-csharp/tests/BuildTool.CSharp.Tests/HasherConformanceTests.cs",
        rf'(Assert\.Equal\(\n\s+")({HEX64})(",\n\s+Hasher\.LanguageSourceInputRegistryDigest\);)',
    ),
    (
        _PROGRAMS / "elixir/build-tool/test/source_input_registry_test.exs",
        rf'(@registry_digest ")({HEX64})(")',
    ),
    (
        _PROGRAMS / "go/build-tool/internal/validator/package_roots_test.go",
        rf'(hasher\.SourceInputRegistryDigest\(\) != ")({HEX64})(")',
    ),
    (
        _PROGRAMS / "haskell/build-tool/src/LanguageSourceInputRegistry.hs",
        rf'(\nlanguageSourceInputRegistryDigest =\n\s+")({HEX64})(")',
    ),
    (
        _PROGRAMS / "haskell/build-tool/test/HashingSpec.hs",
        rf'(languageSourceInputRegistryDigest\n\s+`shouldBe` ")({HEX64})(")',
    ),
    (
        _PROGRAMS / "lua/build-tool/tests/test_source_hashing.lua",
        rf'(assert\.equals\(\n\s+")({HEX64})(",\n\s+SourceHashing\.registry_digest\(\))',
    ),
    (
        _PROGRAMS / "perl/build-tool/t/16-source-registry.t",
        rf"(\$h->registry_digest\(\), ')({HEX64})(')",
    ),
    (
        _PROGRAMS / "ruby/build-tool/test/test_hasher.rb",
        rf'(assert_equal ")({HEX64})(",\n\s+BuildTool::Hasher\.source_input_registry_digest)',
    ),
    (
        _PROGRAMS / "swift/build-tool/Sources/BuildToolCore/Hasher.swift",
        rf'(static let languageSourceInputRegistryDigest =\n\s+")({HEX64})(")',
    ),
    (
        _PROGRAMS / "swift/build-tool/Tests/BuildToolCoreTests/HasherTests.swift",
        rf'(Hasher\.languageSourceInputRegistryDigest\n\s+== ")({HEX64})(")',
    ),
    (
        _PROGRAMS / "typescript/build-tool/tests/hasher.test.ts",
        rf'(expect\(sourceInputRegistryDigest\(\)\)\.toBe\(\n\s+")({HEX64})(",)',
    ),
)

#: Byte-identical copies of the registry JSON, shipped inside each package.
#: Rewritten from the fixture (they are the fixture, not a rendering of it).
REGISTRY_BYTE_COPIES: tuple[Path, ...] = (
    _PROGRAMS
    / "perl/build-tool/lib/CodingAdventures/BuildTool/language-source-input-registry.json",
    _PROGRAMS / "python/build-tool/src/build_tool/language_source_input_registry.json",
    _PROGRAMS / "ruby/build-tool/lib/build_tool/language_source_input_registry.json",
    _PROGRAMS / "typescript/build-tool/src/language-source-input-registry.json",
)


@dataclass(frozen=True)
class GeneratedEmbed:
    """A generated file that embeds the registry *data*.  Checked, never rewritten.

    ``kind`` selects how the embedded data is read back (``json:<start>|<end>``
    style markers, ``haskell`` string list, ``base64``), or is ``digest`` when
    only a digest beside the data can be compared.  ``digest_pattern`` is the
    anchored 3-group regex of a digest stored in the same file, if any.
    """

    path: Path
    kind: str
    generator: str
    start: str = ""
    end: str = ""
    digest_pattern: str | None = None


# --------------------------------------------------------------------------
# The Lua projection.  The Lua build tool cannot parse JSON without a
# third-party library, so it embeds the registry as a Lua table.  Unlike the
# generated embeds above, the rendering is fully specified here, so
# sync-boundary owns the file and rewrites it: a registry change can never
# leave the Lua data behind, and a hand edit (once a new entry was pasted
# inside its neighbour) is put right on the next run.
#
# The layout matches the committed file byte for byte: keys sorted and written
# as ["key"] = value, list order kept, a comma after every element and field,
# {} for an empty list or object, two-space indentation, double-quoted strings
# with backslash, quote and control characters escaped, integers in decimal.
# Floats and nulls never occur in the registry and are refused, not guessed.
# code/programs/lua/build-tool/tools/generate_source_registry_data.py calls
# render_lua_registry too, so there is one renderer, not two.
# --------------------------------------------------------------------------
LUA_REGISTRY_PROJECTION = (
    _PROGRAMS / "lua/build-tool/lib/build_tool/source_registry_data.lua"
)

_LUA_HEADER = (
    "-- Generated from the reviewed language source-input registry.\n"
    "-- Reviewed package-data projection; tests check the full registry and digest.\n"
)


def _lua_string(value: str) -> str:
    """Return ``value`` as a double-quoted Lua string literal."""

    escapes = {"\\": "\\\\", '"': '\\"', "\n": "\\n", "\t": "\\t", "\r": "\\r"}
    out = []
    for ch in value:
        if ch in escapes:
            out.append(escapes[ch])
        elif ord(ch) < 0x20 or ord(ch) == 0x7F:
            out.append(f"\\{ord(ch):03d}")
        else:
            out.append(ch)
    return '"' + "".join(out) + '"'


def _lua_value(value: object, indent: int) -> str:
    """Render ``value`` as a Lua expression whose nested lines sit at ``indent``."""

    pad = "  " * (indent + 1)
    close = "  " * indent
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, int):
        return str(value)
    if isinstance(value, str):
        return _lua_string(value)
    if isinstance(value, list):
        if not value:
            return "{}"
        items = "".join(f"{pad}{_lua_value(item, indent + 1)},\n" for item in value)
        return "{\n" + items + close + "}"
    if isinstance(value, dict):
        if not value:
            return "{}"
        fields = "".join(
            f"{pad}[{_lua_string(key)}] = {_lua_value(value[key], indent + 1)},\n"
            for key in sorted(value)
        )
        return "{\n" + fields + close + "}"
    raise SyncError(
        f"registry value of type {type(value).__name__} has no defined Lua rendering"
    )


def render_lua_registry(registry: dict, digest: str) -> str:
    """Return the full text of the Lua build tool's embedded registry file."""

    return f"{_LUA_HEADER}return {{ digest = {_lua_string(digest)}, data = {_lua_value(registry, 0)} }}\n"


GENERATED_EMBEDS: tuple[GeneratedEmbed, ...] = (
    GeneratedEmbed(
        _PROGRAMS
        / "go/build-tool/internal/hasher/language_source_input_registry_generated.go",
        "json",
        "pwsh code/programs/go/build-tool/tools/generate-language-source-input-registry.ps1",
        start="const languageSourceInputRegistryJSON = `\n",
        end="\n`",
        digest_pattern=rf'(const languageSourceInputRegistryDigest = ")({HEX64})(")',
    ),
    GeneratedEmbed(
        _PROGRAMS / "haskell/build-tool/src/LanguageSourceInputRegistryData.hs",
        "haskell",
        "pwsh code/programs/haskell/build-tool/tools/generate-language-source-input-registry.ps1",
        start="Text.unlines\n        [\n",
        end="\n        ]",
    ),
    GeneratedEmbed(
        _PROGRAMS
        / "swift/build-tool/Sources/BuildToolCore/LanguageSourceInputRegistry.swift",
        "json",
        "pwsh code/programs/swift/build-tool/tools/generate-language-source-input-registry.ps1",
        start='private static let embeddedJSON = #"""\n',
        end='\n        """#',
    ),
    GeneratedEmbed(
        _PROGRAMS / "dotnet/build-tool-csharp/SourceInputRegistries.Generated.cs",
        "json",
        "pwsh code/programs/dotnet/build-tool-csharp/tools/generate-source-input-registries.ps1",
        start='internal const string LanguageJson = """\n',
        end='\n""";',
    ),
    GeneratedEmbed(
        _PROGRAMS / "elixir/build-tool/lib/build_tool/source_input_registry_data.ex",
        "base64",
        "python3 code/programs/elixir/build-tool/scripts/sync_source_input_registry.py",
        start="@encoded [\n",
        end="\n  ]",
    ),
)

#: The summary dict the Python test pins.  Group 1 is everything up to the
#: first number; groups 2-5 are the text between numbers and after the last.
COUNT_PIN = (
    r'(self\.assertEqual\(\n\s+summary,\n\s+\{\n\s+"boundary_count": )\d+'
    r'(,\n\s+"input_count": )\d+'
    r'(,\n\s+"scope_count": )\d+'
    r'(,\n\s+"authorization_count": )\d+'
    r"(,\n)"
)

#: Count assertions that describe the canonical boundary in native or corpus
#: tests.  These are not copies of the digest: they are independently useful
#: shape checks, and therefore remain literal assertions in each test.  The
#: producer owns only their numeric expectations.  Each pattern is anchored
#: on the assertion's subject and must match exactly once before any output is
#: planned.
SWIFT_BOUNDARY_COUNT_PIN = (
    r'(#expect\(checked\.boundaries\.count == )\d+(\))'
)
SWIFT_INPUT_COUNT_PIN = (
    r'(#expect\(checked\.boundaries\.flatMap\(\\\.inputs\)\.count == )\d+(\))'
)
SWIFT_DISTINCT_PATH_COUNT_PIN = (
    r'(#expect\(Set\(checked\.boundaries\.flatMap\(\\\.inputs\)'
    r'\.map\(\\\.path\)\)\.count == )\d+(\))'
)
CSHARP_BOUNDARY_COUNT_PIN = (
    r'(Assert\.Equal\()\d+(,\s*checkedBoundary\.RootElement'
    r'\.GetProperty\("boundaries"\)\.GetArrayLength\(\)\);)'
)
PYTHON_BOUNDARY_COUNT_PIN = (
    r'(self\.assertEqual\(summary\["repository_source_boundary_count"\], )\d+(\))'
)
PYTHON_INPUT_COUNT_PIN = (
    r'(self\.assertEqual\(summary\["repository_source_input_count"\], )\d+(\))'
)
NATIVE_COUNT_PINS: tuple[tuple[Path, str, str], ...] = (
    (
        Path(
            "code/programs/swift/build-tool/Tests/BuildToolCoreTests/HasherTests.swift"
        ),
        SWIFT_BOUNDARY_COUNT_PIN,
        "boundary_count",
    ),
    (
        Path(
            "code/programs/swift/build-tool/Tests/BuildToolCoreTests/HasherTests.swift"
        ),
        SWIFT_INPUT_COUNT_PIN,
        "input_count",
    ),
    (
        Path(
            "code/programs/swift/build-tool/Tests/BuildToolCoreTests/HasherTests.swift"
        ),
        SWIFT_DISTINCT_PATH_COUNT_PIN,
        "distinct_path_count",
    ),
    (
        Path(
            "code/programs/dotnet/build-tool-csharp/tests/BuildTool.CSharp.Tests/"
            "HasherConformanceTests.cs"
        ),
        CSHARP_BOUNDARY_COUNT_PIN,
        "boundary_count",
    ),
    (PYTHON_TEST_PATH, PYTHON_BOUNDARY_COUNT_PIN, "boundary_count"),
    (PYTHON_TEST_PATH, PYTHON_INPUT_COUNT_PIN, "input_count"),
)

#: The directories scanned for *unregistered* copies of a stale digest.  Every
#: non-binary file below them is read; there is no suffix allowlist, so a pin
#: in a language this module has never heard of is still found.
SCAN_ROOTS = (
    "code/programs",
    "code/scripts",
    "code/specs/fixtures/build-tool-v1",
    ".github",
)

#: Generated or vendored directories that are never scanned.
SCAN_SKIP_DIRS = frozenset(
    {".git", "node_modules", "target", ".build", "bin", "obj", ".gradle", "__pycache__"}
)

#: Dated narrative that deliberately keeps the digest an earlier PR validated.
#: These record history, not a live pin, and must never be rewritten.
NARRATIVE_EXCLUSIONS = frozenset(
    {
        Path("code/specs/package-parity-roadmap.md"),
        Path(".claude/package-parity-loop-state.json"),
    }
)


# --------------------------------------------------------------------------
# Projections: the JSON document embedded verbatim in C# and Swift sources.
# --------------------------------------------------------------------------


@dataclass(frozen=True)
class Projection:
    """A source file embedding the fixture text between two exact markers."""

    path: Path
    start: str  # text that ends the line opening the literal
    end: str  # text that begins the line closing the literal
    indent: str  # prefix added to every non-empty embedded line


PROJECTIONS = (
    Projection(
        Path(
            "code/programs/dotnet/build-tool-csharp/SourceInputRegistries.Generated.cs"
        ),
        start='internal const string RepositoryBoundaryJson = """\n',
        end='\n""";',
        indent="",
    ),
    Projection(
        Path(
            "code/programs/swift/build-tool/Sources/BuildToolCore/"
            "RepositorySourceInputBoundary.swift"
        ),
        start='private static let embeddedJSON = #"""\n',
        end='\n        """#',
        indent="        ",
    ),
)


def render_projection(projection: Projection, fixture_text: str, current: str) -> str:
    """Return ``current`` with the embedded JSON replaced by ``fixture_text``."""

    # The opener must be unambiguous.  The closer need not be unique (the C#
    # file closes an earlier, unrelated literal with the same text), so take
    # the first one *after* the opener and insist that one exists.
    if current.count(projection.start) != 1:
        raise SyncError(
            f"{projection.path}: expected exactly one "
            f"{projection.start.strip()!r} opener; the projection format is "
            "not recognised"
        )
    begin = current.index(projection.start) + len(projection.start)
    finish = current.find(projection.end, begin)
    if finish < 0:
        raise SyncError(
            f"{projection.path}: no {projection.end.strip()!r} closer after the "
            "opener; the projection format is not recognised"
        )
    body = "\n".join(
        projection.indent + line if line else line
        for line in fixture_text.rstrip("\n").split("\n")
    )
    return current[:begin] + body + current[finish:]


# --------------------------------------------------------------------------
# Small helpers for exact, counted replacement.
# --------------------------------------------------------------------------


def replace_exactly_once(path: Path, text: str, pattern: str, replacement: str) -> str:
    """Substitute ``replacement`` for the single match of ``pattern``."""

    matches = list(re.finditer(pattern, text))
    if len(matches) != 1:
        raise SyncError(
            f"{path}: expected exactly one match of the pinned-format pattern "
            f"{pattern!r}, found {len(matches)}; the file format is not recognised"
        )
    match = matches[0]
    return text[: match.start()] + match.expand(replacement) + text[match.end() :]


def pin_digest(
    path: Path, text: str, pattern: str, digest: str, label: str = "boundary"
) -> tuple[str, str]:
    """Rewrite the digest in ``text``; return ``(new_text, digest_found)``."""

    matches = list(re.finditer(pattern, text))
    if len(matches) != 1:
        raise SyncError(
            f"{path}: expected exactly one {label}-digest pin matching "
            f"{pattern!r}, found {len(matches)}; the pin format is not recognised"
        )
    match = matches[0]
    new = text[: match.start(2)] + digest + text[match.end(2) :]
    return new, match.group(2)


# --------------------------------------------------------------------------
# The plan.
# --------------------------------------------------------------------------


@dataclass
class SyncPlan:
    """Everything ``sync-boundary`` would change, computed without writing."""

    repo_root: Path
    old_digest: str
    new_digest: str
    summary: dict[str, int]
    #: path -> (current text, desired text); only entries that differ.
    changes: dict[Path, tuple[str, str]] = field(default_factory=dict)
    #: boundary id -> (roots to add, roots to drop)
    root_changes: dict[str, tuple[list[str], list[str]]] = field(default_factory=dict)
    #: the registry digest every copy must hold (the registry file is the input)
    registry_digest: str = ""
    #: registry digests found in pins / the boundary field that are not current
    stale_registry_digests: tuple[str, ...] = ()
    #: files whose registry digest or byte copy is stale, so ``--check`` can
    #: say *which* digest is out of date and where
    registry_drift: tuple[Path, ...] = ()
    #: files whose boundary digest pin is stale
    boundary_drift: tuple[Path, ...] = ()

    @property
    def in_sync(self) -> bool:
        return not self.changes

    def describe(self) -> str:
        """Human-readable account of exactly what is out of sync."""

        lines = []
        for boundary_id, (added, dropped) in sorted(self.root_changes.items()):
            for root in added:
                lines.append(f"  + {boundary_id}: {root}")
            for root in dropped:
                lines.append(f"  - {boundary_id}: {root}")
        if self.old_digest != self.new_digest:
            lines.append(f"  boundary digest: {self.old_digest}")
            lines.append(f"              ->   {self.new_digest}")
        if self.boundary_drift:
            lines.append("  stale BOUNDARY digest in:")
            lines.extend(f"    {path}" for path in self.boundary_drift)
        for stale in self.stale_registry_digests:
            lines.append(f"  registry digest: {stale}")
            lines.append(f"              ->   {self.registry_digest}")
        if self.registry_drift:
            lines.append("  stale REGISTRY digest / registry copy in:")
            lines.extend(f"    {path}" for path in self.registry_drift)
        lines.append(f"  files that would change ({len(self.changes)}):")
        for path in sorted(self.changes, key=str):
            lines.append(f"    {path}")
        return "\n".join(lines)

    def unified_diff(self, context: int = 0, limit: int = 40) -> str:
        """Unified diffs, each truncated to ``limit`` lines.

        The 21 case fixtures differ only by the digest line, which the digest
        summary already shows, so they are listed but not diffed.
        """

        chunks = []
        for path in sorted(self.changes, key=str):
            if CASES_DIR in path.parents:
                continue
            before, after = self.changes[path]
            diff = list(
                difflib.unified_diff(
                    before.splitlines(),
                    after.splitlines(),
                    f"a/{path}",
                    f"b/{path}",
                    lineterm="",
                    n=context,
                )
            )
            if len(diff) > limit:
                diff = [*diff[:limit], f"... ({len(diff) - limit} more diff lines)"]
            chunks.append("\n".join(diff))
        return "\n".join(chunks)


def _checked_path(repo_root: Path, path: Path) -> Path:
    """Return ``repo_root / path`` after refusing symlinks and escapes.

    A target that is a symlink could redirect a write (or a read) to a file the
    tool was never meant to touch, and a path that resolves outside the
    repository is never legitimate, so both are errors rather than followed.
    """

    full = repo_root / path
    if full.is_symlink():
        raise SyncError(f"{path}: is a symlink; refusing to read or write through it")
    try:
        full.resolve().relative_to(repo_root.resolve())
    except ValueError as error:
        raise SyncError(f"{path}: resolves outside the repository") from error
    return full


def _read(repo_root: Path, path: Path) -> str:
    full = _checked_path(repo_root, path)
    try:
        return full.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError) as error:
        raise SyncError(
            f"{path}: cannot read a file the boundary sync needs ({error})"
        ) from error


def _dump(document: object) -> str:
    """Canonical text of the fixture: 2-space indent, UTF-8, trailing newline."""

    return json.dumps(document, indent=2, ensure_ascii=False) + "\n"


def _scan_for_unregistered_pins(
    repo_root: Path, digests: set[str], registered: set[Path]
) -> dict[Path, set[str]]:
    """Find files outside ``registered`` that still hold a stale digest.

    Registered targets are excluded here only because ``plan`` checks their
    *desired* content directly (and the check-only generated embeds are
    verified against the registry).  Returns ``{path: stale digests found}``.  Every other non-binary file under
    ``SCAN_ROOTS`` is read; a file that cannot be read is an error, never a
    silent skip.
    """

    needles = [digest.encode("ascii") for digest in sorted(digests)]
    found: dict[Path, set[str]] = {}
    for scan_root in SCAN_ROOTS:

        def walk_error(error: OSError) -> None:
            raise SyncError(f"cannot scan a directory for stale pins: {error}")

        for directory, subdirectories, filenames in os.walk(
            repo_root / scan_root, onerror=walk_error
        ):
            subdirectories[:] = [d for d in subdirectories if d not in SCAN_SKIP_DIRS]
            for name in filenames:
                full = Path(directory) / name
                relative = full.relative_to(repo_root)
                if (
                    relative in registered
                    or relative in NARRATIVE_EXCLUSIONS
                    or full.is_symlink()
                ):
                    continue
                try:
                    data = full.read_bytes()
                except OSError as error:
                    raise SyncError(
                        f"{relative}: cannot be read while scanning for stale "
                        f"digest pins ({error})"
                    ) from error
                if b"\0" in data:  # binary: not a text pin site
                    continue
                hits = {n.decode("ascii") for n in needles if n in data}
                if hits:
                    found[relative] = hits
    return found


def _between(path: Path, text: str, start: str, end: str) -> str:
    """Text strictly between the one ``start`` marker and the next ``end``."""

    if text.count(start) != 1:
        raise SyncError(
            f"{path}: expected exactly one {start.strip()!r} opener in a "
            "generated registry embed; the format is not recognised"
        )
    begin = text.index(start) + len(start)
    finish = text.find(end, begin)
    if finish < 0:
        raise SyncError(
            f"{path}: no {end.strip()!r} closer after the opener of a "
            "generated registry embed; the format is not recognised"
        )
    return text[begin:finish]


def _embedded_registry(embed: GeneratedEmbed, text: str) -> object:
    """Read the registry document back out of a generated embed."""

    body = _between(embed.path, text, embed.start, embed.end)
    try:
        if embed.kind == "json":
            return json.loads(body)
        if embed.kind == "haskell":
            # One Haskell string literal per line; ``json.loads`` reads the
            # ``\"`` and ``\\`` escapes the generator emits, and anything
            # fancier is refused rather than guessed at.
            pieces = [json.loads(line.strip().rstrip(",")) for line in body.split("\n")]
            return json.loads("\n".join(pieces))
        if embed.kind == "base64":
            chunks = [line.strip().rstrip(",").strip('"') for line in body.split("\n")]
            return json.loads(base64.b64decode("".join(chunks), validate=True))
    except (ValueError, TypeError) as error:
        raise SyncError(
            f"{embed.path}: the embedded registry cannot be read back "
            f"({error}); regenerate it with: {embed.generator}"
        ) from error
    raise SyncError(f"{embed.path}: unknown embed kind {embed.kind!r}")


def check_generated_embeds(
    repo_root: Path, registry: object, registry_digest: str
) -> None:
    """Fail unless every generated registry embed matches the registry.

    These files are *never* rewritten here.  A digest rewritten next to data
    that no longer matches would turn a visible failure into a hidden one, so
    drift is reported with the exact generator that fixes it.
    """

    problems = []
    for embed in GENERATED_EMBEDS:
        text = _read(repo_root, embed.path)
        reason = None
        if embed.digest_pattern is not None:
            matches = list(re.finditer(embed.digest_pattern, text))
            if len(matches) != 1:
                raise SyncError(
                    f"{embed.path}: expected exactly one registry-digest pin "
                    f"matching {embed.digest_pattern!r}, found {len(matches)}; "
                    "the pin format is not recognised"
                )
            if matches[0].group(2) != registry_digest:
                reason = f"holds registry digest {matches[0].group(2)}"
        if (
            reason is None
            and embed.kind != "digest"
            and _embedded_registry(embed, text) != registry
        ):
            reason = "embeds registry data that differs from the checked registry"
        if reason:
            problems.append(f"  {embed.path}: {reason}\n    run: {embed.generator}")
    if problems:
        raise SyncError(
            "generated copies of the language source-input registry are stale "
            f"(current digest {registry_digest}).  sync-boundary does not "
            "rewrite generated data, because a digest rewritten beside stale "
            "data would hide the drift.  Regenerate, then re-run "
            f"sync-boundary:\n" + "\n".join(problems)
        )


def plan(
    repo_root: Path = runner.REPO_ROOT,
    *,
    discover: Callable[[Path], dict[str, list[str]]] | None = None,
) -> SyncPlan:
    """Compute the full synchronised state and diff it against the disk.

    ``discover`` exists so unit tests can supply roots without building a
    repository; production always uses the function the corpus test uses.
    """

    discover = discover or runner.expected_repository_source_exact_roots

    # 1. Current fixture, and proof that we understand its on-disk format.
    fixture_text = _read(repo_root, FIXTURE_PATH)
    try:
        current = json.loads(fixture_text)
    except json.JSONDecodeError as error:
        raise SyncError(f"{FIXTURE_PATH}: not valid JSON ({error})") from error
    if _dump(current) != fixture_text:
        raise SyncError(
            f"{FIXTURE_PATH}: not in canonical form (2-space indent, UTF-8, "
            "trailing newline); refusing to rewrite a file in an unknown format"
        )

    # 1b. The registry is an *input* (never rewritten); its digest is what
    #     every copy below must hold.  Generated data embeds are checked now:
    #     if one is stale nothing else is worth writing.
    registry_text = _read(repo_root, REGISTRY_PATH)
    if "\r" in registry_text:
        raise SyncError(f"{REGISTRY_PATH}: contains CR; the byte copies need LF")
    registry = runner.load_document(repo_root / REGISTRY_PATH)
    registry_digest = runner.source_input_registry_digest(registry)
    check_generated_embeds(repo_root, registry, registry_digest)

    # 2. Desired roots, from the shared discovery function.
    derived = discover(repo_root)
    boundaries = {entry["id"]: entry for entry in current["boundaries"]}
    desired = copy.deepcopy(current)
    # The boundary pins the registry digest; the validator rejects a mismatch,
    # so set the field first and let the C#/Swift projections follow.
    desired["language_source_input_registry_sha256"] = registry_digest
    desired_by_id = {entry["id"]: entry for entry in desired["boundaries"]}
    root_changes: dict[str, tuple[list[str], list[str]]] = {}
    for boundary_id, roots in derived.items():
        if boundary_id not in boundaries:
            raise SyncError(
                f"discovery produced boundary {boundary_id!r} which is not in "
                f"{FIXTURE_PATH}; add the boundary by hand first"
            )
        have = boundaries[boundary_id]["applies_to"]["exact_roots"]
        if have != roots:
            root_changes[boundary_id] = (
                [r for r in roots if r not in have],
                [r for r in have if r not in roots],
            )
        desired_by_id[boundary_id]["applies_to"]["exact_roots"] = list(roots)

    # 3. Validate the desired document with the production validator.  This is
    #    what rejects an emptied boundary, unsorted roots or case collisions.
    schema = runner.load_document(repo_root / SCHEMA_PATH)
    try:
        summary = runner._validate_repository_source_input_boundary(
            desired, schema, registry
        )
    except runner.ConformanceError as error:
        raise SyncError(
            f"the synchronised boundary is invalid ({error.code}: {error.message}); "
            "fix the boundary by hand"
        ) from error
    new_digest = runner.repository_source_input_boundary_digest(desired)
    desired_text = _dump(desired)

    targets: dict[Path, str] = {FIXTURE_PATH: desired_text}
    old_values: set[str] = set()

    def current_text(path: Path) -> str:
        return targets[path] if path in targets else _read(repo_root, path)

    # 4. Projections.
    for projection in PROJECTIONS:
        targets[projection.path] = render_projection(
            projection, desired_text, _read(repo_root, projection.path)
        )

    # 5. Digest pins in source files.
    drift_boundary: set[Path] = set()
    for path, pattern in DIGEST_PINS:
        text, found = pin_digest(path, current_text(path), pattern, new_digest)
        old_values.add(found)
        if found != new_digest:
            drift_boundary.add(path)
        targets[path] = text

    # 5b. Registry-digest pins and the byte copies of the registry JSON.
    old_registry_values: set[str] = {current["language_source_input_registry_sha256"]}
    drift_registry: set[Path] = set()
    if current["language_source_input_registry_sha256"] != registry_digest:
        drift_registry.add(FIXTURE_PATH)
    for path, pattern in REGISTRY_DIGEST_PINS:
        text, found = pin_digest(
            path, current_text(path), pattern, registry_digest, "registry"
        )
        old_registry_values.add(found)
        if found != registry_digest:
            drift_registry.add(path)
        targets[path] = text
    for path in REGISTRY_BYTE_COPIES:
        if _read(repo_root, path) != registry_text:
            drift_registry.add(path)
        targets[path] = registry_text
    lua_text = render_lua_registry(registry, registry_digest)
    if _read(repo_root, LUA_REGISTRY_PROJECTION) != lua_text:
        drift_registry.add(LUA_REGISTRY_PROJECTION)
    targets[LUA_REGISTRY_PROJECTION] = lua_text

    # 6. Digest pins in case fixtures: every file that has the key, no other.
    case_names = sorted(
        name for name in os.listdir(repo_root / CASES_DIR) if name.endswith(".json")
    )
    pinned_cases = 0
    pinned_registry_cases = 0
    for name in case_names:
        path = CASES_DIR / name
        text = _read(repo_root, path)
        for key, pattern, digest, olds, drift in (
            ("boundary_sha256", CASE_PIN, new_digest, old_values, drift_boundary),
            (
                "registry_sha256",
                REGISTRY_CASE_PIN,
                registry_digest,
                old_registry_values,
                drift_registry,
            ),
        ):
            occurrences = text.count(f'"{key}"')
            if occurrences == 0:
                continue
            matches = re.findall(pattern, text)
            if occurrences != len(matches):
                raise SyncError(
                    f"{path}: a {key} key does not hold a 64-hex digest "
                    "in the recognised format"
                )
            olds.update(match[1] for match in matches)
            if any(match[1] != digest for match in matches):
                drift.add(path)
            text = re.sub(pattern, rf"\g<1>{digest}\g<3>", text)
            if key == "boundary_sha256":
                pinned_cases += 1
            else:
                pinned_registry_cases += 1
        targets[path] = text
    if pinned_cases == 0:
        raise SyncError(
            f"{CASES_DIR}: no case fixture pins boundary_sha256; unexpected"
        )
    if pinned_registry_cases == 0:
        raise SyncError(
            f"{CASES_DIR}: no case fixture pins registry_sha256; unexpected"
        )

    # 7. Counts in the Python producer-test pin: one four-line dict, anchored
    #    on the `self.assertEqual(summary, {...})` before the digest assertion.
    test_text = replace_exactly_once(
        PYTHON_TEST_PATH,
        current_text(PYTHON_TEST_PATH),
        COUNT_PIN,
        r"\g<1>{boundary_count}\g<2>{input_count}\g<3>{scope_count}"
        r"\g<4>{authorization_count}\g<5>".format(**summary),
    )
    targets[PYTHON_TEST_PATH] = test_text

    # 7b. Every other literal test-count assertion describing this canonical
    #     model is also a producer-owned output.  Keep the assertions literal
    #     so each language independently checks its decoded production table;
    #     derive their values from the same validated desired document.
    native_counts = {
        "boundary_count": summary["boundary_count"],
        "input_count": summary["input_count"],
        "distinct_path_count": len(
            {
                entry["path"]
                for boundary in desired["boundaries"]
                for entry in boundary["inputs"]
            }
        ),
    }
    for path, pattern, metric in NATIVE_COUNT_PINS:
        replacement = r"\g<1>{value}\g<2>".format(
            value=native_counts[metric]
        )
        targets[path] = replace_exactly_once(
            path, current_text(path), pattern, replacement
        )

    # 8. Safety net.  A digest that is being replaced must not survive
    #    anywhere: not in a second place inside a file we rewrite (another key
    #    of a case fixture, a duplicated constant), and not in a file this
    #    module does not know about.
    old_digest = runner.repository_source_input_boundary_digest(current)
    stale_boundary = (old_values | {old_digest}) - {new_digest}
    stale_registry = old_registry_values - {registry_digest}
    kinds = (("boundary", stale_boundary), ("registry", stale_registry))
    for path in sorted(targets, key=str):
        for kind, digests in kinds:
            for digest in sorted(digests):
                if digest in targets[path]:
                    raise SyncError(
                        f"{path}: still contains the stale {kind} digest {digest} "
                        "after substitution (a second copy in an unrecognised "
                        "place); refusing to write a half-updated tree"
                    )
    # The check-only generated embeds hold the *current* registry digest here
    # (check_generated_embeds already refused otherwise), so they are known.
    registered = set(targets) | {embed.path for embed in GENERATED_EMBEDS}
    # Nothing is stale when the tree is already in sync; skip the wide scan.
    stale_all = stale_boundary | stale_registry
    unknown = (
        _scan_for_unregistered_pins(repo_root, stale_all, registered)
        if stale_all
        else {}
    )
    if unknown:
        listing = "\n".join(
            f"  {path}  ({'registry' if hits & stale_registry else 'boundary'} digest)"
            for path, hits in sorted(unknown.items(), key=lambda item: str(item[0]))
        )
        raise SyncError(
            "an old boundary or registry digest is pinned in files this tool "
            f"does not know how to rewrite:\n{listing}\n"
            "Teach build_tool_boundary_sync.DIGEST_PINS (boundary) or "
            "REGISTRY_DIGEST_PINS (registry) about them."
        )

    changes = {}
    for path, desired_content in targets.items():
        existing = _read(repo_root, path)
        if existing != desired_content:
            changes[path] = (existing, desired_content)

    if (stale_all or old_digest != new_digest) and not changes:
        raise SyncError(
            "the boundary changed but no file would be updated; refusing to "
            "report success"
        )
    return SyncPlan(
        repo_root=repo_root,
        old_digest=old_digest,
        new_digest=new_digest,
        summary=summary,
        changes=changes,
        root_changes=root_changes,
        registry_digest=registry_digest,
        stale_registry_digests=tuple(sorted(stale_registry)),
        registry_drift=tuple(sorted(drift_registry, key=str)),
        boundary_drift=tuple(sorted(drift_boundary, key=str)),
    )


def _atomic_write(path: Path, text: str) -> None:
    """Replace ``path`` with ``text`` atomically, keeping its permissions.

    The text goes to a temporary file in the same directory and is moved over
    the target with ``os.replace``.  A reader never sees a half-written file,
    and a link at ``path`` would be replaced rather than written through.
    """

    mode = path.stat().st_mode & 0o7777
    descriptor, temporary = tempfile.mkstemp(dir=path.parent, prefix=f".{path.name}.")
    try:
        with os.fdopen(descriptor, "w", encoding="utf-8", newline="") as handle:
            handle.write(text)
        os.chmod(temporary, mode)
        os.replace(temporary, path)
    except BaseException:
        if os.path.exists(temporary):
            os.unlink(temporary)
        raise


def apply(sync_plan: SyncPlan) -> list[Path]:
    """Write every change in ``sync_plan``; return the paths written."""

    # Validate every target before writing any, so a refused path leaves the
    # tree untouched.
    targets = {
        path: _checked_path(sync_plan.repo_root, path) for path in sync_plan.changes
    }
    written = []
    for path in sorted(sync_plan.changes, key=str):
        _atomic_write(targets[path], sync_plan.changes[path][1])
        written.append(path)
    return written


def run(
    arguments: Iterable[str] | None = None,
    repo_root: Path = runner.REPO_ROOT,
    *,
    discover: Callable[[Path], dict[str, list[str]]] | None = None,
) -> int:
    """Entry point for ``build_tool_conformance.py sync-boundary [--check]``.

    Exit codes: 0 in sync (or fixed), 1 ``--check`` found drift, 2 error.
    """

    parser = argparse.ArgumentParser(prog="sync-boundary")
    parser.add_argument(
        "--check", action="store_true", help="change nothing; exit 1 if out of sync"
    )
    options = parser.parse_args(list(arguments) if arguments is not None else None)
    try:
        sync_plan = plan(repo_root, discover=discover)
    except SyncError as error:
        print(f"sync-boundary: error: {error}", file=sys.stderr)
        return 2

    if options.check:
        if sync_plan.in_sync:
            print(
                "sync-boundary: repository-source-input boundary and language registry are in sync"
            )
            return 0
        print(
            "sync-boundary: the repository-source-input boundary and/or the "
            "language source-input registry digest are OUT OF SYNC.\n"
            f"{sync_plan.describe()}\n\n{sync_plan.unified_diff()}\n\n"
            f"Fix it by running:\n  {SYNC_COMMAND}\nand commit the changes.",
            file=sys.stderr,
        )
        return 1

    written = apply(sync_plan)
    if not written:
        print("sync-boundary: already in sync; nothing to do")
        return 0
    print(f"sync-boundary: updated {len(written)} files")
    print(sync_plan.describe())
    return 0
