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

It also fails on any symlink under ``src/``, and on an ``extends`` chain that
could choose sources behind the list's back.

Why the disk, and not git
=========================

``src/`` is read straight from the filesystem.  The question is what a build or
a publish would pick up, and the compiler and packager do not consult
``.gitignore``.  Asking git meant that any ignore rule (``.gitignore``,
``.git/info/exclude``, a personal ``core.excludesFile``) could hide an orphan.
A second ``git ls-files --ignored`` pass would close that, but leave two views
of one folder and a dependency on git.  The price: a stray editor or desktop
file in ``src/`` fails too.  Delete it.

The rules themselves are in ``source_list_core.py``, which has no host access.
This file is the only part that touches the host: it grants read access to the
package's ``src/`` listing and to config files inside the repository.  It is a
hand-written bridge, to be generated from Warrant capability contracts.

This is the interim form.  When a package joins Kiln, its change-log
declarations take the list over (KILN22 slice 2 onward), with a tombstone for
each removed file.

Usage (from the package directory, in its BUILD)::

    python3 ../../../scripts/check_source_list.py .
"""

from __future__ import annotations

import os
import sys
from collections.abc import Iterator
from pathlib import Path

from source_list_core import CONFIG, Entry, SourceListError, check, shown


def is_link(path: Path) -> bool:
    """A symlink, or on Windows a junction (which ``os.walk`` would follow)."""
    isjunction = getattr(os.path, "isjunction", None)  # Python 3.12+
    return os.path.islink(path) or bool(isjunction and isjunction(path))


def raise_error(error: OSError) -> None:
    raise error


class DiskPackage:
    """``PackageFiles`` for one package directory on this machine."""

    def __init__(self, package: Path) -> None:
        self.package = package

    def repository(self) -> Path | None:
        """The nearest folder, from the package upward, holding ``.git``."""
        here = Path(os.path.realpath(self.package))
        return next((p for p in (here, *here.parents) if os.path.lexists(p / ".git")), None)

    def read_config(self, relative: str) -> str:
        path = self.package / relative
        # The package's own config must be a real file, like its sources.
        if relative == CONFIG and is_link(path):
            raise SourceListError(f"{shown(relative)} must not be a symlink")
        # Compare real locations, so neither "../.." nor a symlink leaves.
        root = self.repository()
        if root is None or not Path(os.path.realpath(path)).is_relative_to(root):
            raise SourceListError(f"{shown(relative)} is outside the repository")
        # Opening a FIFO would hang the build.
        if path.exists() and not path.is_file():
            raise SourceListError(f"{shown(relative)} is not a regular file")
        return path.read_text(encoding="utf-8")

    def source_entries(self) -> Iterator[Entry]:
        src = self.package / "src"
        if is_link(src) or (src.exists() and not src.is_dir()):
            yield Entry("src", is_link(src))
            return
        if not src.exists():
            return  # every listed file will be reported missing
        for folder, folders, names in os.walk(src, onerror=raise_error):
            here = Path(folder)
            for name in [d for d in folders if is_link(here / d)]:
                folders.remove(name)  # report it, never walk through it
                names.append(name)
            for name in names:
                path = here / name
                yield Entry(path.relative_to(self.package).as_posix(), is_link(path))


class Console:
    """``Reporter`` on the standard streams."""

    def info(self, line: str) -> None:
        print(line)

    def problem(self, line: str) -> None:
        print(line, file=sys.stderr)


def main(argv: list[str]) -> int:
    if len(argv) != 1:
        print("usage: check_source_list.py <package directory>", file=sys.stderr)
        return 2
    return check(DiskPackage(Path(argv[0])), Console())


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
