"""The rules behind check_source_list.py, with no host access of their own.

A package's sources are written down under ``"files"`` in its
``tsconfig.json``.  This module decides whether that list tells the truth.  It
never opens a file, starts a process or prints: it is handed a
:class:`PackageFiles` to look through and a :class:`Reporter` to speak through,
and it returns an exit status.  ``check_source_list.py`` supplies the real
ones; the tests supply in-memory ones.

What passes::

    listed          under src/                  verdict
    --------------  --------------------------  -----------------------------
    src/a.ts        src/a.ts                    fine
    (not listed)    src/b.ts                    orphan  (ignored or not)
    src/c.ts        (nothing)                   missing
    anything        src/d.ts -> somewhere else  symlink (listed or not)
"""

from __future__ import annotations

import json
import posixpath
from collections import Counter
from collections.abc import Iterable
from typing import NamedTuple, Protocol

CONFIG = "tsconfig.json"
#: Keys by which a tsconfig chooses what gets compiled.
SOURCE_KEYS = ("include", "files", "exclude")
#: More base configs than anyone writes on purpose: one inside another, and
#: in total.
MAX_CHAIN = 16
MAX_CONFIGS = 32
#: The most of one untrusted value that is echoed back.
MAX_SHOWN = 300


class SourceListError(Exception):
    """The list itself cannot be used; the check fails closed."""


class Entry(NamedTuple):
    """One thing found under ``src/``: a ``/``-separated path from the package."""

    name: str
    is_symlink: bool


class PackageFiles(Protocol):
    """All that the check needs to know about one package."""

    def read_config(self, relative: str) -> str:
        """The text of a config file, by ``/``-separated path from the package.

        The provider refuses, with :class:`SourceListError`, any path that
        really lives outside the repository.
        """

    def source_entries(self) -> Iterable[Entry]:
        """Every non-folder under ``src/``, and every symlink of any kind.

        This is what is on disk.  No ignore rule applies.  A folder that
        cannot be listed raises ``OSError``; it is never skipped.
        """


class Reporter(Protocol):
    def info(self, line: str) -> None: ...

    def problem(self, line: str) -> None: ...


def shown(text: object) -> str:
    """Untrusted text, made safe to put in a CI log.

    A file name may hold any byte but ``/`` and NUL, including a newline, and
    GitHub Actions obeys a log line that begins ``::command::``.  ``ascii``
    quotes the name and turns newlines and other controls into visible
    escapes, so the name stays on the line we started.  The older
    ``##[command]`` form is obeyed even mid-line, so ``#`` is escaped too.

        'a\\n::error::x'   ->   'a\\n::error::x'   (one line, backslash-n)

    A very long value is cut off, so that one bad input cannot flood the log.
    The cut is made after escaping and so cannot undo it.
    """
    escaped = ascii(text).replace("#", "\\x23")
    return escaped if len(escaped) <= MAX_SHOWN else escaped[:MAX_SHOWN] + "..."


def load_config(files: PackageFiles, path: str) -> dict:
    """Read one config as strict JSON and insist that it is an object."""
    try:
        data = json.loads(files.read_config(path))
    except (OSError, ValueError, RecursionError) as error:
        # ValueError covers bad JSON and bad UTF-8; RecursionError, absurd
        # nesting.
        raise SourceListError(f"cannot read {shown(path)}: {shown(str(error))}") from error
    if not isinstance(data, dict):
        raise SourceListError(f"{shown(path)} must be a JSON object")
    return data


def bases(data: dict, path: str) -> list[str]:
    """The configs that ``path`` extends, as paths from the package.

    Only the plainest spelling is understood: a string (or a list of strings)
    starting ``./`` or ``../`` and ending ``.json``.  TypeScript also accepts
    package names, absolute paths and a missing suffix; each would need its
    resolution rules copied here, so each is refused instead.
    """
    if "extends" not in data:
        return []
    value = data["extends"]
    found = []
    for item in value if isinstance(value, list) else [value]:
        if not (isinstance(item, str) and item.startswith(("./", "../"))
                and item.endswith(".json") and "\\" not in item and ":" not in item):
            # A non-string is named by type: rendering a deeply nested one
            # could itself overflow the stack.
            what = shown(item) if isinstance(item, str) else f"a {type(item).__name__}"
            raise SourceListError(f"{shown(path)} may only extend a relative .json path, not {what}")
        found.append(posixpath.normpath(posixpath.join(posixpath.dirname(path), item)))
    return found


def check_bases(files: PackageFiles, path: str, data: dict, chain: tuple[str, ...],
                checked: set[str]) -> None:
    """No config anywhere up the ``extends`` chain may choose sources.

    A base's ``include`` is inherited and would compile files that the
    package's own list never names.  Its ``files`` and ``exclude`` are
    overridden or inert today; they are refused as well, so that the one place
    that says what is compiled is the package's own tsconfig.json.

    ``chain`` is the way down to ``path`` and finds cycles.  ``checked`` holds
    every config already read: ``extends`` may be a list, so a few small files
    can name each other many times over, and reading each once keeps the work
    in proportion to the number of files rather than the number of routes.
    """
    for base in bases(data, path):
        if base in chain:
            raise SourceListError(f"\"extends\" forms a cycle at {shown(base)}")
        if base in checked:
            continue
        if len(chain) >= MAX_CHAIN:
            raise SourceListError(f"\"extends\" chain is too long at {shown(base)}")
        # ``checked`` also counts the package's own config.
        if len(checked) >= MAX_CONFIGS:
            raise SourceListError(f"\"extends\" reaches more than {MAX_CONFIGS} configs")
        checked.add(base)
        inherited = load_config(files, base)
        for key in SOURCE_KEYS:
            if key in inherited:
                raise SourceListError(
                    f"base config {shown(base)} must not set '{key}'; "
                    f"only the package's {CONFIG} lists sources")
        check_bases(files, base, inherited, (*chain, base), checked)


def is_plain_source_path(name: str) -> bool:
    """``src/`` then ordinary names joined by ``/``, with one spelling each.

    tsc reads ``\\`` as a separator, but on Linux it is part of a file name: a
    file really called ``x\\..\\..\\evil.ts`` under ``src/`` would satisfy this
    check while tsc compiled ``evil.ts`` from the package folder.  ``:`` can
    start a drive or URL, and ``.``, ``..`` and empty segments are other
    spellings of other paths.
    """
    return (name.startswith("src/") and "\\" not in name and ":" not in name
            and not any(part in ("", ".", "..") for part in name.split("/")))


def declared_files(files: PackageFiles) -> list[str]:
    """The ``"files"`` list of the package's tsconfig.json."""
    data = load_config(files, CONFIG)
    # "include" or "exclude" would let a glob back in beside the list.
    globbed = [key for key in ("include", "exclude") if key in data]
    if globbed:
        raise SourceListError(f"{CONFIG} must not use {' or '.join(globbed)}; list each file under \"files\"")
    check_bases(files, CONFIG, data, (CONFIG,), {CONFIG})
    listed = data.get("files")
    if not isinstance(listed, list) or not listed or not all(isinstance(f, str) for f in listed):
        raise SourceListError(f"{CONFIG} needs a non-empty \"files\" list of source paths")
    bad = [f for f in listed if not is_plain_source_path(f)]
    if bad:
        raise SourceListError(
            f"{CONFIG} may list only plain paths under src/: {', '.join(map(shown, bad))}")
    repeated = sorted(f for f, times in Counter(listed).items() if times > 1)
    if repeated:
        raise SourceListError(f"{CONFIG} lists a file twice: {', '.join(map(shown, repeated))}")
    return listed


def problems(files: PackageFiles) -> list[str]:
    """Every disagreement between the list and ``src/``."""
    declared = set(declared_files(files))
    try:
        entries = list(files.source_entries())
    except OSError as error:
        raise SourceListError(f"cannot list src/: {shown(str(error))}") from error
    present = {entry.name for entry in entries}
    # A symlink's target is not part of the package, and may change under it.
    links = {entry.name for entry in entries if entry.is_symlink}
    return ([f"symlink (not allowed under src/): {shown(n)}" for n in sorted(links)]
            + [f"orphan (in src/ but not listed): {shown(n)}" for n in sorted(present - declared - links)]
            + [f"missing (listed but not in src/): {shown(n)}" for n in sorted(declared - present)])


def check(files: PackageFiles, reporter: Reporter) -> int:
    """Run the check and return the process's exit status."""
    try:
        found = problems(files)
    except SourceListError as error:
        reporter.problem(f"check_source_list: {error}")
        return 1
    for line in found:
        reporter.problem(f"check_source_list: {line}")
    if found:
        return 1
    reporter.info("check_source_list: the list matches src/")
    return 0
