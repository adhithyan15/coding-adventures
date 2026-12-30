#!/usr/bin/env python3
"""Check every ``CHANGELOG.d`` under ``code/`` (CI-S20).

The entry file: the only part of the check that runs git, writes a file or
prints. The rules are in ``changelog_shard_core.py`` and the specification in
``code/specs/CI-S20-sharded-changelog-ratchet.md``.

Usage::

    python3 code/scripts/changelog_shard_policy.py check [--base-ref origin/main]
    python3 code/scripts/changelog_shard_policy.py prune
    python3 code/scripts/changelog_shard_policy.py write

Dual-format monolith changes require ``--base-ref`` to check exact merge-base
path, mode, and blob identity. Without a base ref, the check reports that
limitation for each current dual package.

Files are listed and read from git (``ls-files``, ``ls-tree``, ``cat-file``),
so a sparse checkout is checked in full. ``check`` reads the index: ``git add``
new shards and baseline edits before running it. Exit status: 0 no new
violation (stale entries only warn), 1 findings, 2 the check could not tell.
"""

from __future__ import annotations

import argparse
import subprocess
import sys
from collections.abc import Callable, Sequence
from pathlib import Path

# CI runs scripts with -I, which leaves their directory off sys.path. Append
# (not insert), so nothing here can shadow a standard-library module.
sys.path.append(str(Path(__file__).resolve().parent))

import changelog_shard_core as core

#: (git arguments, standard input) -> standard output
RunGit = Callable[[Sequence[str], bytes], bytes]


def git_runner(root: Path) -> RunGit:
    def run(args: Sequence[str], stdin: bytes) -> bytes:
        done = subprocess.run(
            ["git", "-C", str(root), *args],
            input=stdin,
            capture_output=True,
            check=False,
        )
        if done.returncode != 0:
            message = done.stderr.decode("utf-8", "replace").strip()
            raise core.PolicyError(f"git {args[0]} failed: {message}")
        return done.stdout

    return run


class GitRepo:
    """``core.Repo`` over a git runner; it can only read."""

    def __init__(self, run: RunGit) -> None:
        self._run = run

    def _commit(self, ref: str) -> str:
        if not ref or ref.startswith("-"):
            raise core.PolicyError(f"invalid ref {ref!r}")
        out = self._run(["rev-parse", "--verify", f"{ref}^{{commit}}"], b"")
        return out.decode("ascii").strip()

    def entries(self, rev: str | None) -> list[core.Entry]:
        if rev is None:
            args = ["ls-files", "-s", "-z", "--", "code"]
        else:
            args = ["ls-tree", "-r", "-z", self._commit(rev), "--", "code"]
        found = []
        for record in self._run(args, b"").split(b"\0"):
            if not record:
                continue
            meta, path = record.split(b"\t", 1)
            fields = meta.decode("ascii").split()
            # ls-files: mode oid stage      ls-tree: mode type oid
            if rev is None:
                mode, oid, stage = fields[0], fields[1], int(fields[2])
            else:
                mode, oid, stage = fields[0], fields[2], 0
            found.append(
                core.Entry(mode, oid, path.decode("utf-8", "surrogateescape"), stage)
            )
        return found

    def blobs(self, oids: Sequence[str]) -> dict[str, bytes]:
        if not oids:
            return {}
        request = "".join(f"{oid}\n" for oid in oids).encode("ascii")
        out = self._run(["cat-file", "--batch"], request)
        found: dict[str, bytes] = {}
        at = 0
        for oid in oids:
            # "<oid> blob <size>\n<size bytes>\n", in the order asked.
            end = out.index(b"\n", at)
            header = out[at:end].split()
            if len(header) != 3 or header[1] != b"blob":
                raise core.PolicyError(f"git object {oid} cannot be read as a blob")
            size = int(header[2])
            found[oid] = out[end + 1 : end + 1 + size]
            at = end + 1 + size + 1
        return found

    def merge_base(self, ref: str, rev: str | None) -> str:
        head = self._commit("HEAD" if rev is None else rev)
        out = self._run(["merge-base", self._commit(ref), head], b"")
        return out.decode("ascii").strip()


def write_text(root: Path, relative: str, text: str) -> None:
    """Write ``root/relative``, never through a link or out of ``root``."""

    target = root / relative
    step = root
    for part in Path(relative).parts:
        step = step / part
        if step.is_symlink():
            raise core.PolicyError(f"refusing to write through the link {step}")
    if not target.resolve().is_relative_to(root.resolve()):
        raise core.PolicyError(f"refusing to write outside the repository: {target}")
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(text.encode("utf-8"))


def main(
    argv: list[str] | None = None,
    *,
    repo: core.Repo | None = None,
    write: Callable[[Path, str, str], None] = write_text,
    info: Callable[[str], None] = print,
    problem: Callable[[str], None] = lambda line: print(line, file=sys.stderr),
) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("command", choices=["check", "prune", "write"])
    parser.add_argument("--root", type=Path, default=Path.cwd())
    parser.add_argument("--rev", help="check this commit instead of the index")
    parser.add_argument("--base-ref", help="fail if a baseline grew since REF")
    args = parser.parse_args(argv)

    # Paths come from the tree being checked, so no line is printed raw.
    def say(line: str) -> None:
        info(core.printable(line))

    def complain(line: str) -> None:
        problem(core.printable(line))

    if repo is None:
        repo = GitRepo(git_runner(args.root))
    try:
        if args.command != "check":
            make = (
                core.current_baselines
                if args.command == "write"
                else core.pruned_baselines
            )
            made = make(repo, args.rev)
            for path, text in made.items():
                write(args.root, path, text)
                say(f"wrote {path}; review the diff: a baseline may only shrink")
            if not made:
                say("CI-S20: no stale entries")
            return 0
        result = core.check(repo, args.rev, args.base_ref)
    except core.PolicyError as error:
        complain(f"CI-S20: {error}")
        return 2
    for note in result.notes:
        say(f"CI-S20 note: {note}")
    for warning in result.warnings:
        say(f"CI-S20 WARNING: {warning}")
    for finding in result.findings:
        complain(finding)
    if result.findings:
        complain(
            f"CI-S20: {len(result.findings)} finding(s); see code/specs/CI-S20-*.md"
        )
        return 1
    say(
        f"CI-S20: no new violations. {result.shard_dirs} CHANGELOG.d directories, "
        f"{result.repeated} with baselined repeated ranks, "
        f"{result.monoliths} baselined monolithic changelogs."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
