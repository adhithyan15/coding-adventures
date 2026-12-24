#!/usr/bin/env python3
"""Fail unless a package's explicit source list matches what is in ``src/``.

Why this exists
===============

A build's inputs are written down, not discovered.  A TypeScript package's
``tsconfig.json`` lists every source file by name under ``"files"``; no glob
and no import graph decides what is compiled or shipped.  This script keeps
that hand-written list honest, in both directions:

* a file in ``src/`` that the list does not name is an **orphan**: nobody
  declared it, yet it would be packaged;
* a name in the list with no file behind it is **missing**.

``git ls-files`` says what is in ``src/``.  Files git does not track yet (and
does not ignore) count too, so an orphan is caught before it is committed.

This is the interim form.  When a package joins Kiln, its change-log
declarations take the list over (KILN22 slice 2 onward), with a tombstone for
each removed file.

Usage (from the package directory, in its BUILD)::

    python3 ../../../scripts/check_source_list.py .
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path


class SourceListError(Exception):
    """The list itself cannot be used; the check fails closed."""


def declared_files(package: Path) -> list[str]:
    """The ``"files"`` list of the package's tsconfig.json."""
    config = package / "tsconfig.json"
    try:
        data = json.loads(config.read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        raise SourceListError(f"cannot read {config}: {error}") from error
    # "include" or "exclude" would let a glob back in beside the list.
    globbed = [key for key in ("include", "exclude") if key in data]
    if globbed:
        raise SourceListError(f"{config} must not use {' or '.join(globbed)}; list each file under \"files\"")
    files = data.get("files")
    if not isinstance(files, list) or not files or not all(isinstance(f, str) for f in files):
        raise SourceListError(f"{config} needs a non-empty \"files\" list of source paths")
    bad = [f for f in files if not f.startswith("src/") or ".." in f.split("/")]
    if bad:
        raise SourceListError(f"{config} lists paths outside src/: {', '.join(bad)}")
    repeated = sorted({f for f in files if files.count(f) > 1})
    if repeated:
        raise SourceListError(f"{config} lists a file twice: {', '.join(repeated)}")
    return files


def present_files(package: Path) -> set[str]:
    """Files under ``src/`` that git tracks, or would if they were added."""
    done = subprocess.run(
        ["git", "-C", str(package), "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", "src"],
        capture_output=True, check=False,
    )
    if done.returncode != 0:
        raise SourceListError(f"git ls-files failed: {done.stderr.decode(errors='replace').strip()}")
    names = done.stdout.decode("utf-8", "surrogateescape").split("\0")
    # A file deleted from disk but still in the index is not there.
    return {n for n in names if n and os.path.lexists(package / n)}


def problems(package: Path) -> list[str]:
    """Every disagreement between the list and ``src/``."""
    declared = set(declared_files(package))
    present = present_files(package)
    return ([f"orphan (in src/ but not listed): {n}" for n in sorted(present - declared)]
            + [f"missing (listed but not in src/): {n}" for n in sorted(declared - present)])


def main(argv: list[str]) -> int:
    if len(argv) != 1:
        print("usage: check_source_list.py <package directory>", file=sys.stderr)
        return 2
    try:
        found = problems(Path(argv[0]))
    except SourceListError as error:
        print(f"check_source_list: {error}", file=sys.stderr)
        return 1
    for line in found:
        print(f"check_source_list: {line}", file=sys.stderr)
    if found:
        return 1
    print("check_source_list: the list matches src/")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
