#!/usr/bin/env python3
"""Verify a VER31f name map from reviewed Git trees before checking npm edges."""

from __future__ import annotations

import argparse
import hashlib
import re
import stat
import subprocess
import sys
from functools import partial
from pathlib import Path

from ver31f_names import (
    FirstPartyMapError,
    LockedNpmEdge,
    verify_names,
    verify_npm_lock,
)

NAME_MAP = "code/assumptions/first-party-names.json"
MAX_JSON_BYTES = 8 * 1024 * 1024
SHA = re.compile(r"[0-9a-f]{40}")


def _git(repo: Path, *args: str) -> bytes:
    result = subprocess.run(
        ["git", "--no-replace-objects", *args],
        cwd=repo,
        capture_output=True,
        check=False,
    )
    if result.returncode != 0:
        raise FirstPartyMapError("Git could not read a required source snapshot")
    return result.stdout


def _blob(repo: Path, commit: str, path: str) -> bytes:
    """Read a tracked file by object identity. Git tree entries never follow symlinks."""
    record = _git(repo, "ls-tree", "-z", commit, "--", path)
    header, separator, name = record.partition(b"\t")
    fields = header.split()
    if (
        not separator
        or name != path.encode() + b"\x00"
        or len(fields) != 3
        or fields[0] not in (b"100644", b"100755")
        or fields[1] != b"blob"
    ):
        raise FirstPartyMapError(
            f"{path} is missing or is not a regular file in the verified tree"
        )
    oid = fields[2].decode("ascii")
    size = int(_git(repo, "cat-file", "-s", oid))
    if size > MAX_JSON_BYTES:
        raise FirstPartyMapError(f"{path} exceeds the JSON input limit")
    raw = _git(repo, "cat-file", "blob", oid)
    if len(raw) != size:
        raise FirstPartyMapError(f"{path} differs from the verified blob size")
    return raw


def _verify_checkout_sources(repo: Path, candidate: str, paths: set[str]) -> None:
    """Bind the checked source roots to the commit used to verify the lock."""
    if _git(repo, "rev-parse", "--verify", "HEAD").strip().decode("ascii") != candidate:
        raise FirstPartyMapError(
            "checkout HEAD differs from the verified source commit"
        )
    entries = _git(
        repo, "ls-tree", "-rz", "--full-tree", candidate, "--", *sorted(paths)
    )
    for entry in entries.split(b"\x00")[:-1]:
        header, relative = entry.split(b"\t", 1)
        mode, kind, oid = header.split()
        working = repo / relative.decode("utf-8")
        info = working.lstat()
        if (
            kind != b"blob"
            or mode not in (b"100644", b"100755")
            or not stat.S_ISREG(info.st_mode)
            or working.resolve(strict=True) != working
        ):
            raise FirstPartyMapError(
                "mapped source must contain only real tracked files"
            )
        # Git hashes a blob header and its raw contents. Comparing bytes this
        # way does not rely on index flags, timestamps, or checkout filters.
        digest = hashlib.sha1(f"blob {info.st_size}\0".encode("ascii"))
        with working.open("rb") as handle:
            for chunk in iter(lambda: handle.read(64 * 1024), b""):
                digest.update(chunk)
        if digest.hexdigest().encode("ascii") != oid:
            raise FirstPartyMapError(
                "working file differs from the verified source blob"
            )


def _verify_installed_npm_links(
    repo: Path, candidate: str, package_path: str, edges: tuple[LockedNpmEdge, ...]
) -> None:
    """Check tracked sources and installed links after a controlled npm ci.

    The protected caller supplies a fresh checkout and controls which
    install and build steps may create untracked files in it.
    """
    repo = repo.resolve(strict=True)
    _verify_checkout_sources(
        repo, candidate, {package_path, *(edge.source_path for edge in edges)}
    )
    for edge in edges:
        installed = repo / package_path / edge.module_path
        try:
            if installed.parent.resolve(strict=True) != installed.parent:
                raise FirstPartyMapError(
                    f"{edge.name} must be installed under a real directory"
                )
            resolved = installed.resolve(strict=True)
        except (OSError, RuntimeError) as error:
            raise FirstPartyMapError(
                f"installed {edge.name} is missing or unreadable"
            ) from error
        if resolved != repo / edge.source_path:
            raise FirstPartyMapError(
                f"installed {edge.name} resolves to a different source"
            )


def _commit(raw: str) -> str:
    if SHA.fullmatch(raw) is None:
        raise argparse.ArgumentTypeError("use a full Git commit SHA")
    return raw


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo-root", type=Path, default=Path.cwd())
    parser.add_argument("--candidate", type=_commit, required=True)
    parser.add_argument("--protected-main", type=_commit, required=True)
    parser.add_argument("--released", type=_commit, action="append", default=[])
    parser.add_argument(
        "--package",
        help="also verify this mapped npm package's direct source lock records",
    )
    parser.add_argument(
        "--observe-install",
        action="store_true",
        help="also verify the module links installed in the selected package's checkout",
    )
    args = parser.parse_args(argv)
    if args.observe_install and args.package is None:
        parser.error("--observe-install requires --package")
    try:
        for sha in (args.candidate, args.protected_main, *args.released):
            commit = _git(args.repo_root, "rev-parse", "--verify", f"{sha}^{{commit}}")
            if commit.strip().decode("ascii") != sha:
                raise FirstPartyMapError("source snapshot must name a commit directly")
        candidate = partial(_blob, args.repo_root, args.candidate)
        verified = verify_names(
            candidate(NAME_MAP),
            _blob(args.repo_root, args.protected_main, NAME_MAP),
            (_blob(args.repo_root, sha, NAME_MAP) for sha in args.released),
            candidate,
        )
        if args.package:
            edges = verify_npm_lock(args.package, verified, candidate)
            if args.observe_install:
                _verify_installed_npm_links(
                    args.repo_root, args.candidate, verified[args.package].path, edges
                )
                print(
                    f"npm install: observed {len(edges)} mapped direct dependency links"
                )
            print(
                f"npm source lock: verified {len(edges)} mapped direct dependency records"
            )
    except (FirstPartyMapError, OSError) as error:
        print(f"first-party names: {error}", file=sys.stderr)
        return 1
    print(f"first-party names: verified {len(verified)} npm package mappings")
    return 0


if __name__ == "__main__":
    sys.exit(main())
