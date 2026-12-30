"""The pure half of the sharded-changelog check (CI-S20).

Why this exists
===============

Each package keeps its changelog as one file per entry, so that two pull
requests never edit the same file::

    code/packages/rust/foo/
        CHANGELOG.d/
            _meta.md                      <- the title and preamble
            00010-0-1-0-459d14ca.md       <- one entry; 00010 is its rank
            00020-ADD-BAR-1a2b3c4d.md

Rendering sorts by file name, so two shards with the same rank have no stated
order. ``check:doc-shards`` only ever looked at the documents in its own table;
this module looks at all of them.

How the baselines work
======================

Some directories already break the rules. They are listed, and the list may
only get shorter (a "ratchet"). Only a *new* violation fails::

                        tree breaks rule?
                        yes              no
    listed in baseline  allowed          WARN: stale entry, delete it
    not listed          FAIL: finding    fine

    and, against the merge base: a line that was not there before FAILS.

A stale entry only warns so that a pull request which was already open, and
shards a listed package, cannot turn main red when it merges.

No host access
==============

Nothing here runs git, opens a file or prints. The caller hands in a ``Repo``
(three small methods) and receives a list of findings, so the unit tests drive
every rule with an in-memory fake. The real adapter lives in
``changelog_shard_policy.py``. ``Repo`` is a hand-written bridge; no generated
Warrant capability interface exists for Python scripts yet.
"""

from __future__ import annotations

import re
from collections.abc import Iterable, Mapping, Sequence
from dataclasses import dataclass
from typing import Protocol

#: Where the two baselines live, relative to the repository root.
DATA_DIR = "code/specs/data/changelog-shards"
RANKS_BASELINE = f"{DATA_DIR}/repeated-ranks-baseline.txt"
MONOLITHS_BASELINE = f"{DATA_DIR}/monolithic-baseline.txt"
EMPTY_BASELINE = f"{DATA_DIR}/empty-shards-baseline.txt"
BASELINES = (RANKS_BASELINE, MONOLITHS_BASELINE, EMPTY_BASELINE)

SHARD_DIR = "CHANGELOG.d"
META = "_meta.md"
MONOLITH = "CHANGELOG.md"
PACKAGE_ROOTS = ("code/packages/", "code/programs/")
#: Git modes of a regular file; 120000 is a symlink, 160000 a submodule.
REGULAR_MODES = frozenset({"100644", "100755"})

RANK_RE = re.compile(r"([0-9]{5})-.+\.md")  # used with fullmatch
#: C0 controls and DEL. A file name may hold them; a shard name may not.
CONTROL_RE = re.compile(r"[\x00-\x1f\x7f]")
#: What may not reach a log raw: controls, line separators, and the lone
#: surrogates that stand for undecodable bytes in a path.
UNPRINTABLE_RE = re.compile(r"[\x00-\x1f\x7f-\x9f\u2028\u2029\ud800-\udfff]")
#: The lines git writes around a conflict. ``=======`` is left out because it
#: is also a valid Markdown heading underline.
CONFLICT_RE = re.compile(r"^(<{7}|>{7}) ", re.MULTILINE)

HEADERS = {
    RANKS_BASELINE: (
        "# CI-S20 R2: shard directories that already repeated a rank.\n"
        "# This list may only shrink. Remove a line when its ranks are unique.\n"
    ),
    MONOLITHS_BASELINE: (
        "# CI-S20 R3: package directories with CHANGELOG.md and no CHANGELOG.d.\n"
        "# This list may only shrink. Remove a line when you shard the package.\n"
    ),
    EMPTY_BASELINE: (
        "# CI-S20 R4: shard files that were already 0 bytes.\n"
        "# This list may only shrink. Remove a line when the entry is written.\n"
    ),
}


class PolicyError(Exception):
    """The check cannot tell whether the tree is clean, so it must not pass."""


@dataclass(frozen=True)
class Entry:
    """One line of git's record of a tree."""

    mode: str
    oid: str
    path: str
    stage: int = 0  # non-zero means an unresolved merge in the index


class Repo(Protocol):
    """The only authority the check needs: read git's records."""

    def entries(self, rev: str | None) -> Iterable[Entry]:
        """Everything under ``code/``; ``rev`` None means the index."""

    def blobs(self, oids: Sequence[str]) -> Mapping[str, bytes]:
        """The contents of the named blobs."""

    def merge_base(self, ref: str, rev: str | None) -> str:
        """The merge base of ``ref`` and ``rev`` (None: HEAD), or PolicyError."""


@dataclass(frozen=True)
class Tree:
    """What the rules are judged on, gathered from one listing."""

    #: shard directory -> {name relative to it: entry}
    shard_dirs: dict[str, dict[str, Entry]]
    #: package directories with CHANGELOG.md and no CHANGELOG.d
    monoliths: set[str]
    #: every entry by path, for reading the baselines out of the same tree
    by_path: dict[str, Entry]


@dataclass(frozen=True)
class Result:
    findings: list[str]
    notes: list[str]
    warnings: list[str]
    shard_dirs: int = 0
    repeated: int = 0
    monoliths: int = 0


def survey(entries: Iterable[Entry]) -> Tree:
    """Sort one listing into shard directories and monolithic packages."""

    shard_dirs: dict[str, dict[str, Entry]] = {}
    by_path: dict[str, Entry] = {}
    changelogs: set[str] = set()
    for entry in entries:
        by_path[entry.path] = entry
        parts = entry.path.split("/")
        if parts[0] != "code":
            continue
        if SHARD_DIR in parts:
            cut = parts.index(SHARD_DIR) + 1
            directory = "/".join(parts[:cut])
            # A file, link or submodule that is itself *named* CHANGELOG.d
            # leaves an empty relative name; it is reported as not a directory.
            shard_dirs.setdefault(directory, {})["/".join(parts[cut:])] = entry
        # Any letter case: on a case-blind file system it is the same file.
        elif parts[-1].lower() == MONOLITH.lower() and entry.path.startswith(
            PACKAGE_ROOTS
        ):
            changelogs.add("/".join(parts[:-1]))
    sharded = {d.rsplit("/", 1)[0] for d in shard_dirs}
    return Tree(shard_dirs, changelogs - sharded, by_path)


def dual_monoliths(tree: Tree) -> dict[str, list[Entry]]:
    """Find tracked monoliths beside shards, including case-only variants.

    R3 deliberately removes these directories from ``monoliths``. Inspect the
    exact Git paths instead: lowercasing the path here would allow a case-only
    rename to masquerade as unchanged history on a case-blind checkout.
    """

    sharded = {directory.rsplit("/", 1)[0] for directory in tree.shard_dirs}
    found: dict[str, list[Entry]] = {}
    for path, entry in tree.by_path.items():
        directory, _, name = path.rpartition("/")
        if (
            directory in sharded
            and directory.startswith(PACKAGE_ROOTS)
            and name.lower() == MONOLITH.lower()
        ):
            found.setdefault(directory, []).append(entry)
    return {directory: sorted(entries, key=lambda e: e.path)
            for directory, entries in sorted(found.items())}


def dual_format_findings(current: Tree, base: Tree) -> list[str]:
    """R6: an inherited dual monolith is frozen by exact Git path/mode/blob.

    The merge base supplies provenance. There is no mutable baseline file that
    the checked branch can edit to authorize its own monolith append.
    """

    inherited = dual_monoliths(base)
    findings = []
    for directory, entries in dual_monoliths(current).items():
        before = inherited.get(directory)
        if len(entries) != 1 or entries[0].stage or entries[0].mode not in REGULAR_MODES:
            findings.append(
                f"R6 {directory}: dual-format monolith must be one merged regular file"
            )
        elif before is None:
            findings.append(
                f"R6 {directory}: new dual-format changelog; migrate {MONOLITH} "
                f"into {SHARD_DIR} before adding shards"
            )
        elif [(e.path, e.mode, e.oid) for e in entries] != [
            (e.path, e.mode, e.oid) for e in before
        ]:
            findings.append(
                f"R6 {directory}: inherited dual-format {MONOLITH} changed "
                "path, mode, or blob since the merge base; migrate it into shards"
            )
    return findings


def repeated_ranks(names: Iterable[str]) -> dict[str, list[str]]:
    """rank -> the names that share it, for ranks used more than once."""

    ranks: dict[str, list[str]] = {}
    for name in names:
        match = RANK_RE.fullmatch(name)
        if match and "/" not in name:
            ranks.setdefault(match.group(1), []).append(name)
    return {r: sorted(n) for r, n in sorted(ranks.items()) if len(n) > 1}


def shape_findings(directory: str, files: Mapping[str, Entry]) -> list[str]:
    """R1, the part that needs no file contents."""

    if "" in files:
        return [f"R1 {directory}: must be a directory, not a file or link"]
    findings = []
    if META not in files:
        findings.append(
            f"R1 {directory}: no {META}; put the title and preamble there "
            "(and move any CHANGELOG.md beside it into shards)"
        )
    for name, entry in sorted(files.items()):
        if CONTROL_RE.search(name):
            findings.append(f"R1 {directory}/{name}: control character in the name")
        if name.lower().endswith(".md") and not name.endswith(".md"):
            findings.append(f"R1 {directory}/{name}: the suffix must be lowercase .md")
        if "/" in name:
            findings.append(f"R1 {directory}/{name}: shards may not be nested")
        elif entry.stage:
            findings.append(f"R1 {directory}/{name}: unresolved merge")
        elif entry.mode not in REGULAR_MODES:
            findings.append(
                f"R1 {directory}/{name}: not a regular file (mode {entry.mode})"
            )
    return findings


def content_finding(path: str, data: bytes) -> str | None:
    """R1, "parses": the reason this shard does not, or None."""

    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError as error:
        return f"R1 {path}: not valid UTF-8 (byte offset {error.start})"
    if "\0" in text:
        return f"R1 {path}: contains a NUL byte"
    if CONFLICT_RE.search(text):
        return f"R1 {path}: contains a merge-conflict marker"
    return None


def parse_baseline(data: bytes, where: str) -> set[str]:
    """One path per line, sorted and unique, so diffs stay readable."""

    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError as error:
        raise PolicyError(f"{where}: not valid UTF-8") from error
    lines = [x for x in text.splitlines() if x.strip() and not x.startswith("#")]
    if lines != sorted(set(lines)):
        raise PolicyError(f"{where}: entries must be sorted and unique")
    return set(lines)


def format_baseline(path: str, lines: Iterable[str]) -> str:
    ordered = sorted(set(lines))
    for line in ordered:
        # Such a path would split into other lines, or not encode at all.
        if UNPRINTABLE_RE.search(line):
            raise PolicyError(f"cannot list {line!r} in {path}: rename it")
    return HEADERS[path] + "".join(f"{x}\n" for x in ordered)


def printable(text: str) -> str:
    """``text`` on one line, with anything unprintable shown as an escape."""

    return UNPRINTABLE_RE.sub(
        lambda m: m.group().encode("unicode_escape").decode("ascii"), text
    )


def stale_warnings(
    rule: str, baseline: str, actual: set[str], listed: set[str], why: str
) -> list[str]:
    """Entries the tree no longer needs, with the exact line to delete."""

    return [
        f"{rule} stale entry ({why}): delete the line `{x}` from {baseline}"
        for x in sorted(listed - actual)
    ]


def growth_findings(baseline: str, current: set[str], base: set[str]) -> list[str]:
    """R5: nothing may be added to a baseline."""

    return [
        f"R5 {x}: added to {baseline} since the base ref; baselines only shrink"
        for x in sorted(current - base)
    ]


def baseline_from(repo: Repo, tree: Tree, path: str) -> set[str] | None:
    """Read a baseline out of a surveyed tree; None if the tree lacks it."""

    entry = tree.by_path.get(path)
    if entry is None:
        return None
    if entry.mode not in REGULAR_MODES or entry.stage:
        raise PolicyError(f"{path}: must be a regular, merged file")
    return parse_baseline(repo.blobs([entry.oid])[entry.oid], path)


@dataclass(frozen=True)
class Scan:
    """Every violation the tree holds, baselined or not."""

    findings: list[str]  # R1, which has no baseline
    #: shard directory -> rank -> the names sharing it
    repeats: dict[str, dict[str, list[str]]]
    monoliths: set[str]
    empty: set[str]  # paths of 0-byte shards

    def violations(self) -> dict[str, set[str]]:
        """baseline path -> the lines the tree actually needs there."""

        return {
            RANKS_BASELINE: set(self.repeats),
            MONOLITHS_BASELINE: self.monoliths,
            EMPTY_BASELINE: self.empty,
        }


def scan(repo: Repo, tree: Tree) -> Scan:
    if not tree.shard_dirs:
        # An empty listing would otherwise pass every rule.
        raise PolicyError("found no CHANGELOG.d under code/; refusing to pass")

    findings: list[str] = []
    readable: list[Entry] = []
    repeats: dict[str, dict[str, list[str]]] = {}
    for directory, files in sorted(tree.shard_dirs.items()):
        findings += shape_findings(directory, files)
        readable += [
            e
            for name, e in files.items()
            if name.endswith(".md")
            and "/" not in name
            and not e.stage
            and e.mode in REGULAR_MODES
        ]
        if found := repeated_ranks(files):
            repeats[directory] = found

    contents = repo.blobs(sorted({e.oid for e in readable}))
    empty = set()
    for entry in sorted(readable, key=lambda e: e.path):
        if not contents[entry.oid]:
            empty.add(entry.path)
        elif reason := content_finding(entry.path, contents[entry.oid]):
            findings.append(reason)
    return Scan(findings, repeats, tree.monoliths, empty)


def listed_in(repo: Repo, tree: Tree) -> dict[str, set[str]]:
    """The baselines of the tree being checked; all of them must be there."""

    listed = {}
    for path in BASELINES:
        found = baseline_from(repo, tree, path)
        if found is None:
            raise PolicyError(f"{path} is missing from the tree being checked")
        listed[path] = found
    return listed


def check(repo: Repo, rev: str | None = None, base_ref: str | None = None) -> Result:
    """Apply R1–R6 to the tree at ``rev`` (None: the index)."""

    tree = survey(repo.entries(rev))
    seen = scan(repo, tree)
    listed = listed_in(repo, tree)
    findings = list(seen.findings)

    # Name the colliding files for new offenders: that is what gets renamed.
    for directory in sorted(set(seen.repeats) - listed[RANKS_BASELINE]):
        for rank, names in seen.repeats[directory].items():
            findings.append(
                f"R2 {directory}: rank {rank} is used by {', '.join(names)}; "
                "give the newer shard the next free rank"
            )
    findings += [
        f"R3 {d}: has {MONOLITH} and no {SHARD_DIR}; start sharded "
        f"({SHARD_DIR}/{META} plus one file per entry)"
        for d in sorted(seen.monoliths - listed[MONOLITHS_BASELINE])
    ]
    findings += [
        f"R4 {p}: empty shard; write the entry"
        for p in sorted(seen.empty - listed[EMPTY_BASELINE])
    ]

    actual = seen.violations()
    warnings: list[str] = []
    for rule, path, why in (
        ("R2", RANKS_BASELINE, "no rank is repeated there now"),
        ("R3", MONOLITHS_BASELINE, f"not a directory with only {MONOLITH}"),
        ("R4", EMPTY_BASELINE, "no empty shard at that path"),
    ):
        warnings += stale_warnings(rule, path, actual[path], listed[path], why)

    notes: list[str] = []
    if base_ref is not None:
        base_tree = survey(repo.entries(repo.merge_base(base_ref, rev)))
        findings += dual_format_findings(tree, base_tree)
        for path, current in listed.items():
            base = baseline_from(repo, base_tree, path)
            if base is None:
                notes.append(f"{path} does not exist at the base; growth not checked")
            else:
                findings += growth_findings(path, current, base)
    else:
        for directory in dual_monoliths(tree):
            notes.append(
                f"R6 {directory}: dual-format changelog cannot be checked "
                "without --base-ref; release and CI must supply one"
            )

    return Result(
        findings,
        notes,
        warnings,
        len(tree.shard_dirs),
        len(seen.repeats),
        len(seen.monoliths),
    )


def current_baselines(repo: Repo, rev: str | None = None) -> dict[str, str]:
    """The baseline files that describe the tree as it is now."""

    seen = scan(repo, survey(repo.entries(rev)))
    return {
        path: format_baseline(path, lines) for path, lines in seen.violations().items()
    }


def pruned_baselines(repo: Repo, rev: str | None = None) -> dict[str, str]:
    """The baseline files that lose lines, without their stale entries.

    An intersection, so pruning can never add a line.
    """

    tree = survey(repo.entries(rev))
    actual = scan(repo, tree).violations()
    return {
        path: format_baseline(path, lines & actual[path])
        for path, lines in listed_in(repo, tree).items()
        if lines - actual[path]
    }
