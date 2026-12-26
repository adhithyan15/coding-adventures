#!/usr/bin/env python3
"""No app may ship the Lattice compiler to the browser.

Lattice is a CSS superset, so it has to be compiled before a browser can use
it.  There are two moments to do that:

    at build time   .lattice --> compiler (Node) --> CSS --> browser
    at page load    .lattice + compiler --> browser --> CSS

The second sends a lexer, a parser and a transformer to every visitor, who then
run them on every visit to produce a result that never changes.  Apps must use
the first: import the ``.lattice`` file and let ``vite-plugin-lattice`` compile
it.

Two imports under ``code/programs`` break that, and this check reports both:

1. ``lattice-transpiler/src/browser``, anywhere in a program (tests included);
2. the ``lattice-transpiler`` package itself, from the ``src/`` of a browser
   app (one with an ``index.html``), tests excluded.

``lattice-docs`` is exempt: running the compiler in the page is what it exists
to demonstrate.  ``PENDING`` lists the files that still break rule 2; it may
only shrink, so an entry that no longer breaks a rule is itself a finding.

The core, :func:`findings`, is a pure function of file contents.  Only
:func:`main` touches the host: it lists tracked files and reads them.

Usage:  python3 code/scripts/browser_lattice_policy.py [--repo-root DIR]
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
from collections.abc import Iterable, Mapping
from pathlib import Path, PurePosixPath

PROGRAMS = "code/programs/"

#: Programs that may run the compiler in the browser.
EXEMPT = ("code/programs/typescript/lattice-docs/",)

#: Files that still ship the compiler.  Remove each entry as it is fixed.
PENDING = frozenset(
    {"code/programs/typescript/engram-app/src/styles/installLatticeStyles.ts"}
)

SOURCE_SUFFIXES = (".ts", ".tsx", ".js", ".jsx", ".mts", ".cts", ".mjs", ".cjs")

#: The module name in ``from "x"``, ``import "x"``, ``import("x")`` and
#: ``require("x")``.  A commented-out import still matches: failing closed is
#: cheaper than parsing comments.
SPECIFIER = re.compile(
    r"""(?:\bfrom\s*|\bimport\s*\(?\s*|\brequire\s*\(\s*)["'`]([^"'`\n]*)["'`]"""
)


def browser_app_roots(paths: Iterable[str]) -> set[str]:
    """Directories (with a trailing slash) that hold an ``index.html``."""
    return {
        path[: -len("index.html")]
        for path in paths
        if path.startswith(PROGRAMS) and path.endswith("/index.html")
    }


def is_test(path: str) -> bool:
    """Whether a source file only runs under a test runner."""
    pure = PurePosixPath(path)
    return "tests" in pure.parts or "__tests__" in pure.parts or (
        ".test." in pure.name or ".spec." in pure.name
    )


def violation(path: str, specifier: str, apps: set[str]) -> str | None:
    """Why importing ``specifier`` from ``path`` is not allowed, or ``None``."""
    if "lattice-transpiler/src/browser" in specifier:
        return "imports the browser build of the Lattice compiler"
    package = "@coding-adventures/lattice-transpiler"
    names_compiler = (
        specifier == package
        or specifier.startswith(package + "/")
        or "packages/typescript/lattice-transpiler/" in specifier
    )
    shipped = any(path.startswith(root + "src/") for root in apps)
    if names_compiler and shipped and not is_test(path):
        return "ships the Lattice compiler in a browser app"
    return None


def findings(files: Mapping[str, str], pending: frozenset[str] = PENDING) -> list[str]:
    """Check repository-relative ``path -> text`` and describe every problem.

    ``files`` holds the programs' source files and ``index.html`` pages (a
    page's text is not read, only its presence).  An empty list means clean.
    """
    apps = browser_app_roots(files)
    problems: list[str] = []
    offending: set[str] = set()
    for path, text in sorted(files.items()):
        if not path.startswith(PROGRAMS) or not path.endswith(SOURCE_SUFFIXES):
            continue
        if path.startswith(EXEMPT):
            continue
        for match in SPECIFIER.finditer(text):
            reason = violation(path, match.group(1), apps)
            if reason is None:
                continue
            offending.add(path)
            if path not in pending:
                problems.append(
                    f"{path}: {reason} ({match.group(1)}). Import the .lattice "
                    "file and compile it with vite-plugin-lattice."
                )
    problems.extend(
        f"{path}: listed in PENDING but no longer breaks the rule; remove it."
        for path in sorted(pending - offending)
    )
    return problems


def main(argv: list[str] | None = None) -> int:
    """Read the tracked program files, run :func:`findings`, report."""
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--repo-root", type=Path, default=Path("."))
    root: Path = parser.parse_args(argv).repo_root
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--", PROGRAMS],
        cwd=root,
        check=True,
        capture_output=True,
        text=True,
    ).stdout.split("\0")
    files: dict[str, str] = {}
    for path in listed:
        if path.endswith("/index.html"):
            files[path] = ""
        elif path.endswith(SOURCE_SUFFIXES) and (root / path).is_file():
            files[path] = (root / path).read_text(encoding="utf-8", errors="replace")
    if not files:
        # A sparse or wrong checkout must not read as a pass.
        print("browser-lattice: no program sources found", file=sys.stderr)
        return 2
    problems = findings(files)
    for problem in problems:
        print(f"browser-lattice: {problem}", file=sys.stderr)
    if not problems:
        print(f"browser-lattice: ok ({len(files)} files, {len(PENDING)} pending)")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
