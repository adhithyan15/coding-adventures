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

The compiler is four packages (``lattice-transpiler``, ``lattice-ast-to-css``,
``lattice-parser``, ``lattice-lexer``).  Under ``code/programs`` this check
reports:

1. an import of ``lattice-transpiler/src/browser`` in any program, tests
   included;
2. in a browser app (a directory with an ``index.html``), any file that ships
   and names one of the four packages: in an import, a ``require``, a
   ``new URL``, an ``import.meta.glob`` pattern, or a page's ``src``/``href``.

A file *ships* unless it is a test, a tool or a config file that no shipped
file imports.  ``lattice-docs`` is exempt: running the compiler in the page is
what it exists to demonstrate.

``pending.json`` lists files that still break these import rules.  It may only
shrink: an entry that no longer breaks a rule is a finding, and with
``--base-ref`` so is an entry the base did not have.  It excuses nothing else;
in particular an app's built ``dist/`` is checked without it.

What this cannot see
--------------------
It reads source text and resolves nothing.  It misses an import through a
bundler alias with another name, a re-export from a package under
``code/packages``, a specifier assembled by string concatenation or written
with escapes, a glob that reaches the packages without naming them, and a test
file that only a glob pulls into the bundle.  The backstop is the check of what
was actually built: each app's BUILD runs
``vite-plugin-lattice/check-dist-cli.mjs dist`` after ``vite build``.

The core, :func:`findings`, is a pure function of file contents.  Only
:func:`read_capped`, :func:`git` and :func:`main` touch the host.

Usage:  python3 code/scripts/browser_lattice_policy.py [--repo-root DIR]
                                                       [--base-ref REF]
"""

from __future__ import annotations

import argparse
import json
import os
import posixpath
import re
import stat
import subprocess
import sys
from collections.abc import Iterable, Mapping
from pathlib import Path, PurePosixPath

PROGRAMS = "code/programs/"
PENDING_FILE = "code/specs/data/browser-lattice/pending.json"

#: Programs that may run the compiler in the browser.
EXEMPT = ("code/programs/typescript/lattice-docs/",)

#: The packages that make up the compiler.
SEGMENTS = frozenset(
    {"lattice-transpiler", "lattice-ast-to-css", "lattice-parser", "lattice-lexer"}
)

SOURCE_SUFFIXES = (".ts", ".tsx", ".js", ".jsx", ".mts", ".cts", ".mjs", ".cjs")

#: Folders whose files run beside an app, not in it (unless the app imports them).
TOOLING_DIRS = frozenset(
    {"tests", "__tests__", "test", "e2e", "scripts", "tools", "electron"}
)

#: Largest source file that is read.  A bigger one is reported, not trusted.
MAX_BYTES = 1024 * 1024

# Whitespace and comments, which may sit anywhere between the keyword and the
# module name: ``import(/* note */ "x")``.
GAP = r"(?:\s|/\*(?:[^*]|\*(?!/))*\*/|//[^\n]*\n)*"

#: The module name in ``from "x"``, ``import "x"``, ``import("x")``,
#: ``require("x")`` and ``new URL("x", ...)``.  A commented-out import still
#: matches: failing closed is cheaper than parsing comments.
SPECIFIER = re.compile(
    r"\b(?:from|import|require|URL)\b"
    + GAP
    + r"(?:\("
    + GAP
    + r""")?["'`]([^"'`\n]*)["'`]"""
)

# The second GAP sits inside the optional type argument: two GAPs side by side
# could split a run of spaces in every possible way, which is quadratic.
GLOB_CALL = re.compile(
    r"\bimport\.meta\.glob(?:Eager)?\b" + GAP + r"(?:<[^()]*>" + GAP + r")?\("
)
STRING = re.compile(r"""["'`]([^"'`\n]*)["'`]""")

#: ``src="x"`` and ``href="x"`` in a page, quoted or not.
PAGE_LINK = re.compile(r"""\b(?:src|href)\s*=\s*["']?([^"'\s>]+)""", re.IGNORECASE)


class PolicyError(Exception):
    """The check could not be carried out, which is never a pass."""


def segments(specifier: str) -> list[str]:
    """The path segments of a module name, without ``?query`` or ``#hash``."""
    return re.split(r"[?#]", specifier, maxsplit=1)[0].split("/")


def names_compiler(specifier: str) -> bool:
    """Whether a module name or path goes through one of the four packages."""
    return not SEGMENTS.isdisjoint(segments(specifier))


def is_browser_build(specifier: str) -> bool:
    """``.../lattice-transpiler/src/browser``, with or without an extension."""
    parts = segments(specifier)
    return any(
        parts[i : i + 2] == ["lattice-transpiler", "src"]
        and parts[i + 2].split(".")[0] == "browser"
        for i in range(len(parts) - 2)
    )


def glob_reaches_compiler(pattern: str) -> bool:
    """A glob naming a package, or a wildcard ``lattice-`` segment.

    ``./styles/*.lattice`` (stylesheets) is not one.
    """
    return names_compiler(pattern) or any(
        "lattice-" in part and any(c in part for c in "*?{[")
        for part in pattern.split("/")
    )


def glob_patterns(text: str) -> Iterable[str]:
    """Every string inside the parentheses of an ``import.meta.glob`` call."""
    for call in GLOB_CALL.finditer(text):
        depth, end = 1, call.end()
        while end < len(text) and depth:
            depth += {"(": 1, ")": -1}.get(text[end], 0)
            end += 1
        yield from STRING.findall(text[call.end() : end])


def specifiers(path: str, text: str) -> list[str]:
    """The module names a source file or page mentions."""
    names = SPECIFIER.findall(text)
    if path.endswith(".html"):
        names += PAGE_LINK.findall(text)
    return names


def browser_app_roots(paths: Iterable[str]) -> set[str]:
    """Directories (with a trailing slash) that hold an ``index.html``."""
    return {
        path[: -len("index.html")]
        for path in paths
        if path.startswith(PROGRAMS) and path.endswith("/index.html")
    }


def is_tooling(path: str, root: str) -> bool:
    """A test, a tool or a config file, judged by its place inside the app."""
    pure = PurePosixPath(path[len(root) :])
    return (
        not TOOLING_DIRS.isdisjoint(pure.parts[:-1])
        or re.search(r"\.(test|spec|config)\.[cm]?[jt]sx?$", pure.name) is not None
        or pure.name.endswith(".d.ts")
    )


def resolve(path: str, root: str, specifier: str) -> list[str]:
    """The files a relative (or app-rooted, ``/x``) import could mean."""
    clean = re.split(r"[?#]", specifier, maxsplit=1)[0]
    if clean.startswith("/"):
        base = posixpath.normpath(root + clean.lstrip("/"))
    elif clean.startswith("."):
        base = posixpath.normpath(posixpath.join(posixpath.dirname(path), clean))
    else:
        return []
    stems = [base, re.sub(r"\.[cm]?jsx?$", "", base), base + "/index"]
    return [base] + [stem + suffix for stem in stems for suffix in SOURCE_SUFFIXES]


def shipped_files(files: Mapping[str, str], apps: set[str]) -> set[str]:
    """Every file of a browser app that can reach its bundle.

    Start with everything that is not tooling, then keep adding the tooling
    files that something already in the set imports.
    """
    owner = {
        path: max((r for r in apps if path.startswith(r)), key=len)
        for path in files
        if any(path.startswith(r) for r in apps)
    }
    shipped = {path for path, root in owner.items() if not is_tooling(path, root)}
    todo = list(shipped)
    while todo:
        path = todo.pop()
        for name in specifiers(path, files[path]):
            for target in resolve(path, owner[path], name):
                if target in owner and target not in shipped:
                    shipped.add(target)
                    todo.append(target)
    return shipped


def violations(path: str, text: str, ships: bool) -> Iterable[tuple[str, str]]:
    """``(reason, specifier)`` for everything in one file that is not allowed."""
    for name in specifiers(path, text):
        if is_browser_build(name):
            yield "imports the browser build of the Lattice compiler", name
        elif ships and names_compiler(name):
            yield "ships the Lattice compiler in a browser app", name
    if ships:
        for pattern in glob_patterns(text):
            if glob_reaches_compiler(pattern):
                yield "globs the Lattice compiler into a browser app", pattern


def findings(
    files: Mapping[str, str],
    pending: frozenset[str],
    base_pending: frozenset[str] | None = None,
) -> list[str]:
    """Check repository-relative ``path -> text`` and describe every problem.

    ``files`` holds the programs' sources and pages.  ``base_pending`` is the
    pending list on the base ref, or ``None`` when there is nothing to compare
    with.  An empty result means clean.
    """
    shipped = shipped_files(files, browser_app_roots(files))
    problems: list[str] = []
    offending: set[str] = set()
    for path, text in sorted(files.items()):
        if not path.startswith(PROGRAMS) or path.startswith(EXEMPT):
            continue
        for reason, name in violations(path, text, path in shipped):
            offending.add(path)
            if path not in pending:
                problems.append(
                    f"{path}: {reason} ({name}). Import the .lattice "
                    "file and compile it with vite-plugin-lattice."
                )
    problems.extend(
        f"{path}: listed in {PENDING_FILE} but no longer breaks a rule; remove it."
        for path in sorted(pending - offending)
    )
    if base_pending is not None:
        problems.extend(
            f"{path}: added to {PENDING_FILE}; the list may only shrink."
            for path in sorted(pending - base_pending)
        )
    return problems


def parse_pending(text: str, origin: str) -> frozenset[str]:
    """The paths listed in a pending file, or a :class:`PolicyError`."""
    try:
        data = json.loads(text)
    except json.JSONDecodeError as error:
        raise PolicyError(f"{origin}: not JSON ({error})") from error
    if not isinstance(data, dict) or type(data.get("schema")) is not int or data["schema"] != 1:
        raise PolicyError(f'{origin}: expected an object with "schema": 1')
    entries = data.get("entries")
    if not isinstance(entries, list):
        raise PolicyError(f'{origin}: "entries" must be a list')
    paths: set[str] = set()
    for entry in entries:
        for field in ("path", "reason", "reference"):
            value = entry.get(field) if isinstance(entry, dict) else None
            if not isinstance(value, str) or not value.strip():
                raise PolicyError(f"{origin}: every entry needs a non-empty {field!r}")
        if entry["path"] in paths:
            raise PolicyError(f"{origin}: {entry['path']!r} is listed twice")
        paths.add(entry["path"])
    return frozenset(paths)


def git(root: Path, *args: str) -> str:
    """Run git in ``root`` and return its output; any failure is an error."""
    done = subprocess.run(
        ["git", *args], cwd=root, capture_output=True, text=True, check=False
    )
    if done.returncode != 0:
        raise PolicyError(f"git {args[0]} failed: {done.stderr.strip()}")
    return done.stdout


def load_base_pending(root: Path, ref: str) -> frozenset[str] | None:
    """The pending list at ``ref``, or ``None`` if the file is not there yet.

    An unknown ref is an error, so a typo cannot switch the growth check off.
    """
    # Refuse a ref that git could read as an option (CWE-88).
    if not ref or ref.startswith("-") or any(c.isspace() for c in ref):
        raise PolicyError(f"invalid base ref {ref!r}")
    sha = git(root, "rev-parse", "--verify", f"{ref}^{{commit}}").strip()
    if not git(root, "ls-tree", "--name-only", sha, "--", PENDING_FILE).strip():
        return None
    return parse_pending(git(root, "show", f"{sha}:{PENDING_FILE}"), f"{ref}:{PENDING_FILE}")


def read_capped(path: Path) -> tuple[str | None, str | None]:
    """``(text, None)``, or ``(None, why it was skipped)``.

    Never follows a symlink, and never reads more than :data:`MAX_BYTES`.
    """
    try:
        mode = os.lstat(path).st_mode
        if stat.S_ISLNK(mode):
            return None, "is a symlink"
        if not stat.S_ISREG(mode):
            return None, "is not a regular file"
        # O_NOFOLLOW closes the gap between the check above and the open.
        fd = os.open(path, os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0))
        with os.fdopen(fd, "rb") as handle:
            data = handle.read(MAX_BYTES + 1)
    except OSError as error:
        return None, f"cannot be read ({error.strerror})"
    if len(data) > MAX_BYTES:
        return None, f"is larger than {MAX_BYTES} bytes"
    return data.decode("utf-8", errors="replace"), None


def load(root: Path, listed: Iterable[str]) -> tuple[dict[str, str], list[str]]:
    """Read the tracked sources and pages; describe each one that was skipped."""
    paths = [path for path in listed if path]
    apps = browser_app_roots(paths)
    files: dict[str, str] = {}
    skipped: list[str] = []
    for path in paths:
        wanted = path.endswith(SOURCE_SUFFIXES) or path.endswith(".html")
        # A link with any name can stand for a folder of sources in an app.
        in_app = any(path.startswith(r) for r in apps)
        if not wanted and not (in_app and (root / path).is_symlink()):
            continue
        text, why = read_capped(root / path)
        if text is None:
            skipped.append(f"{path}: {why}; skipped, so it was not checked.")
        else:
            files[path] = text
    return files, skipped


def main(argv: list[str] | None = None) -> int:
    """Read the tracked program files, run :func:`findings`, report."""
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--repo-root", type=Path, default=Path("."))
    parser.add_argument("--base-ref", help="fail if the pending list grew relative to REF")
    args = parser.parse_args(argv)
    root: Path = args.repo_root
    try:
        text, why = read_capped(root / PENDING_FILE)
        if text is None:
            raise PolicyError(f"{PENDING_FILE} {why}")
        pending = parse_pending(text, PENDING_FILE)
        base = load_base_pending(root, args.base_ref) if args.base_ref else None
        files, skipped = load(root, git(root, "ls-files", "-z", "--", PROGRAMS).split("\0"))
        if not files:
            # A sparse or wrong checkout must not read as a pass.
            raise PolicyError("no program sources found")
    except PolicyError as error:
        print(f"browser-lattice: {error}", file=sys.stderr)
        return 2
    problems = skipped + findings(files, pending, base)
    for problem in problems:
        print(f"browser-lattice: {problem}", file=sys.stderr)
    if not problems:
        print(f"browser-lattice: ok ({len(files)} files, {len(pending)} pending)")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
