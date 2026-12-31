#!/usr/bin/env python3
"""Mosaic capability gate (CI-S18 phase 1, #22274).

Why this exists
===============

``ca-capability-analyzer-rs`` (VER08a) checks that a crate only does what its
``required_capabilities.json`` says it does.  No workflow ran it on the Mosaic
crates, so many of them failed it and a manifest that could not even be loaded
went unnoticed for a whole pull request.  This script runs it on every crate in
the Mosaic set.  ``code/specs/CI-S18-mosaic-capability-gate.md`` has the rules.

The shape of it
===============

::

    Cargo.toml files ──► crate set (mosaic-named crates, their dependents
                              │    and the in-repo dependency closure;
                              │    listed build-time tools are not roots)
                              │  must equal the per-crate data files
                              ▼
    build the analyzer ──► run it on every crate ──► counts per finding kind
                                                          │
                       data files (counts, declarations) ─►│ compare
                                                          ▼
                                          pass, or every reason it failed

The ratchet
===========

A finding's *kind* is its code plus what was found (``CAP001:fs:read:*``).
For one kind in one crate:

==================  ========
measured, recorded  verdict
==================  ========
equal               pass
measured higher     fail (new finding)
measured lower      fail (stale entry: lower it in this change)
==================  ========

A missing entry counts as recorded 0.  Anything that stops a crate from being
measured (no manifest, a manifest that does not load, a crash, a timeout,
output we do not understand) fails; it is never a count of zero.

A declaration in a manifest silences a finding, so what each manifest
declares is recorded too and must match.

With ``--base-ref`` the recorded numbers may not grow: not in a crate that was
in the base data, a crate new to the data starts at zero (unless it says which
removed crate it was moved from), and no new exclusion.

When it runs
============

No check here runs on every pull request.  ``select`` reads the list of
changed files and says what to check:

=========  ==========================================================
mode       what runs
=========  ==========================================================
none       nothing: no gated crate changed
crates     the changed crates only, each against its own data file
setcheck   cargo recomputes the set; the drifted and changed crates
full       every crate (the gate or the analyzer itself changed)
reconcile  every crate, and no kind's total may exceed what it was at
           any earlier commit on main (full builds of main only)
=========  ==========================================================

Fail closed
===========

Every unknown is an error.  The parser below accepts exactly the analyzer's
report format and nothing else, and the data files may not carry an unknown or
repeated key, so a typo cannot silently switch a check off.

Usage::

    python3 code/scripts/mosaic_capability_policy.py select --diff-base REF [--reconcile]
    python3 code/scripts/mosaic_capability_policy.py check [--crate DIR ...] [--base-ref origin/main]
    python3 code/scripts/mosaic_capability_policy.py check --reconcile
    python3 code/scripts/mosaic_capability_policy.py inventory   # measured counts
    python3 code/scripts/mosaic_capability_policy.py extern-context --crate DIR \
        --head SHA --trusted-toolchain DIR --toolchain-fingerprints FILE --trusted-cargo-home DIR
    # Add --resolve-from DIR --target TRIPLE for a consuming native program.

Standard library only.
"""

from __future__ import annotations

import argparse
import functools
import hashlib
import json
import os
import re
import selectors
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import tomllib
from collections import Counter
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from pathlib import Path, PurePosixPath
from types import MappingProxyType

# The runner starts scripts with ``-I``, which leaves this directory off the
# path; the toolchain installer is shared with the lockfile check, not copied.
sys.path.append(str(Path(__file__).resolve().parent))  # never ahead of the standard library

import cargo_lockfiles

DATA_DIR = "code/specs/data/mosaic-capability"
EXCLUSIONS = "exclusions.json"

#: A crate is a seed if its directory or package name, case-folded, contains
#: ``mosaic`` or starts with ``mos`` (moslayout, mosmodel, mosstyle).
SEED_WORD = "mosaic"
SEED_PREFIX = "mos"

#: Build-time tools: crate directory to reason.  The gate is for crates that
#: ship in Mosaic UI products, so a tool listed here is neither a seed nor a
#: dependent, although its name and dependencies say otherwise (CI-S18,
#: "Build-time tools", #24280).  It cannot hide a shipped crate:
#: ``crate_set`` refuses an entry that any crate of the set ships with, and
#: any other crate that ships with a listed tool.
#: Named one by one, never by pattern, and kept in the code so that adding one
#: is a reviewed change to the gate and runs it on every crate.
BUILD_TOOLS: Mapping[str, str] = MappingProxyType({
    "code/packages/rust/mosaic-warrant-gate":
        "build-time verification tool; not linked into any shipped Mosaic crate",
})

#: Component packages whose Cargo.toml only hosts tests.  Analysed, not listed.
HARNESS_ROOTS = ("code/packages/mosaic/", "code/programs/mosaic/")

ANALYZER_PACKAGE = "coding_adventures_ca_capability_analyzer"
ANALYZER_BINARY = "ca-capability-analyzer-rs"
ANALYZER_MANIFEST = "code/packages/rust/ca-capability-analyzer/Cargo.toml"

#: Ceilings.  Each is far above what a healthy run needs.
BUILD_TIMEOUT_SECONDS = 900
RUN_TIMEOUT_SECONDS = 120
MAX_OUTPUT_BYTES = 4 * 1024 * 1024
MAX_INPUT_BYTES = 1024 * 1024
MAX_LINE_BYTES = 4096
#: The whole run, build included.
TOTAL_DEADLINE_SECONDS = 900

#: A path the report may name.  Anything else (quotes, spaces, colons) could
#: be read as part of the report's own punctuation.
_SAFE_PATH = re.compile(r"[A-Za-z0-9_./-]+")


class PolicyError(Exception):
    """A problem that stops the gate from judging.  Always a failure."""


# ---------------------------------------------------------------------------
# Reading the analyzer's report
# ---------------------------------------------------------------------------

_PASS_HEAD = re.compile(r"PASS: package '[^']*' capability check succeeded \(\d+ files scanned, \d+ bytes\)")
_FAIL_HEAD = re.compile(r"FAIL: package '[^']*' has (\d+) capability violation\(s\):")
_SITE = r" detected at (.+?):\d+:\d+ \('"
_LOCATION = re.compile(r":\d+:\d+ \('")
_CAP001 = re.compile(r"  CAP001: Undeclared capability '([a-z]+:[a-z]+:\*)'" + _SITE + r".*'\)")
_CAP002 = re.compile(r"  CAP002: Banned construct '([a-z_]+)'" + _SITE + r".*'\)")
_CAP003 = re.compile(r"  CAP003: Unanalysable construct" + _SITE + r"(.*?)'\): .+")


@dataclass(frozen=True)
class Finding:
    """One violation line.  ``kind`` is the ratchet key; ``line`` names the site."""

    kind: str
    line: str


def parse_report(code: int, text: str) -> list[Finding]:
    """The findings in one analyzer run, or ``PolicyError`` if it is not a report.

    Exit 0 must be a clean report, exit 1 must be a failing report whose stated
    count matches its violation lines.  Every other exit, and any line we do
    not recognise, is an error: guessing would turn garbage into a pass.
    """

    if code == 2:
        first = text.strip().splitlines()[:1]
        raise PolicyError(f"the analyzer could not load or analyse the crate (exit 2): {first[0] if first else 'no message'}")
    if code not in (0, 1):
        how = f"was killed by signal {-code}" if code < 0 else f"exited {code}"
        raise PolicyError(f"the analyzer {how}: {text.strip()[-300:]}")
    lines = text.split("\n")
    for line in lines:
        # Checked before any pattern runs, so no line can make one expensive.
        if len(line.encode("utf-8", "replace")) > MAX_LINE_BYTES:
            raise PolicyError(f"the analyzer printed a line over {MAX_LINE_BYTES} bytes")
    if len(lines) < 3 or lines[-1] != "" or not lines[-2].startswith("SUMMARY "):
        raise PolicyError("the analyzer output has no closing SUMMARY line")
    head, body = lines[0], lines[1:-2]
    if code == 0:
        if not _PASS_HEAD.fullmatch(head):
            raise PolicyError(f"exit 0 without a PASS line: {head[:200]!r}")
        for line in body:
            # Notes about excepted constructs and unanalysed dependencies.
            if not line.startswith(("  NOTE: ", "    - ", "  WARN: ")):
                raise PolicyError(f"unexpected line in a passing report: {line[:200]!r}")
        return []
    match = _FAIL_HEAD.fullmatch(head)
    if not match:
        raise PolicyError(f"exit 1 without a FAIL line: {head[:200]!r}")
    findings: list[Finding] = []
    for line in body:
        if line.startswith("  NOTE: "):
            continue
        for code_name, pattern in (("CAP001", _CAP001), ("CAP002", _CAP002), ("CAP003", _CAP003)):
            hit = pattern.fullmatch(line)
            if hit:
                # A file name can imitate the text around it, and so choose the
                # finding's kind.  Refuse the line instead of guessing.
                what, path = hit.group(1), hit.group(2)
                if code_name == "CAP003":
                    what, path = hit.group(2), hit.group(1)
                if len(_LOCATION.findall(line)) != 1 or not _SAFE_PATH.fullmatch(path):
                    raise PolicyError(f"a finding names a file with unsafe characters: {line[:200]!r}")
                findings.append(Finding(f"{code_name}:{what}", line.strip()))
                break
        else:
            raise PolicyError(f"unrecognised violation line: {line[:200]!r}")
    if not findings or len(findings) != int(match.group(1)):
        raise PolicyError(f"report promises {match.group(1)} violation(s) but lists {len(findings)}")
    return findings


# ---------------------------------------------------------------------------
# The crate set
# ---------------------------------------------------------------------------


def parse_toml(where: str, text: str) -> dict:
    try:
        return tomllib.loads(text)
    except (ValueError, RecursionError) as error:
        raise PolicyError(f"{where}: not valid TOML: {type(error).__name__}: {str(error)[:200]}") from error


def _table(where: str, value: object) -> dict:
    """``value`` if it is a TOML table; a wrong shape is an error, not a crash."""

    if not isinstance(value, dict):
        raise PolicyError(f"{where}: expected a table, found {type(value).__name__}")
    return value


def _join(base: str, relative: object) -> str:
    """``base/relative`` as a normalised repo-relative path, never outside it."""

    if not isinstance(relative, str) or relative.startswith("/"):
        raise PolicyError(f"{base}: dependency path {relative!r} is not a relative path")
    parts: list[str] = []
    for part in (PurePosixPath(base) / relative).parts:
        if part == "..":
            if not parts:
                raise PolicyError(f"{base}: dependency path {relative!r} leaves the repository")
            parts.pop()
        elif part != ".":
            parts.append(part)
    return "/".join(parts)


def _workspaces(crate: str, manifests: dict[str, dict]) -> list[tuple[str, dict]]:
    """``(directory, manifest)`` of every workspace at or above ``crate``, nearest first."""

    parts = crate.split("/")
    roots = ["/".join(parts[:depth]) for depth in range(len(parts), 0, -1)]
    return [(r, manifests[r]) for r in roots if "workspace" in manifests.get(r, {})]


def _workspace_dependency(crate: str, name: str, manifests: dict[str, dict]) -> tuple[str, object]:
    """Resolve ``name.workspace = true`` against the nearest ancestor workspace."""

    for root, manifest in _workspaces(crate, manifests)[:1]:
        workspace = _table(f"{root}: workspace", manifest["workspace"])
        declared = _table(f"{root}: workspace.dependencies", workspace.get("dependencies", {}))
        if name in declared:
            return root, declared[name]
    raise PolicyError(f"{crate}: workspace dependency {name!r} is not declared by any workspace")


def _patches(where: str, manifest: dict) -> list[tuple[str, dict]]:
    """``(name, spec)`` of every ``[patch.<source>]`` entry."""

    found = []
    for source, entries in _table(f"{where}: patch", manifest.get("patch", {})).items():
        for name, spec in _table(f"{where}: patch.{source}", entries).items():
            found.append((name, _table(f"{where}: patch.{source}.{name}", spec)))
    return found


def path_dependencies(crate: str, manifests: dict[str, dict]) -> set[str]:
    """In-repository crates that ``crate`` ships with (no dev-dependencies).

    A ``[patch]`` path counts too: every entry of the crate's own manifest,
    and an entry of an enclosing workspace for a name the crate depends on.
    """

    manifest = manifests[crate]
    tables = [manifest]
    for name, target in _table(f"{crate}: target", manifest.get("target", {})).items():
        tables.append(_table(f"{crate}: target.{name}", target))
    edges: list[tuple[str, str, object]] = []  # (dependency name, base directory, path)
    names: set[str] = set()
    for table in tables:
        for section in ("dependencies", "build-dependencies", "build_dependencies"):
            for name, spec in _table(f"{crate}: {section}", table.get(section, {})).items():
                base = crate
                if isinstance(spec, dict) and "workspace" in spec:
                    base, spec = _workspace_dependency(crate, name, manifests)
                if isinstance(spec, str):
                    names.add(name)
                    continue
                spec = _table(f"{crate}: dependency {name}", spec)
                names.add(str(spec.get("package", name)))
                if "path" in spec:
                    edges.append((name, base, spec["path"]))
    edges += [(n, crate, s["path"]) for n, s in _patches(crate, manifest) if "path" in s]
    for root, workspace in _workspaces(crate, manifests):
        if root != crate:
            edges += [(n, root, s["path"]) for n, s in _patches(root, workspace) if n in names and "path" in s]
    found: set[str] = set()
    for name, base, path in edges:
        target = _join(base, path)
        if target not in manifests:
            raise PolicyError(f"{crate}: path dependency {name!r} has no tracked Cargo.toml at {target}")
        found.add(target)
    return found


def _is_harness(crate: str) -> bool:
    return (crate + "/").startswith(HARNESS_ROOTS)


def _is_seed(crate: str, manifest: dict) -> bool:
    if "package" not in manifest:
        return False  # a bare workspace root
    package = _table(f"{crate}: package", manifest["package"])
    names = (crate.rsplit("/", 1)[-1], str(package.get("name", "")))
    folded = [name.casefold() for name in names]
    return any(SEED_WORD in name or name.startswith(SEED_PREFIX) for name in folded)


def crate_set(
    manifests: dict[str, dict],
    excluded: set[str],
    reached: set[str] = frozenset(),
    build_tools: Mapping[str, str] = BUILD_TOOLS,
) -> tuple[list[str], list[str]]:
    """``(mosaic crates, harness crates)``, both sorted.

    ``manifests`` maps each crate directory to its parsed ``Cargo.toml``.
    The set is the seeds, every crate that ships with a path dependency on a
    seed, and everything either of those ships with.  Exclusion only stops a
    crate being a *seed*; if something in the set depends on it, it is in.

    A crate in ``build_tools`` is not a seed and not a dependent.  Its entry is
    refused if the name rule does not pick it, or if a crate of the set ships
    with it (a normal or build dependency, however far).  So is any crate,
    Mosaic or not, that depends on it that way: its only route into the set may
    be the tool, and then neither it nor the tool's code would be judged.

    ``reached`` is what cargo's own resolution found (``cargo_reached``).  It
    only ever adds to the set: the reading of manifests here cannot follow
    every way Cargo can redirect a dependency.
    """

    seeds = {c for c, m in manifests.items() if not _is_harness(c) and _is_seed(c, m)}
    for crate in sorted(excluded - seeds):
        raise PolicyError(f"excluded entry {crate} is not a crate the name rule picks; delete it")
    tools = set(build_tools) & set(manifests)
    for crate in sorted(tools - seeds):
        raise PolicyError(f"build-time tool {crate} is not a crate the name rule picks; delete it")
    seeds -= excluded | tools
    dependents = {
        c for c, m in manifests.items()
        if "package" in m and not _is_harness(c) and c not in tools and path_dependencies(c, manifests) & seeds
    }
    todo = list(seeds | dependents | {c for c in reached if not _is_harness(c)})
    closure: set[str] = set()
    while todo:
        crate = todo.pop()
        if crate not in closure:
            closure.add(crate)
            todo.extend(path_dependencies(crate, manifests))
    for crate in sorted(excluded & closure):
        raise PolicyError(f"{crate} is excluded but a Mosaic crate depends on it; delete the exclusion")
    for crate in sorted(tools & closure):
        raise PolicyError(f"{crate} is listed as a build-time tool but a Mosaic crate ships with it; delete the entry")
    for crate, manifest in sorted(manifests.items()):
        if "package" in manifest and crate not in tools and not _is_harness(crate):
            if path_dependencies(crate, manifests) & tools:
                raise PolicyError(f"{crate} ships with a build-time tool; delete the BUILD_TOOLS entry")
    harness = [c for c, m in manifests.items() if _is_harness(c) and "package" in m]
    return sorted(closure), sorted(harness)


# ---------------------------------------------------------------------------
# What Cargo resolves
# ---------------------------------------------------------------------------


def _inside(root: Path, manifest_path: str) -> str | None:
    """The repo-relative crate directory of ``manifest_path``, or ``None``."""

    directory = Path(manifest_path).resolve().parent
    return directory.relative_to(root).as_posix() if directory.is_relative_to(root) else None


def shipped_from(root: Path, metadata: dict, members: set[str], manifests: dict[str, dict]) -> set[str]:
    """In-repository crates that ``members`` ship with, as cargo resolved them.

    Follows normal and build edges from the members, through registry crates
    too (a ``[patch]`` can send one of *their* dependencies back into the
    repository).  A package is ours if its files are inside the repository,
    whatever source cargo names for it.
    """

    try:
        packages = {p["id"]: p for p in metadata["packages"]}
        nodes = {n["id"]: n["deps"] for n in metadata["resolve"]["nodes"]}
        where = {i: _inside(root, p["manifest_path"]) for i, p in packages.items()}
        todo = [i for i, directory in where.items() if directory in members]
        seen: set[str] = set()
        found: set[str] = set()
        while todo:
            package = todo.pop()
            if package in seen:
                continue
            seen.add(package)
            directory = where[package]
            if directory is None:
                if packages[package]["source"] is None:
                    raise PolicyError(f"a path dependency leaves the repository: {packages[package]['manifest_path']!r}")
            else:
                if directory not in manifests:
                    raise PolicyError(f"cargo ships {directory!r}, which is not a tracked crate under packages or programs")
                found.add(directory)
            todo.extend(
                dep["pkg"] for dep in nodes[package] if any(k["kind"] in (None, "build") for k in dep["dep_kinds"])
            )
    except (KeyError, TypeError, AttributeError) as error:
        raise PolicyError(f"cargo metadata has an unexpected shape: {type(error).__name__}: {error}") from error
    return found


def config_files(root: Path, crate: str) -> tuple[str, ...]:
    """The repository's cargo configuration that applies when run in ``crate``."""

    parts = crate.split("/") if crate else []
    directories = [root.joinpath(*parts[:depth]) for depth in range(len(parts), -1, -1)]
    return tuple(str(d / ".cargo" / n) for d in directories for n in ("config.toml", "config")
                 if (d / ".cargo" / n).exists())


_LINKERS = ("rust-lld", "lld-link")


def check_cargo_config(where: str, config: dict) -> None:
    """Allow only the keys this repository's configuration files use.

    Cargo configuration can name programs for cargo to run (``build.rustc``,
    wrappers, credential providers, aliases, ``env``), files to read more
    configuration from (``include``) and other places to take code from
    (``patch``, ``source``, ``paths``).  Listing what is bad cannot keep up,
    so this lists what is used: ``target.<triple>.linker`` and ``rustflags``.
    Anything else is refused.  Allowing a redirection later means extending
    ``can_redirect`` to the paths it names.
    """

    def refuse(what: str) -> None:
        raise PolicyError(f"{where}: {what} is not an allowed cargo setting")

    for key in config:
        if key != "target":
            refuse(repr(key))
    targets = _table(f"{where}: target", config.get("target", {}))
    for triple, target in targets.items():
        for key, value in _table(f"{where}: target.{triple}", target).items():
            if key == "linker" and value in _LINKERS:
                continue
            if key == "rustflags" and isinstance(value, list) and all(
                v == "-C" or (isinstance(v, str) and v.startswith("link-arg=--")) for v in value
            ):
                continue
            refuse(f"target.{triple}.{key}")


def check_configs(root: Path, crates: set[str]) -> None:
    """``check_cargo_config`` on every configuration at or above ``crates`` and the root."""

    for path in sorted({f for crate in [*crates, ""] for f in config_files(root, crate)}):
        check_cargo_config(path, parse_toml(path, read_text(Path(path))))


def cargo_reached(
    root: Path,
    members: list[str],
    manifests: dict[str, dict],
    resolve: Callable[[str], dict],
) -> set[str]:
    """``shipped_from`` over every workspace that holds a member.

    ``resolve(crate)`` is ``cargo metadata`` run in that crate's directory,
    where its builds run, so that the same configuration applies.  A crate
    already covered by a resolution with the same configuration is skipped.
    """

    wanted = set(members)
    covered: set[tuple[tuple[str, ...], str]] = set()
    found: set[str] = set()
    for crate in sorted(wanted):
        configs = config_files(root, crate)
        if (configs, crate) in covered:
            continue
        metadata = resolve(crate)
        try:
            ids = set(metadata["workspace_members"])
            covered |= {(configs, _inside(root, p["manifest_path"])) for p in metadata["packages"] if p["id"] in ids}
        except (KeyError, TypeError) as error:
            raise PolicyError(f"cargo metadata has an unexpected shape: {type(error).__name__}: {error}") from error
        found |= shipped_from(root, metadata, wanted, manifests)
    return found


# ---------------------------------------------------------------------------
# Manifests: what a crate declares
# ---------------------------------------------------------------------------


def _no_duplicates(pairs: list[tuple[str, object]]) -> dict:
    keys = [key for key, _ in pairs]
    if len(keys) != len(set(keys)):
        repeated = sorted(k for k, n in Counter(keys).items() if n > 1)
        raise PolicyError(f"JSON repeats the key(s) {repeated}")
    return dict(pairs)


def parse_json(where: str, text: str) -> object:
    try:
        return json.loads(text, object_pairs_hook=_no_duplicates)
    except (ValueError, RecursionError) as error:
        raise PolicyError(f"{where}: not valid JSON: {str(error)[:200]}") from error


@dataclass(frozen=True)
class Declarations:
    """What a manifest permits: ``category:action:target`` and waived constructs."""

    capabilities: tuple[str, ...] = ()
    exceptions: tuple[str, ...] = ()


def parse_declarations(crate: str, text: str) -> Declarations:
    """The declarations of ``crate``'s manifest, which must name that crate."""

    where = f"{crate}/required_capabilities.json"
    data = parse_json(where, text)
    wasm = crate.startswith("code/packages/wasm/")
    expected = f"{'wasm' if wasm else 'rust'}/{crate.rsplit('/', 1)[-1]}"
    if not isinstance(data, dict) or data.get("package") != expected:
        raise PolicyError(f"{where}: 'package' must be {expected!r}")

    def entries(key: str, fields: tuple[str, ...]) -> tuple[str, ...]:
        items = data.get(key, [])
        if not isinstance(items, list) or not all(
            isinstance(i, dict) and all(isinstance(i.get(f), str) for f in fields) for i in items
        ):
            raise PolicyError(f"{where}: {key!r} must be a list of objects with {list(fields)}")
        return tuple(sorted(":".join(i[f] for f in fields) for i in items))

    return Declarations(
        entries("capabilities", ("category", "action", "target")),
        entries("banned_construct_exceptions", ("construct",)),
    )


# ---------------------------------------------------------------------------
# The data files
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class Entry:
    """One crate's data file: its recorded counts and declarations."""

    findings: dict[str, int]
    declared: Declarations = Declarations()
    moved_from: str | None = None


@dataclass(frozen=True)
class Baseline:
    """Every data file.  ``crates`` is keyed by crate directory."""

    crates: dict[str, Entry]
    excluded: dict[str, str]

    def totals(self) -> Counter:
        total: Counter = Counter()
        for entry in self.crates.values():
            total.update(entry.findings)
        return total


_KIND = re.compile(r"CAP001:[a-z]+:[a-z]+:\*|CAP002:[a-z_]+|CAP003:.*")
_CRATE_FILE = re.compile(r"crates/((?:packages|programs)/[a-z0-9_-]+/[a-z0-9_-]+)\.json")


def data_file_of(crate: str) -> str:
    """``code/packages/rust/x`` keeps its data in ``crates/packages/rust/x.json``."""

    return f"crates/{crate.removeprefix('code/')}.json"


def _sorted_strings(where: str, value: object) -> tuple[str, ...]:
    if not isinstance(value, list) or not all(isinstance(v, str) for v in value) or value != sorted(value):
        raise PolicyError(f"{where} must be a sorted list of strings")
    return tuple(value)


def parse_entry(where: str, text: str) -> Entry:
    """Strict reading of one crate's file: unknown keys and odd types are errors."""

    data = parse_json(where, text)
    wanted = {"findings", "capabilities", "exceptions"}
    if not isinstance(data, dict) or set(data) - {"moved_from"} != wanted:
        raise PolicyError(f"{where} must have exactly the keys {sorted(wanted)}, and may add 'moved_from'")
    moved_from = data.get("moved_from")
    if "moved_from" in data and not (
        isinstance(moved_from, str) and moved_from.startswith("code/")
        and _CRATE_FILE.fullmatch(data_file_of(moved_from))
    ):
        raise PolicyError(f"{where}: 'moved_from' must be a crate directory")
    findings = data["findings"]
    if not isinstance(findings, dict):
        raise PolicyError(f"{where}: 'findings' must be an object")
    for kind, count in findings.items():
        if not _KIND.fullmatch(kind) or not kind.isprintable():
            raise PolicyError(f"{where}: {kind!r} is not a finding kind")
        if type(count) is not int or count < 1:
            raise PolicyError(f"{where}: the count for {kind} must be a positive integer")
    return Entry(
        findings,
        Declarations(
            _sorted_strings(f"{where}: 'capabilities'", data["capabilities"]),
            _sorted_strings(f"{where}: 'exceptions'", data["exceptions"]),
        ),
        moved_from,
    )


def parse_baseline(files: dict[str, str]) -> Baseline:
    """``files`` maps each path under the data directory to its text."""

    if EXCLUSIONS not in files:
        raise PolicyError(f"the data directory has no {EXCLUSIONS}")
    excluded = parse_json(EXCLUSIONS, files[EXCLUSIONS])
    if not isinstance(excluded, dict) or not all(isinstance(r, str) and r.strip() for r in excluded.values()):
        raise PolicyError(f"{EXCLUSIONS} must map each crate directory to a reason")
    if not all(k.isprintable() for k in excluded):
        raise PolicyError(f"{EXCLUSIONS}: a crate directory with control characters")
    crates = {}
    for name in sorted(set(files) - {EXCLUSIONS}):
        match = _CRATE_FILE.fullmatch(name)
        if not match:
            raise PolicyError(f"unexpected file in the data directory: {name!r}")
        crates[f"code/{match.group(1)}"] = parse_entry(name, files[name])
    return Baseline(crates, excluded)


# ---------------------------------------------------------------------------
# The verdict
# ---------------------------------------------------------------------------


def compare(crate: str, findings: list[Finding], recorded: dict[str, int]) -> list[str]:
    """Why one crate's findings disagree with its entry; empty means they agree."""

    measured = Counter(f.kind for f in findings)
    errors: list[str] = []
    for kind in sorted(set(measured) | set(recorded)):
        have, allowed = measured[kind], recorded.get(kind, 0)
        if have == allowed:
            continue
        sites = "".join(f"\n      {f.line}" for f in findings if f.kind == kind)
        if have > allowed:
            errors.append(f"{crate}: {kind}: {have} finding(s), the entry allows {allowed}. Sites:{sites}")
        else:
            errors.append(
                f"{crate}: {kind}: entry says {allowed} but only {have} remain. "
                f"Lower the entry in this change (shrink-only).{sites}"
            )
    return errors


def compare_declarations(crate: str, declared: Declarations, recorded: Declarations) -> list[str]:
    """A manifest and its data file must declare the same things."""

    errors = []
    for what, have, said in (
        ("capability", declared.capabilities, recorded.capabilities),
        ("banned-construct exception", declared.exceptions, recorded.exceptions),
    ):
        for item in sorted((Counter(have) - Counter(said)).elements()):
            errors.append(f"{crate}: the manifest declares {what} {item!r}, which its data file does not record")
        for item in sorted((Counter(said) - Counter(have)).elements()):
            errors.append(f"{crate}: the data file records {what} {item!r}, which the manifest no longer declares")
    return errors


def check_moves(now: Baseline, present: set[str]) -> list[str]:
    """A move leaves nothing behind, and one crate is moved to one place.

    ``present`` is every directory that has a ``Cargo.toml``.  A source that
    is still there was not moved, even if it no longer has a data file.
    """

    errors: list[str] = []
    claimed: dict[str, str] = {}
    for crate, entry in sorted(now.crates.items()):
        source = entry.moved_from
        if source is None:
            continue
        if source in now.crates:
            errors.append(f"{crate}: says it was moved from {source}, which still has a data file")
        if source in present:
            errors.append(f"{crate}: says it was moved from {source}, which still has a Cargo.toml")
        if source in claimed:
            errors.append(f"{crate}: says it was moved from {source}, and so does {claimed[source]}")
        claimed[source] = crate
    return errors


def compare_base(now: Baseline, base: Baseline, only: set[str] | None = None) -> list[str]:
    """Growth of the recorded numbers relative to the base ref's data.

    Judged crate by crate, so one affected crate can be checked alone.  A
    crate "existed" if the base data has it: it may not grow.  A crate new to
    the data starts at zero, unless it names the crate it was moved from, the
    base data has that crate, and this change removes its data file; then it
    may carry at most what the source had.

    ``only`` limits the judgement to those crates.  Without it every crate is
    judged, and so are the totals.
    """

    errors: list[str] = []
    for crate, entry in sorted(now.crates.items()):
        if only is not None and crate not in only:
            continue
        before = base.crates.get(crate)
        if before is None and entry.moved_from is not None and entry.moved_from not in now.crates:
            before = base.crates.get(entry.moved_from)
        for kind, count in sorted(entry.findings.items()):
            allowed = 0 if before is None else before.findings.get(kind, 0)
            if count <= allowed:
                continue
            if before is None:
                errors.append(
                    f"{crate}: new to the data, so it starts at zero, but records {count} of {kind}. "
                    "Fix them, or add 'moved_from' and remove the source's data file in this change."
                )
            else:
                errors.append(f"{crate}: {kind} grew from {allowed} to {count} since the base ref")
    if only is None:
        errors += compare_totals(now.totals(), base.totals(), "the base ref")
    errors += [f"{c}: a new exclusion; exclusions only shrink" for c in sorted(set(now.excluded) - set(base.excluded))]
    return errors


def compare_totals(now: Counter, floor: dict[str, int], since: str) -> list[str]:
    return [
        f"total of {kind} across all crates grew from {floor.get(kind, 0)} to {now[kind]} since {since}; it only shrinks"
        for kind in sorted(now)
        if now[kind] > floor.get(kind, 0)
    ]


def lowest_totals(history: list[Counter]) -> dict[str, int]:
    """The least each kind has ever totalled; absent from a state means zero."""

    kinds = set().union(*history) if history else set()
    return {kind: min(state.get(kind, 0) for state in history) for kind in kinds}


def evaluate(
    manifests: dict[str, dict],
    baseline: Baseline,
    read_manifest: Callable[[str], str | None],
    analyze: Callable[[str], tuple[int, str]],
    odd_paths: Callable[[str], list[str]],
    only: set[str] | None = None,
    reached: set[str] = frozenset(),
) -> tuple[list[str], dict[str, tuple[list[Finding], Declarations]]]:
    """Run the gate.  Every collaborator is passed in; nothing here does I/O.

    ``read_manifest`` gives a crate's ``required_capabilities.json`` or
    ``None`` if it has none; ``odd_paths`` gives its source paths that a
    report could not name safely.  Returns every reason to fail (all crates
    are judged, so one log shows every problem) and what was measured for
    each listed crate.  ``only`` limits the run to those crates; ``reached``
    is what cargo resolved (see ``crate_set``).
    """

    listed, harness = crate_set(manifests, set(baseline.excluded), reached)
    every = set(listed)
    recorded = set(baseline.crates)
    if only is not None:
        listed = [c for c in listed if c in only]
        harness = [c for c in harness if c in only]
        recorded &= only
    errors = [f"{c}: in the Mosaic set but has no {data_file_of(c)}; add it"
              for c in sorted(set(listed) - recorded)]
    errors += [f"{c}: has a data file but is not in the Mosaic set; remove it"
               for c in sorted(recorded - every)]
    errors += check_moves(baseline, set(manifests))
    measured: dict[str, tuple[list[Finding], Declarations]] = {}
    for crate in listed + harness:
        in_harness = crate in harness
        try:
            odd = odd_paths(crate)
            if odd:
                raise PolicyError(f"source paths with unsafe characters: {odd[:5]}")
            text = read_manifest(crate)
            if text is None and not in_harness:
                raise PolicyError("required_capabilities.json is missing")
            declared = Declarations() if text is None else parse_declarations(crate, text)
            if in_harness and declared != Declarations():
                raise PolicyError("a harness crate may declare nothing: no capability, no exception")
            findings = parse_report(*analyze(crate))
        except PolicyError as error:
            errors.append(f"{crate}: {error}")
            continue
        if in_harness:
            errors += [f"{crate}: a harness crate may have no findings: {f.line}" for f in findings]
            continue
        measured[crate] = (findings, declared)
        entry = baseline.crates.get(crate, Entry({}))
        errors += compare(crate, findings, entry.findings)
        errors += compare_declarations(crate, declared, entry.declared)
    return errors, measured


# ---------------------------------------------------------------------------
# What to check
# ---------------------------------------------------------------------------

#: Changing one of these changes the verdict for every crate, so every crate
#: is checked.  A trailing slash means everything under the directory.
GATE_PATHS = (
    "code/packages/rust/ca-capability-analyzer/",
    "code/scripts/cargo_lockfiles.py",
    "code/scripts/mosaic_capability_policy.py",
    "code/scripts/tests/test_mosaic_capability_policy.py",
    f"{DATA_DIR}/{EXCLUSIONS}",
    # The pinned toolchain, and configuration every cargo run here would read.
    ".cargo/config",
    ".cargo/config.toml",
    "mise.toml",
)


#: The only shape of directory name that may be written to ``GITHUB_OUTPUT``
#: or passed on a command line.  A pull request chooses directory names, and
#: one with a newline in it could write its own ``mode=`` line.
_CRATE_DIR = re.compile(r"code/(?:packages|programs)/[a-z0-9_-]+/[A-Za-z0-9_.-]+")


def printable(text: str) -> str:
    """``text`` on one line of printable ASCII, safe to put in a CI log."""

    return text.encode("unicode_escape").decode("ascii").replace("##[", "## [")


def log_safe(text: str) -> str:
    """A multi-line message with no line that a CI runner reads as a command."""

    lines = (printable(line) for line in text.split("\n"))  # printable also breaks up "##["
    return "\n".join(f"| {line}" if line.lstrip().startswith("::") else line for line in lines)


def data_drift(listed: list[str], data_files: list[str], present: set[str]) -> tuple[set[str], list[str]]:
    """Where the manifests and the data files disagree, without cargo.

    Returns the crates in the set with no data file and the data files whose
    crate is gone (no ``Cargo.toml``, see ``present``), and the files that are
    no crate's data file.  ``select`` looks on every run; on a healthy tree
    all are empty.  A data file for a crate that is still there but not seen
    in the set is not drift: cargo may see it where this reading does not,
    and a crate leaves the set only through a change ``can_redirect`` catches.
    """

    recorded = {name: changed_data_crate(name) for name in data_files}
    strays = sorted(n for n, c in recorded.items() if c is None and n != f"{DATA_DIR}/{EXCLUSIONS}")
    crates = {c for c in recorded.values() if c is not None}
    return (set(listed) - crates) | (crates - set(listed) - present), strays


def changed_data_crate(path: str) -> str | None:
    match = _CRATE_FILE.fullmatch(path.removeprefix(DATA_DIR + "/")) if path.startswith(DATA_DIR + "/") else None
    return f"code/{match.group(1)}" if match else None


def can_redirect(path: str, crates: set[str], roots: set[str] = frozenset()) -> bool:
    """Whether changing ``path`` can change which code a crate of ``crates`` ships.

    Cargo reads a crate's own manifest, the manifest and lockfile of its
    workspace root, and the ``.cargo`` configuration at or above it.  So:
    a manifest or lockfile in a directory at or above a crate (or in one of
    ``roots``, the roots they name with ``package.workspace``), a manifest
    inside a crate, or a configuration at or above one.  Nothing else.
    """

    *directories, name = path.split("/")
    if name in ("config", "config.toml") and directories[-1:] == [".cargo"]:
        directories.pop()
    elif name not in ("Cargo.toml", "Cargo.lock", ".cargo"):
        return False
    directory = "/".join(directories)
    if any(not directory or c == directory or c.startswith(directory + "/") for c in crates):
        return True
    if name == "Cargo.toml" and any(directory.startswith(c + "/") for c in crates):
        return True
    return name in ("Cargo.toml", "Cargo.lock") and directory in roots


def workspace_roots(crates: set[str], manifests: dict[str, dict]) -> set[str]:
    """The directories that ``crates`` name with ``package.workspace``."""

    roots = set()
    for crate in crates:
        package = _table(f"{crate}: package", manifests.get(crate, {}).get("package", {}))
        if "workspace" in package:
            roots.add(_join(crate, package["workspace"]))
    return roots


def shadows_stdlib(path: str) -> bool:
    """Whether ``path`` could be imported in place of a standard-library module.

    The gate runs from ``code/scripts``; a ``selectors.py`` there, or a package
    directory of that name, must not decide what the gate does.
    """

    if not path.startswith("code/scripts/"):
        return False
    *directories, name = path.split("/")[2:]
    names = set(directories)
    if name.endswith((".py", ".pyc", ".pyd", ".so")):
        names.add(name.split(".")[0])
    return bool(names & sys.stdlib_module_names)


def select_crates(
    gated: list[str],
    changed: list[str],
    drift: set[str] = frozenset(),
    redirected: bool = False,
) -> tuple[str, list[str]]:
    """``(mode, crates)`` for a change.

    ``gated`` is the crate set, harness included; ``changed`` is the list of
    changed files; ``drift`` is the crates whose data file and membership of
    the set disagree; ``redirected`` says that a changed file could move the
    set (``can_redirect``).

    A crate is checked for its own files only.  The analyzer reads nothing
    outside the crate's directory (CI-S18, "What can change a finding"), so a
    change to a dependency or a dependent cannot change its findings.
    Manifest or resolution inputs can change which crates belong to the gate.
    Other edits do not take on inherited drift in crates they leave alone.
    """

    for path in changed:
        gate = any(path == p or (p.endswith("/") and path.startswith(p)) for p in GATE_PATHS)
        if gate or shadows_stdlib(path):
            return "full", []
    chosen = {c for c in gated if any(path.startswith(c + "/") for path in changed)}
    # A data file that changed or went away: check its crate, gated or not.
    chosen |= {c for c in map(changed_data_crate, changed) if c is not None}
    if redirected or any(path.rsplit("/", 1)[-1] == "Cargo.toml" for path in changed):
        chosen |= drift
    if not all(_CRATE_DIR.fullmatch(c) for c in chosen):
        return "full", []  # a name we will not print: check everything instead
    if redirected:
        return "setcheck", sorted(chosen)  # only cargo can say what the set is now
    return ("crates", sorted(chosen)) if chosen else ("none", [])


def select(root: Path, diff_base: str) -> tuple[str, list[str], str]:
    """``(mode, crates, why)``.  When unsure, check everything.

    A change to ``ci.yml`` also has its wiring asserted here, in the job that
    runs on every pull request: a check kept in the gate's own step would be
    removed along with it.  A broken wiring raises.
    """

    try:
        if not diff_base or diff_base.startswith("-"):
            raise PolicyError(f"no usable diff base: {diff_base!r}")
        out = git(root, "diff", "--name-only", "--no-renames", "-z", f"{diff_base}...HEAD")
        changed = [n for n in out.split("\0") if n]
        if WORKFLOW in changed:
            broken = check_wiring(read_text(root / WORKFLOW, limit=8 * MAX_INPUT_BYTES))
            if broken:
                raise WiringError("; ".join(broken))
        manifests = load_manifests(root)
        listed, harness = crate_set(manifests, excluded_crates(root))
        files = [p.relative_to(root).as_posix() for p in (root / DATA_DIR).rglob("*") if not p.is_dir()]
        drift, strays = data_drift(listed, files, set(manifests))
        if strays:
            raise PolicyError(f"files in {DATA_DIR} that are no crate's data file: {strays[:5]}")
        closure = {*listed, *harness, *filter(None, map(changed_data_crate, files))}
        roots = workspace_roots(closure, manifests)
        redirected = any(can_redirect(path, closure, roots) for path in changed)
        check_configs(root, closure)
        # The closure, not only what the manifests show: a recorded crate that
        # only cargo reaches is checked when its own files change.
        mode, crates = select_crates(sorted(closure), changed, drift, redirected)
    except (PolicyError, subprocess.TimeoutExpired, OSError, RecursionError, ValueError) as error:
        return "full", [], f"cannot tell what changed, so every crate is checked: {error}"
    why = {
        "none": "not run: no gated crate changed",
        "full": "the gate or the analyzer changed: every crate",
        "crates": f"{len(crates)} changed crate(s)",
        "setcheck": f"a manifest, lockfile or cargo config changed: cargo recomputes the set; {len(crates)} changed crate(s)",
    }[mode]
    return mode, crates, why


def excluded_crates(root: Path) -> set[str]:
    data = parse_json(EXCLUSIONS, read_text(root / DATA_DIR / EXCLUSIONS))
    if not isinstance(data, dict):
        raise PolicyError(f"{EXCLUSIONS} must be an object")
    return set(data)


def history_totals(root: Path) -> list[Counter]:
    """Per-kind totals of the data at every first-parent commit that changed it."""

    if git(root, "rev-parse", "--is-shallow-repository").strip() != "false":
        raise PolicyError("reconciliation needs the full history; this clone is shallow")
    commits = git(root, "log", "--first-parent", "--format=%H", "HEAD", "--", f"{DATA_DIR}/crates").split()
    states: list[list[str]] = []  # the blob ids of the data files, per commit
    for commit in commits:
        listing = git(root, "ls-tree", "-r", "-z", commit, "--", f"{DATA_DIR}/crates")
        ids = [line.split("\t", 1)[0].split()[2] for line in listing.split("\0") if line]
        if ids:  # a commit that removed the data says nothing about totals
            states.append(ids)
    prefetch(root, sorted({blob for ids in states[1:] for blob in ids} - set(states[0] if states else [])))
    counts: dict[str, Counter] = {}
    for blob in {blob for ids in states for blob in ids}:
        data = parse_json(f"blob {blob}", git(root, "cat-file", "blob", blob))
        found = data.get("findings") if isinstance(data, dict) else None
        if not isinstance(found, dict) or not all(type(n) is int for n in found.values()):
            raise PolicyError(f"blob {blob}: an old data file has no usable 'findings'")
        counts[blob] = Counter(found)
    return [sum((counts[blob] for blob in ids), Counter()) for ids in states]


def prefetch(root: Path, blobs: list[str]) -> None:
    """In a blobless clone (CI's), fetch the old data files in one request.

    Without this git fetches them one at a time as they are read.  It is only
    an optimisation: if it fails, reading them still fetches or fails closed.
    """

    promisor = git(root, "config", "--default", "false", "--get", "remote.origin.promisor").strip()
    if promisor != "true" or not blobs:
        return
    try:
        git(root, "fetch", "--quiet", "--no-tags", "--no-write-fetch-head", "--filter=blob:none", "origin", *blobs)
    except (PolicyError, subprocess.TimeoutExpired) as error:
        print(f"note: could not prefetch old data files ({error}); reading them one by one", file=sys.stderr)


# ---------------------------------------------------------------------------
# The wiring in ci.yml
# ---------------------------------------------------------------------------

WORKFLOW = ".github/workflows/ci.yml"


class WiringError(Exception):
    """ci.yml no longer runs the gate.  Never turned into a verdict."""


#: The two steps, exactly, by job.  A change to either is made here too, and
#: so is seen in review as a change to the gate.
WIRED_STEPS = {
    "detect": r'''      - name: Select Mosaic capability checks
        id: mosaic-capability
        shell: bash
        env:
          DIFF_BASE: ${{ steps.diff-base.outputs.base }}
          RECONCILE: ${{ steps.detect-main.outputs.full_build == 'true' && steps.detect-main.outputs.is_main == 'true' }}
        run: |
          set -euo pipefail
          extra=()
          if [ "$RECONCILE" = "true" ]; then extra=(--reconcile); fi
          verdict="$(python3 -I code/scripts/mosaic_capability_policy.py select \
            --diff-base="$DIFF_BASE" "${extra[@]}")"
          # A missing verdict would skip the gate and read as green, and an
          # extra line would override one already written. Exactly two lines.
          mapfile -t lines <<< "$verdict"
          mode_line='^mode=(none|crates|setcheck|full|reconcile)$'
          crates_line='^crates=[A-Za-z0-9_./ -]*$'
          test "${#lines[@]}" -eq 2
          [[ "${lines[0]}" =~ $mode_line ]]
          [[ "${lines[1]}" =~ $crates_line ]]
          printf '%s\n' "${lines[@]}" >> "$GITHUB_OUTPUT"''',
    "contracts": r'''      - name: Mosaic capability gate
        if: needs.detect.outputs.mosaic_capability_mode != 'none'
        env:
          MODE: ${{ needs.detect.outputs.mosaic_capability_mode }}
          CRATES: ${{ needs.detect.outputs.mosaic_capability_crates }}
        run: |
          set -euo pipefail
          gate=code/scripts/mosaic_capability_policy.py
          case "$MODE" in
            crates)
              # One argument: the gate splits it, so the shell never does.
              python3 -I "$gate" check --crates="$CRATES" --base-ref origin/main ;;
            setcheck)
              # cargo recomputes the set; only what disagrees is analysed.
              python3 -I "$gate" check --setcheck --crates="$CRATES" --base-ref origin/main ;;
            full)
              python3 -I "$gate" check --base-ref origin/main
              python3 -I -m unittest discover -s code/scripts/tests -p 'test_mosaic_capability_policy.py' ;;
            reconcile)
              python3 -I "$gate" check --reconcile
              python3 -I -m unittest discover -s code/scripts/tests -p 'test_mosaic_capability_policy.py' ;;
            *)
              echo "::error::the Mosaic capability selector gave no verdict ('$MODE')"
              exit 1 ;;
          esac''',
}

WIRED_OUTPUTS = (
    "      mosaic_capability_mode: ${{ steps.mosaic-capability.outputs.mode }}",
    "      mosaic_capability_crates: ${{ steps.mosaic-capability.outputs.crates }}",
)


def workflow_steps(text: str, name: str) -> list[tuple[str, str]]:
    """``(job, step text)`` for each step whose ``- name:`` line is ``name``.

    A step ends at the next line indented six spaces or less that is not a
    comment.  Comments and blank lines at that depth are skipped, not treated
    as the end: YAML would let a key such as ``if:`` follow one.
    """

    found: list[tuple[str, list[str]]] = []
    job, step = "", None
    for line in text.split("\n"):
        inside = line.startswith("        ")
        if not inside and (not line.strip() or line.lstrip().startswith("#")):
            continue
        if not inside:
            step = None
            if re.fullmatch(r"  [A-Za-z0-9_-]+:", line):
                job = line.strip()[:-1]
            if line == name:
                step = [line]
                found.append((job, step))
        elif step is not None:
            step.append(line)
    return [(job, "\n".join(step)) for job, step in found]


def check_wiring(text: str) -> list[str]:
    """Why ``text`` (ci.yml) does not run the gate as specified; empty if it does."""

    errors = []
    for job, wanted in WIRED_STEPS.items():
        name = wanted.split("\n", 1)[0]
        found = workflow_steps(text, name)
        if found != [(job, wanted)]:
            errors.append(f"ci.yml: job '{job}' must have exactly this step, once: {name.strip()}")
    lines = text.split("\n")
    job = ""
    for line in lines:
        if re.fullmatch(r"  [A-Za-z0-9_-]+:", line):
            job = line.strip()[:-1]
        elif job == "contracts" and re.match(r"    (if|continue-on-error|defaults|env):", line):
            errors.append(f"ci.yml: job 'contracts' must not set {line.strip().split(':')[0]!r} for the whole job")
    errors += [f"ci.yml: missing job output: {o.strip()}" for o in WIRED_OUTPUTS if lines.count(o) != 1]
    return errors


# ---------------------------------------------------------------------------
# Adapters: the only code here that touches the host
# ---------------------------------------------------------------------------


class Deadline:
    """One time budget for the whole run; every child gets what is left of it."""

    def __init__(self, seconds: float, clock: Callable[[], float] = time.monotonic) -> None:
        self._clock = clock
        self._end = clock() + seconds

    def limit(self, timeout: float) -> float:
        left = self._end - self._clock()
        if left <= 0:
            raise PolicyError("the gate ran out of time")
        return min(timeout, left)


def _kill_group(child: subprocess.Popen) -> None:
    try:
        os.killpg(child.pid, signal.SIGKILL)
    except (ProcessLookupError, PermissionError):
        pass  # already gone
    child.wait()


def run_bounded(
    argv: list[str], cwd: Path, timeout: float, limit: int = MAX_OUTPUT_BYTES, env: dict[str, str] | None = None
) -> tuple[int, str]:
    """``(exit code, stdout+stderr)``, bounded in time and in bytes.

    Output is read from a pipe and counted, so a flood is stopped at the limit
    instead of filling memory or disk.  The child has its own process group,
    so stopping it takes its children with it.
    """

    end = time.monotonic() + timeout
    try:
        child = subprocess.Popen(
            argv, cwd=cwd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            start_new_session=True, env=env,
        )
    except OSError as error:
        raise PolicyError(f"cannot start {argv[0]}: {error}") from error
    raw = bytearray()
    finished = False
    try:
        assert child.stdout is not None
        with selectors.DefaultSelector() as ready:
            ready.register(child.stdout, selectors.EVENT_READ)
            while True:
                left = end - time.monotonic()
                if left <= 0:
                    raise PolicyError(f"{argv[0]} timed out after {timeout}s")
                if not ready.select(left):
                    continue
                chunk = os.read(child.stdout.fileno(), 65536)
                if not chunk:
                    break
                raw += chunk
                if len(raw) > limit:
                    raise PolicyError(f"{argv[0]} printed more than {limit} bytes")
        try:
            code = child.wait(timeout=max(end - time.monotonic(), 0.01))
        except subprocess.TimeoutExpired as error:
            raise PolicyError(f"{argv[0]} timed out after {timeout}s") from error
        finished = True
    finally:
        if not finished:
            _kill_group(child)
        if child.stdout is not None:
            child.stdout.close()
    try:
        return code, raw.decode("utf-8")
    except UnicodeDecodeError as error:
        raise PolicyError(f"{argv[0]} printed bytes that are not UTF-8") from error


def read_text(path: Path, limit: int = MAX_INPUT_BYTES) -> str:
    try:
        with path.open("rb") as handle:
            raw = handle.read(limit + 1)
        if len(raw) > limit:
            raise PolicyError(f"{path}: larger than {limit} bytes")
        return raw.decode("utf-8")
    except (OSError, UnicodeDecodeError) as error:
        raise PolicyError(f"cannot read {path}: {error}") from error


def git(root: Path, *args: str, errors: str = "strict") -> str:
    """git's output.  Any failure is a PolicyError: no answer is not "no"."""

    done = subprocess.run(["git", "-C", str(root), *args], capture_output=True, check=False, timeout=120)
    if done.returncode != 0:
        raise PolicyError(f"git {' '.join(args)} failed: {done.stderr.decode('utf-8', 'replace').strip()[:300]}")
    try:
        return done.stdout.decode("utf-8", errors)
    except UnicodeDecodeError as error:
        raise PolicyError(f"git {args[0]} listed a name that is not UTF-8") from error


def refuse_links(root: Path) -> None:
    """The index may hold only files: no symbolic link and no submodule.

    Cargo follows a link, and reads what a submodule checks out, but a diff of
    this repository does not show the files behind either changing.  The tree
    has neither, so every one of them, anywhere, is refused.
    """

    for line in git(root, "ls-files", "-s", "-z").split("\0"):
        mode = line[:6]
        if mode in ("120000", "160000"):
            kind = "a symbolic link" if mode == "120000" else "a submodule"
            raise PolicyError(f"{line.split(chr(9), 1)[1]!r} is {kind}, which the gate does not allow")


def tree_state(root: Path) -> tuple[str, str]:
    """What differs from ``HEAD``: every path, and the content of tracked ones."""

    return (
        git(root, "status", "--porcelain", "-z", "--untracked-files=all", errors="surrogateescape"),
        git(root, "diff", "--no-ext-diff", "--no-textconv", "--binary", "HEAD", errors="surrogateescape"),
    )


def load_manifests(root: Path) -> dict[str, dict]:
    """Every tracked ``Cargo.toml`` under packages and programs, parsed."""

    # Only where crates live: elsewhere under code/ is not checked out in
    # every job (the human-languages corpus), and could not be read there.
    out = git(root, "ls-files", "-z", "--", "code/packages/*Cargo.toml", "code/programs/*Cargo.toml")
    if not out:
        raise PolicyError("git ls-files found no Cargo.toml under code/packages or code/programs")
    refuse_links(root)
    manifests = {}
    for name in out.split("\0"):
        if name.rsplit("/", 1)[-1] == "Cargo.toml":
            crate = name.rsplit("/", 1)[0]
            if not crate.isprintable():
                raise PolicyError(f"a crate directory has control characters: {crate!r}")
            manifests[crate] = parse_toml(name, read_text(root / name))
    return manifests


def read_data(root: Path) -> Baseline:
    directory = root / DATA_DIR
    files = {p.relative_to(directory).as_posix(): read_text(p) for p in sorted(directory.rglob("*")) if not p.is_dir()}
    return parse_baseline(files)


def read_manifest_file(root: Path, crate: str) -> str | None:
    path = root / crate / "required_capabilities.json"
    return read_text(path) if path.exists() else None


def odd_source_paths(root: Path, crate: str) -> list[str]:
    """Rust sources whose path a report line could not carry unambiguously."""

    top = root / crate
    odd = []
    for directory, subdirectories, names in os.walk(top):
        if Path(directory) == top:
            subdirectories[:] = [d for d in subdirectories if d not in ("target", "node_modules")]
        for name in names:
            relative = (Path(directory) / name).relative_to(top).as_posix()
            if name.endswith(".rs") and not _SAFE_PATH.fullmatch(relative):
                odd.append(relative)
    return sorted(odd)


def cargo_command(
    root: Path,
    which: Callable[[str], str | None] = shutil.which,
    ensure: Callable[[str], None] = cargo_lockfiles.ensure_toolchain,
) -> list[str]:
    """``cargo`` on the toolchain ``mise.toml`` pins, installing it if needed.

    Installing here means the gate does not depend on an earlier CI step
    having done it.
    """

    cargo = which("cargo")
    if cargo is None:
        raise PolicyError("cargo is not installed, so the analyzer cannot be built")
    version = cargo_lockfiles.pinned_rust_version(root)
    if version is None or which("rustup") is None:
        return [cargo]
    try:
        ensure(version)
    except (OSError, subprocess.SubprocessError) as error:
        raise PolicyError(f"cannot install Rust {version}: {error}") from error
    return [cargo, f"+{version}"]


def rustc_env(
    root: Path,
    which: Callable[[str], str | None] = shutil.which,
    run: Callable = run_bounded,
    environ: Mapping[str, str] = os.environ,
) -> dict[str, str]:
    """An environment for cargo in which configuration cannot choose ``rustc``.

    The variables beat ``build.rustc`` and the wrappers in any config file;
    an empty wrapper means none.
    """

    version = cargo_lockfiles.pinned_rust_version(root)
    rustc = which("rustc")
    if version is not None and which("rustup") is not None:
        code, out = run(["rustup", "which", "--toolchain", version, "rustc"], Path(tempfile.gettempdir()), 120)
        rustc = out.strip().splitlines()[-1] if code == 0 and out.strip() else None
    if not rustc or not Path(rustc).is_absolute():
        raise PolicyError("cannot find the pinned rustc")
    return {**environ, "RUSTC": rustc, "RUSTC_WRAPPER": "", "RUSTC_WORKSPACE_WRAPPER": ""}


def build_analyzer(
    root: Path,
    cargo: list[str],
    target_dir: str | None,
    timeout: float = BUILD_TIMEOUT_SECONDS,
    *,
    cwd: Path,
    run: Callable = run_bounded,
    environment: Callable[[Path], dict[str, str]] = rustc_env,
) -> Path:
    """Build the analyzer from this checkout and return the binary cargo made.

    ``cwd`` is a private empty directory: cargo reads configuration from
    where it runs, and the repository's must not steer this build.
    """

    argv = cargo + [
        "build", "--locked", "--release", "--message-format=json-render-diagnostics",
        "--manifest-path", str(root / ANALYZER_MANIFEST), "-p", ANALYZER_PACKAGE,
    ]
    if target_dir is not None:
        argv += ["--target-dir", target_dir]
    code, out = run(argv, cwd, timeout, limit=4 * MAX_OUTPUT_BYTES, env=environment(root))
    if code != 0:
        raise PolicyError(f"building the analyzer failed (exit {code}):\n{out[-3000:]}")
    for line in out.splitlines():
        if not line.startswith("{"):
            continue
        try:
            message = json.loads(line)
        except ValueError:
            continue
        is_binary = message.get("target", {}).get("name") == ANALYZER_BINARY
        if message.get("reason") == "compiler-artifact" and is_binary and message.get("executable"):
            return Path(message["executable"])
    raise PolicyError("cargo built nothing called " + ANALYZER_BINARY)


def cargo_metadata(
    root: Path,
    cargo: list[str],
    crate: str,
    timeout: Callable[[], float],
    run: Callable = run_bounded,
    environment: Callable[[Path], dict[str, str]] = rustc_env,
) -> dict:
    """``cargo metadata`` run in ``crate``; nothing is built.

    Offline first.  A fresh machine lacks the registry crates, so on failure
    they are fetched once and it is asked again; a second failure stands.
    A crate with a lockfile is resolved ``--locked``.  One without (no
    directory above it, nor the workspace root it names, has a ``Cargo.lock``)
    is resolved as a build would, and a lockfile cargo writes is removed.
    """

    directory = root / crate
    above = [directory, *directory.parents]
    above = above[: above.index(root) + 1]
    own = parse_toml(f"{crate}/Cargo.toml", read_text(directory / "Cargo.toml"))
    above += [root / d for d in sorted(workspace_roots({crate}, {crate: own}))]
    locked = any((d / "Cargo.lock").is_file() for d in above)
    lock = ["--locked"] if locked else []
    manifest = ["--manifest-path", str(directory / "Cargo.toml")]
    ask = cargo + ["metadata", "--format-version", "1", "--offline", "--all-features", *lock, *manifest]
    env = environment(root)
    try:
        code, out = run(ask, directory, timeout(), limit=64 * MAX_OUTPUT_BYTES, env=env)
        if code != 0:
            run(cargo + ["fetch", *lock, *manifest], directory, timeout(), env=env)
            code, out = run(ask, directory, timeout(), limit=64 * MAX_OUTPUT_BYTES, env=env)
    finally:
        if not locked:  # so none of these existed before
            for d in above:
                (d / "Cargo.lock").unlink(missing_ok=True)
    if code != 0:
        raise PolicyError(f"cargo metadata failed in {crate}: {out.strip()[-600:]}")
    answer = [line for line in out.split("\n") if line.startswith('{"packages":')]
    if len(answer) != 1:
        raise PolicyError(f"cargo metadata gave no single answer in {crate}")
    return parse_json(f"cargo metadata in {crate}", answer[0])


@dataclass(frozen=True)
class ExternTarget:
    workspace: str
    manifest: str
    source: str
    edition: str
    library_name: str
    unit_tests: bool
    extern_names: tuple[str, ...]
    extern_bindings: tuple[tuple[str, str | None, str | None], ...]
    local_manifests: tuple[str, ...]
    auxiliary_tests: tuple[str, ...]


def _extern_path(root: Path, reported: str) -> str:
    path = Path(reported)
    if not path.is_absolute() or path.resolve() != path or not path.is_relative_to(root):
        raise PolicyError("Cargo reported a redirected path or a path outside the checkout")
    return "" if path == root else path.relative_to(root).as_posix()


@dataclass(frozen=True)
class ExternResolution:
    workspace: str
    entry: str
    packages: dict[str, dict]
    nodes: dict[str, dict]


def _extern_resolution(root: Path, entry: str, metadata: object) -> ExternResolution:
    data = _table("Cargo metadata", metadata)
    workspace = _extern_path(root, data["workspace_root"])
    packages = {p["id"]: p for p in data["packages"]}
    resolve = _table("Cargo metadata resolve", data["resolve"])
    nodes = {node["id"]: node for node in resolve["nodes"]}
    if len(nodes) != len(resolve["nodes"]) or len(packages) != len(data["packages"]):
        raise PolicyError("Cargo package or resolution identities are ambiguous")
    entry_id = resolve["root"]
    identities = [pkg_id for pkg_id, pkg in packages.items()
                  if pkg["source"] is None and _extern_path(root, pkg["manifest_path"]) == f"{entry}/Cargo.toml"]
    if entry_id not in nodes or identities != [entry_id]:
        raise PolicyError("Cargo resolved a different or ambiguous root package")
    return ExternResolution(workspace, entry_id, packages, nodes)


def _extern_edges(resolution: ExternResolution, package: str) -> list[dict]:
    node = resolution.nodes[package]
    edges = node["deps"]
    if (not isinstance(edges, list) or not isinstance(node["dependencies"], list)
            or {edge["pkg"] for edge in edges} != set(node["dependencies"])):
        raise PolicyError("Cargo did not account for every direct extern dependency")
    for edge in edges:
        if (edge["pkg"] not in resolution.packages or edge["pkg"] not in resolution.nodes
                or not isinstance(edge["dep_kinds"], list) or not edge["dep_kinds"]):
            raise PolicyError("invalid or incomplete Cargo dependency graph")
        for kind in edge["dep_kinds"]:
            if kind["kind"] not in (None, "dev", "build") or not isinstance(kind["target"], (str, type(None))):
                raise PolicyError("unknown Cargo dependency kind or target")
    return edges


def _extern_bindings_by_identity(resolution: ExternResolution, package: str) -> set[tuple]:
    return {(edge["pkg"], edge["name"], kind["kind"], kind["target"])
            for edge in _extern_edges(resolution, package) for kind in edge["dep_kinds"]}


def _extern_normal_reaches(resolution: ExternResolution, wanted: str) -> bool:
    pending = [resolution.entry]
    visited = set()
    while pending:
        package = pending.pop()
        if package not in visited:
            if package == wanted:
                return True
            visited.add(package)
            pending.extend(edge["pkg"] for edge in _extern_edges(resolution, package)
                           if any(kind["kind"] is None for kind in edge["dep_kinds"]))
    return False


def resolved_extern_target(root: Path, crate: str, metadata: object, *, entry: str | None = None,
                           native_metadata: object | None = None) -> ExternTarget:
    """Use complete bindings and prove dependent reach in a separate native resolution."""
    if (entry is None) != (native_metadata is None):
        raise PolicyError("dependent extern context requires complete and native Cargo resolutions")
    try:
        manifest = f"{crate}/Cargo.toml"
        resolution = _extern_resolution(root, entry or crate, metadata)
        matches = [(pkg_id, pkg) for pkg_id, pkg in resolution.packages.items()
                   if pkg["source"] is None and _extern_path(root, pkg["manifest_path"]) == manifest]
        if len(matches) != 1:
            raise PolicyError("Cargo did not identify one exact named library manifest")
        package_id, selected = matches[0]
        if entry is None and package_id != resolution.entry:
            raise PolicyError("Cargo resolved a different named root package")
        targets = selected["targets"]
        libraries = [target for target in targets if target["kind"] == ["lib"]]
        if len(libraries) != 1 or libraries[0]["crate_types"] != ["lib"]:
            raise PolicyError("extern context requires exactly one ordinary library target")
        target = libraries[0]
        name, edition, unit_tests = target["name"], target["edition"], target["test"]
        source = f"{crate}/src/lib.rs"
        if (edition not in ("2018", "2021", "2024") or selected["edition"] != edition
                or not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", name) or not isinstance(unit_tests, bool)):
            raise PolicyError("extern context requires one supported Rust library identity")
        if _extern_path(root, target["src_path"]) != source:
            raise PolicyError("extern context requires the conventional src/lib.rs target")
        # Conventional integration tests are separate crate targets. Bind their
        # tracked sources below without using them as the selected library.
        auxiliary_tests: set[str] = set()
        for auxiliary in targets:
            if auxiliary is target:
                continue
            test_name = auxiliary.get("name")
            if (auxiliary["kind"] != ["test"] or auxiliary.get("crate_types") != ["bin"]
                    or auxiliary.get("edition") != edition or auxiliary.get("test") is not True
                    or auxiliary.get("doctest") is not False or test_name == name
                    or not isinstance(test_name, str) or not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", test_name)):
                raise PolicyError("extern context requires one ordinary library and only conventional integration tests")
            test_source = _extern_path(root, auxiliary["src_path"])
            if test_source != f"{crate}/tests/{test_name}.rs" or test_source in auxiliary_tests:
                raise PolicyError("extern context requires distinct conventional integration test sources")
            auxiliary_tests.add(test_source)
        if entry is not None:
            native = _extern_resolution(root, entry, native_metadata)
            if (native.workspace != resolution.workspace or native.entry != resolution.entry
                    or native.packages.get(package_id) != selected
                    or not _extern_normal_reaches(resolution, package_id)
                    or not _extern_normal_reaches(native, package_id)):
                raise PolicyError("the named library is not proved in the program's native normal dependency graph")
            if any(resolution.packages.get(pkg_id) != pkg for pkg_id, pkg in native.packages.items()):
                raise PolicyError("native Cargo package identities differ from the complete graph")
            for pkg_id in native.nodes:
                if (pkg_id not in resolution.nodes or not _extern_bindings_by_identity(native, pkg_id)
                        <= _extern_bindings_by_identity(resolution, pkg_id)):
                    raise PolicyError("native Cargo bindings are outside the complete graph")
        complete_edges = _extern_edges(resolution, package_id)
        names: set[str] = set()
        bindings = []
        for edge in complete_edges:
            name_in_externs = edge["name"]
            if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", name_in_externs) or name_in_externs in names:
                raise PolicyError("invalid or ambiguous Cargo extern dependency")
            for kind in edge["dep_kinds"]:
                bindings.append((name_in_externs, kind["kind"], kind["target"]))
            names.add(name_in_externs)
        local_manifests = {_extern_path(root, pkg["manifest_path"]) for pkg in resolution.packages.values()
                           if pkg["source"] is None}
        if len(bindings) != len(set(bindings)):
            raise PolicyError("Cargo reported duplicate dependency conditions")
        bindings.sort(key=lambda row: (row[0], row[1] or "", row[2] or ""))
        return ExternTarget(resolution.workspace, manifest, source, edition, name, unit_tests, tuple(sorted(names)),
                            tuple(bindings), tuple(sorted(local_manifests)), tuple(sorted(auxiliary_tests)))
    except (AttributeError, IndexError, KeyError, TypeError) as error:
        raise PolicyError("Cargo produced malformed extern context data") from error


def _protected_directory(root: Path, path: Path) -> Path:
    if not path.is_absolute() or path.resolve() != path or not path.is_dir() or path.is_relative_to(root):
        raise PolicyError("trusted toolchain and Cargo home must be canonical directories outside the checkout")
    return path


def _extern_configs(root: Path, directory: Path, cargo_home: Path) -> dict[str, str]:
    configs = {}
    for location in (directory, *directory.parents):
        settings = location / ".cargo"
        if settings.is_symlink():
            raise PolicyError(f"{settings}: linked Cargo configuration directory")
        for name in ("config", "config.toml"):
            config = settings / name
            if config.is_symlink() or (config.exists() and (not config.is_file() or not location.is_relative_to(root))):
                raise PolicyError(f"{config}: unverified Cargo configuration")
            if config.is_file():
                check_cargo_config(str(config), parse_toml(str(config), read_text(config)))
                relative = config.relative_to(root).as_posix()
                configs[relative] = _extern_input_digest(root, relative)
    for name in ("config", "config.toml", "credentials", "credentials.toml"):
        item = cargo_home / name
        if item.exists() or item.is_symlink():
            raise PolicyError(f"{item}: unverified Cargo home input")
    return configs


def _extern_input_digest(root: Path, relative: str) -> str:
    path = root / relative
    if path.resolve() != path or not path.is_file():
        raise PolicyError(f"{relative}: missing or redirected extern context input")
    actual = read_text(path)
    if git(root, "cat-file", "blob", f"HEAD:{relative}") != actual:
        raise PolicyError(f"{relative}: input differs from the verified checkout")
    return hashlib.sha256(actual.encode()).hexdigest()


def _check_extern_environment(environ: Mapping[str, str]) -> None:
    overrides = {"RUSTC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "RUSTC_BOOTSTRAP", "RUSTFLAGS",
                 "CARGO_ENCODED_RUSTFLAGS", "LD_PRELOAD", "LD_LIBRARY_PATH"}
    unexpected = sorted(name for name, value in environ.items() if value and (
        name in overrides or name.startswith(("CARGO_BUILD_", "CARGO_TARGET_", "CARGO_UNSTABLE_"))
    ))
    if unexpected:
        raise PolicyError(f"unsupported compiler environment: {', '.join(unexpected)}")


def extern_context(
    root: Path, crate: str, head: str, toolchain: Path, toolchain_fingerprints: Path, cargo_home: Path, timeout: float,
    environ: Mapping[str, str] = os.environ, *, resolve_from: str | None = None, target_host: str | None = None,
    module: str | None = None,
) -> dict:
    """Emit evidence only. The protected caller supplies the approved tools and cache."""
    if sys.platform != "linux":
        raise PolicyError("extern context requires the Linux metadata worker")
    _check_extern_environment(environ)
    if not re.fullmatch(r"[0-9a-f]{40}", head) or git(root, "rev-parse", "HEAD^{commit}").strip() != head:
        raise PolicyError("extern context requires the exact checkout commit")
    if git(root, "rev-parse", "--show-toplevel").strip() != str(root) or any(tree_state(root)):
        raise PolicyError("extern context requires a clean repository root")
    if (resolve_from is None) != (target_host is None) or resolve_from == crate:
        raise PolicyError("dependent extern context requires a distinct --resolve-from and a native --target")
    entry = resolve_from or crate
    for name in {crate, entry}:
        if not _SAFE_PATH.fullmatch(name) or _join("", name) != name or not name.startswith(("code/packages/", "code/programs/")):
            raise PolicyError("extern context requires named package or program directories")
        _extern_input_digest(root, f"{name}/Cargo.toml")
    module_source = None
    if module is not None:
        if not re.fullmatch(r"[a-z][a-z0-9_]*", module):
            raise PolicyError("extern context requires a conventional named Rust module")
        module_source = f"{crate}/src/{module}.rs"
        _extern_input_digest(root, module_source)
    refuse_links(root)
    directory = root / entry
    toolchain = _protected_directory(root, toolchain)
    cargo_home = _protected_directory(root, cargo_home)
    def current_configs() -> dict[str, str]:
        configs = _extern_configs(root, directory, cargo_home)
        if resolve_from is not None:
            configs.update(_extern_configs(root, root / crate, cargo_home))
        return configs

    configs = current_configs()
    version = cargo_lockfiles.pinned_rust_version(root)
    if not version:
        raise PolicyError("extern context requires an exact repository Rust pin")
    _extern_input_digest(root, "mise.toml")
    if (not toolchain_fingerprints.is_absolute() or toolchain_fingerprints.resolve() != toolchain_fingerprints
            or toolchain_fingerprints.is_relative_to(root) or not toolchain_fingerprints.is_file()):
        raise PolicyError("the approved toolchain fingerprints must be a regular file outside the checkout")
    pin_text = read_text(toolchain_fingerprints, MAX_LINE_BYTES)
    pin = _table("approved toolchain fingerprints", parse_json("approved toolchain fingerprints", pin_text))
    if (set(pin) != {"schema", "version", "host", "sha256"} or pin["schema"] != "mosaic-rust-toolchain-v1"
            or pin["version"] != version or not isinstance(pin["host"], str) or not re.fullmatch(r"[a-z0-9_-]+", pin["host"])):
        raise PolicyError("the approved toolchain fingerprints have an unsupported identity")
    host = pin["host"]
    if target_host is not None and target_host != host:
        raise PolicyError("dependent extern context requires the approved native compiler target")
    cargo, rustc = (toolchain / "bin" / name for name in ("cargo", "rustc"))
    target_dir = toolchain / "lib/rustlib" / host / "lib"
    std = sorted(target_dir.glob("libstd-*.rlib"))
    driver = sorted((toolchain / "lib").glob("librustc_driver-*.so"))
    if len(std) != 1 or len(driver) != 1:
        raise PolicyError("the approved compiler driver or standard library is missing or ambiguous")
    tools = {"cargo": cargo, "rustc": rustc, "compiler_driver": driver[0], "stdlib": std[0]}
    fingerprints = _table("approved toolchain SHA-256", pin["sha256"])
    if set(fingerprints) != set(tools):
        raise PolicyError("the approved toolchain fingerprints are incomplete")

    def check_fingerprints() -> None:
        for name, path in tools.items():
            if path.resolve() != path or not path.is_file():
                raise PolicyError(f"the approved {name} input is missing or redirected")
            with path.open("rb") as handle:
                if hashlib.file_digest(handle, "sha256").hexdigest() != fingerprints[name]:
                    raise PolicyError(f"the protected {name} differs from the approved fingerprint")

    check_fingerprints()
    env = {"HOME": str(cargo_home), "CARGO_HOME": str(cargo_home), "RUSTC": str(rustc)}
    deadline = Deadline(timeout)

    def checked(tool: Path, *args: str, limit: int = MAX_OUTPUT_BYTES) -> str:
        code, out = run_bounded([str(tool), *args], directory, deadline.limit(timeout), limit=limit, env=env)
        if code != 0:
            raise PolicyError(f"{tool.name} {args[0]} could not verify locked offline extern context")
        return out

    rust_version = checked(rustc, "--version", "--verbose", limit=MAX_LINE_BYTES).splitlines()
    if (
        f"release: {version}" not in rust_version or f"host: {host}" not in rust_version
        or not checked(cargo, "--version", limit=MAX_LINE_BYTES).startswith(f"cargo {version} ")
        or checked(rustc, "--print", "sysroot", limit=MAX_LINE_BYTES).strip() != str(toolchain)
        or checked(rustc, "--print", "target-libdir", limit=MAX_LINE_BYTES).strip() != str(target_dir)
    ):
        raise PolicyError("the protected toolchain differs from the repository pin")
    arguments = ("metadata", "--format-version", "1", "--locked", "--offline",
                 "--manifest-path", str(directory / "Cargo.toml"))
    output = checked(cargo, *arguments, "--all-features", limit=64 * MAX_OUTPUT_BYTES)
    complete = parse_json("Cargo extern context", output)
    native_output = None
    native = None
    if resolve_from is not None:
        # Use the platform filter only to prove native reach. The full graph
        # remains the authority for the set of possible external bindings.
        native_output = checked(cargo, *arguments, "--filter-platform", host, limit=64 * MAX_OUTPUT_BYTES)
        native = parse_json("native Cargo extern context", native_output)
    target = resolved_extern_target(root, crate, complete, entry=resolve_from, native_metadata=native)
    paths = {*target.local_manifests, target.source, *target.auxiliary_tests, "mise.toml",
             f"{target.workspace}/Cargo.toml" if target.workspace else "Cargo.toml",
             f"{target.workspace}/Cargo.lock" if target.workspace else "Cargo.lock"}
    if module_source is not None:
        paths.add(module_source)
    inputs = {**configs, **{path: _extern_input_digest(root, path) for path in sorted(paths)}}
    if (configs != current_configs() or any(tree_state(root))
            or git(root, "rev-parse", "HEAD^{commit}").strip() != head):
        raise PolicyError("the checkout changed during extern resolution")
    check_fingerprints()
    if read_text(toolchain_fingerprints, MAX_LINE_BYTES) != pin_text:
        raise PolicyError("the approved fingerprint file changed during extern resolution")
    return {
        "schema": "mosaic-rust-extern-context-v1", "head": head, "crate": crate, "workspace": target.workspace,
        "manifest": target.manifest, "source": target.source, "edition": target.edition, "module_source": module_source,
        "library_target": target.library_name, "unit_tests": target.unit_tests,
        "resolution_manifest": f"{entry}/Cargo.toml", "resolution_target": target_host,
        "native_metadata_sha256": hashlib.sha256(native_output.encode()).hexdigest() if native_output is not None else None,
        "extern_names": list(target.extern_names), "host": host,
        "extern_bindings": [{"name": name, "kind": kind, "target": cfg} for name, kind, cfg in target.extern_bindings],
        "inputs_sha256": inputs, "toolchain_sha256": fingerprints,
        "toolchain_pin_sha256": hashlib.sha256(pin_text.encode()).hexdigest(),
        "cargo_metadata_sha256": hashlib.sha256(output.encode()).hexdigest(),
    }


def base_baseline(root: Path, ref: str) -> Baseline | None:
    """The data at ``ref``; ``None`` only if ``ref`` has no data directory."""

    if ref.startswith("-"):
        raise PolicyError(f"base ref {ref!r} is not a commit")
    git(root, "rev-parse", "--verify", f"{ref}^{{commit}}")
    listing = git(root, "ls-tree", "-r", "-z", "--name-only", ref, "--", DATA_DIR)
    names = [n for n in listing.split("\0") if n]
    if not names:
        return None
    return parse_baseline({n.removeprefix(DATA_DIR + "/"): git(root, "show", f"{ref}:{n}") for n in names})


def inventory(measured: dict[str, tuple[list[Finding], Declarations]]) -> dict[str, dict]:
    """What each crate's data file should hold today."""

    return {
        crate: {
            "findings": dict(sorted(Counter(f.kind for f in findings).items())),
            "capabilities": list(declared.capabilities),
            "exceptions": list(declared.exceptions),
        }
        for crate, (findings, declared) in sorted(measured.items())
    }


def main(
    argv: list[str] | None = None,
    *,
    toolchain: Callable[[Path], list[str]] = cargo_command,
    metadata: Callable[[Path, list[str], str, Callable[[], float]], dict] = cargo_metadata,
    environ: Mapping[str, str] = os.environ,
) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("command", choices=("check", "inventory", "select", "extern-context"))
    parser.add_argument("--diff-base", default="", help="select: the ref the change is compared with")
    parser.add_argument("--reconcile", action="store_true", help="a full build of main: every crate, and history")
    parser.add_argument("--crate", action="append", default=[], help="check only this crate (repeatable)")
    parser.add_argument("--crates", help="the same, as one space-separated argument")
    parser.add_argument("--setcheck", action="store_true", help="only the drifted crates and --crates")
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[2])
    parser.add_argument("--base-ref")
    parser.add_argument("--analyzer", type=Path, help="use this binary instead of building one")
    parser.add_argument("--timeout", type=float, default=RUN_TIMEOUT_SECONDS)
    parser.add_argument("--deadline", type=float, default=TOTAL_DEADLINE_SECONDS)
    parser.add_argument("--head", help="extern-context: the exact clean checkout commit")
    parser.add_argument("--trusted-toolchain", type=Path, help="extern-context: approved installed Rust toolchain")
    parser.add_argument("--trusted-cargo-home", type=Path, help="extern-context: protected offline Cargo cache")
    parser.add_argument("--toolchain-fingerprints", type=Path, help="extern-context: independently approved toolchain digests")
    parser.add_argument("--resolve-from", help="extern-context: audited consuming package or program")
    parser.add_argument("--target", help="extern-context: the approved native target for --resolve-from")
    parser.add_argument("--module", help="extern-context: one conventional library module to bind")
    args = parser.parse_args(argv)
    root = args.root.resolve()
    context_options = (args.head, args.trusted_toolchain, args.toolchain_fingerprints, args.trusted_cargo_home)
    if args.command == "extern-context":
        if (len(args.crate) != 1 or not all(context_options) or args.reconcile or args.setcheck
                or args.crates is not None or args.diff_base or args.base_ref or args.analyzer):
            parser.error("extern-context requires one --crate, --head, --trusted-toolchain, --toolchain-fingerprints and --trusted-cargo-home")
        try:
            proof = extern_context(root, args.crate[0], *context_options, min(args.timeout, args.deadline), environ,
                                   resolve_from=args.resolve_from, target_host=args.target, module=args.module)
        except (OSError, PolicyError, RecursionError, subprocess.TimeoutExpired) as error:
            print(f"mosaic capability gate: FAIL: {log_safe(str(error))}", file=sys.stderr)
            return 2
        print(json.dumps(proof, sort_keys=True))
        return 0
    if any(value is not None for value in (*context_options, args.resolve_from, args.target, args.module)):
        parser.error("extern-context arguments require the extern-context command")
    if args.command == "select":
        if args.reconcile:
            mode, crates, why = "reconcile", [], "full build of main: reconciliation"
        else:
            try:
                mode, crates, why = select(root, args.diff_base)
            except WiringError as error:
                print(f"mosaic capability gate: FAIL: {printable(str(error))}", file=sys.stderr)
                return 1
        print(f"mosaic capability gate: {printable(why)}", file=sys.stderr)
        print(f"mode={mode}\ncrates={' '.join(crates)}")  # GITHUB_OUTPUT
        return 0
    if args.crates is not None and (args.crates or not args.setcheck):
        args.crate += args.crates.split(" ")  # an empty one is unknown, so fails
    if args.reconcile and (args.crate or args.base_ref or args.setcheck):
        parser.error("--reconcile judges every crate against history: no --crate, --setcheck or --base-ref")
    asked = set(args.crate)
    only = asked if asked or args.setcheck else None
    try:
        deadline = Deadline(args.deadline)
        before = tree_state(root)
        # On a CI checkout anything already there was left by an earlier step
        # in the same job (a docs rebuild, a dependency install).  That is
        # reported, not failed: failing here would turn another step's stray
        # file into a red gate nobody can explain.  What protects the check is
        # the comparison below, which sees any change made while the gate ran:
        # new files, even inside an untracked directory, and further edits to
        # a file that was already modified (``git diff HEAD`` changes too).
        if environ.get("CI") and any(before):
            changed = before[0].split("\0")[:5]
            print(
                f"mosaic capability gate: note: the working tree was already changed before the check: "
                f"{log_safe(repr(changed))}",
                file=sys.stderr,
            )
        baseline = read_data(root)
        manifests = load_manifests(root)
        cargo = functools.cache(lambda: toolchain(root))
        listed, harness = crate_set(manifests, set(baseline.excluded))
        check_configs(root, {*listed, *harness, *baseline.crates})  # before cargo reads them
        if only is None or args.setcheck:
            reached = cargo_reached(
                root, listed + harness, manifests,
                lambda crate: metadata(root, cargo(), crate, lambda: deadline.limit(args.timeout)),
            )
        else:
            # Named crates, and no file changed that could move the set (or
            # ``select`` would have said setcheck): the data stands for it.
            reached = set(baseline.crates) & set(manifests)
        listed, harness = crate_set(manifests, set(baseline.excluded), reached)
        check_configs(root, {*listed, *harness})
        if args.setcheck:
            # Resolution can discover membership changes beyond the requested
            # crates. Ordinary scoped checks keep the selector's crate list.
            only = asked | (set(listed) ^ set(baseline.crates))
        with tempfile.TemporaryDirectory(prefix="mosaic-capability-") as target:
            if args.analyzer or only == set():
                binary = args.analyzer.resolve() if args.analyzer else None  # nothing to analyse
            else:
                # A private target directory unless the caller chose one, so the
                # gate leaves nothing behind in the checkout.
                private = None if "CARGO_TARGET_DIR" in os.environ else target
                binary = build_analyzer(
                    root, cargo(), private, deadline.limit(BUILD_TIMEOUT_SECONDS), cwd=Path(target)
                )
            errors, measured = evaluate(
                manifests,
                baseline,
                lambda crate: read_manifest_file(root, crate),
                lambda crate: run_bounded(
                    [str(binary), "--dir", str(root / crate)], root, deadline.limit(args.timeout)
                ),
                lambda crate: odd_source_paths(root, crate),
                only,
                reached,
            )
        base = base_baseline(root, args.base_ref) if args.base_ref else None
        if base is not None:
            errors += compare_base(baseline, base, only)
        # Asking about a name nobody knows must not pass with 0 crates.
        known = {*listed, *harness, *baseline.crates, *(base.crates if base else ())}
        errors += [f"{c!r}: not a crate of the gate, and not in its data" for c in sorted(asked - known)]
        if base is not None:
            # Renaming a package, say, must not quietly take a crate out.
            errors += [f"{c}: was in the gate, still has a Cargo.toml, and is no longer in the set"
                       for c in sorted(set(base.crates) & set(manifests) - set(listed))]
        if args.reconcile:
            floor = lowest_totals(history_totals(root))
            errors += compare_totals(baseline.totals(), floor, "an earlier commit on main")
        if tree_state(root) != before:
            raise PolicyError("checking changed the working tree; the gate must not modify it")
    except (PolicyError, subprocess.TimeoutExpired, OSError, RecursionError) as error:
        print(f"mosaic capability gate: FAIL: {log_safe(str(error))}", file=sys.stderr)
        return 2
    if args.command == "inventory":
        # A crate that could not be measured must not read as a clean one.
        unmeasured = sorted((set(baseline.crates) if only is None else only) - set(measured))
        if unmeasured:
            print("\n".join(f"  - {log_safe(e)}" for e in errors), file=sys.stderr)
            print(f"mosaic capability gate: FAIL: {len(unmeasured)} crate(s) not measured", file=sys.stderr)
            return 1
        print(json.dumps(inventory(measured), indent=2))
        return 0
    if errors:
        print(f"mosaic capability gate: FAIL ({len(errors)} problem(s))", file=sys.stderr)
        for error in errors:
            print(f"  - {log_safe(error)}", file=sys.stderr)
        return 1
    total = sum(len(findings) for findings, _ in measured.values())
    print(f"mosaic capability gate: PASS ({len(measured)} crates, {total} recorded findings)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
