#!/usr/bin/env python3
"""Rewrite the temporary ``trust X`` sugar in ``.adj`` files to ``@trust(X)``.

This is the codemod of ADJ-ANNOTATIONS section 7, stage 4. ADJ does not
interpret trust: ``trust X`` already lowers to the annotation ``trust = X``, so
the rewrite changes spelling only. The single exception is the value
``consensus``, which section 7.1 renames to ``secondary`` (``consensus`` now
names an unrelated language construct)::

    trust authoritative    ->  @trust(authoritative)
    trust consensus        ->  @trust(secondary)

Why a tokenizer and not a regular expression? The word ``trust`` also appears
where it must NOT be touched::

    % we trust this page             a comment
    source "in God we trust all"     a string (which may span lines)
    @trust(inferred)                 already rewritten: the word is a key
    $trust                           a logic variable

So the file is cut into the same tokens the ADJ lexer uses
(``code/grammars/adj_lang/adj_lang.tokens``) and only a bare ``trust`` word is
rewritten. Every other byte (comments, spacing, line endings) is copied.

The tool refuses instead of guessing. A character the lexer does not know, or a
``trust`` that is not followed, on the same line, by one word, stops the whole
run before any file is written.

Some ``consensus`` clauses mean "several independent authorities agree" and
not "secondary reference". The tool cannot tell which; a person does, file by
file, and names those files::

    trust consensus        ->  @multi_society        (in a --multi-society FILE)

``@multi_society`` is an ordinary author annotation (ADJ-ANNOTATIONS 7.1); the
file's other tiers are still rewritten to ``@trust(X)``. ``--hold FILE`` leaves
every ``trust consensus`` in that file exactly as it is, for a file nobody has
decided about yet. A file cannot be given both.

``--skip PATH`` leaves a file or directory alone. It must exist and must exclude
at least one file, or the run is refused. Symlinked files are never rewritten;
each one not covered by ``--skip`` is reported.

Usage::

    codemod_adj_trust.py [--check] [--hold FILE]... [--multi-society FILE]...
                         [--skip PATH]... PATH...

Exit status: 0 done (or nothing to do), 1 ``--check`` found pending rewrites,
2 refused.
"""

from __future__ import annotations

import argparse
import re
import sys
from dataclasses import dataclass
from pathlib import Path

# The order matters and follows the grammar: ``::`` before ``:``, two-character
# operators before one-character ones, NUMBER before MINUS.
TOKEN_RE = re.compile(
    r"""(?P<space>[ \t\r\n]+)
      | (?P<comment>%[^\n]*)
      | (?P<string>"(?:[^"\\]|\\[^\n])*")
      | (?P<var>\$[A-Za-z_][A-Za-z0-9_]*)
      | (?P<number>-?(?:\.[0-9]+|[0-9]+(?:\.[0-9]*)?)(?:[eE][+-]?[0-9]+)?)
      | (?P<word>[a-z_][a-z0-9_]*)
      | (?P<punct>::|>=|<=|==|!=|[()\[\]{},?@:><+\-*/=])
    """,
    re.VERBOSE,
)

RENAMED = {"consensus": "secondary"}
# A bare key: ADJ reads it as ``@multi_society("true")``.
MULTI_SOCIETY = "@multi_society"


class Refused(Exception):
    """The input is not something this tool can rewrite without guessing."""


@dataclass(frozen=True)
class Token:
    kind: str
    text: str
    line: int


def tokenize(text: str) -> list[Token]:
    """Split ``text`` into tokens that concatenate back to ``text`` exactly."""
    tokens: list[Token] = []
    position, line = 0, 1
    while position < len(text):
        match = TOKEN_RE.match(text, position)
        if match is None:
            raise Refused(f"line {line}: cannot read {text[position:position + 20]!r}")
        tokens.append(Token(match.lastgroup or "", match.group(), line))
        line += match.group().count("\n")
        position = match.end()
    return tokens


def _is_annotation_word(significant: list[Token], at: int) -> bool:
    """Is the ``trust`` at ``significant[at]`` a meta annotation's key or value?"""
    before = [token.text for token in significant[max(0, at - 5) : at]]
    # ``@trust`` or ``@pkg::trust``
    if before[-1:] in (["@"], ["::"]):
        return True
    # ``@key(trust)`` or ``@pkg::key(trust)``
    if before[-1:] == ["("] and len(before) >= 3:
        return before[-3] in ("@", "::")
    return False


def rewrite(
    text: str, *, hold_consensus: bool = False, multi_society: bool = False
) -> tuple[str, int, int]:
    """Return ``(new_text, clauses_rewritten, consensus_held)``.

    ``multi_society`` says that a person has decided that every
    ``trust consensus`` in this text means "several authorities agree".
    """
    if hold_consensus and multi_society:
        raise Refused("consensus clauses cannot be both held and marked multi_society")
    tokens = tokenize(text)
    # Positions, in ``tokens``, of everything that is not layout.
    places = [i for i, t in enumerate(tokens) if t.kind not in ("space", "comment")]
    significant = [tokens[i] for i in places]
    out = [token.text for token in tokens]
    rewritten = held = 0
    for at, token in enumerate(significant):
        if token.kind != "word" or token.text != "trust":
            continue
        if _is_annotation_word(significant, at):
            continue
        start = places[at]
        gap = tokens[start + 1] if start + 1 < len(tokens) else None
        value = tokens[start + 2] if start + 2 < len(tokens) else None
        if (
            gap is None
            or value is None
            or gap.kind != "space"
            or gap.text.strip(" \t")
            or value.kind != "word"
        ):
            raise Refused(
                f"line {token.line}: `trust` is not followed by one word on the same line"
            )
        if value.text == "consensus" and hold_consensus:
            held += 1
            continue
        if value.text == "consensus" and multi_society:
            out[start] = MULTI_SOCIETY
        else:
            out[start] = f"@trust({RENAMED.get(value.text, value.text)})"
        out[start + 1] = out[start + 2] = ""
        rewritten += 1
    return "".join(out), rewritten, held


def collect(paths: list[Path], skip: list[Path]) -> tuple[list[Path], list[Path]]:
    """Return ``(files, symlinks)`` for the ``.adj`` files under ``paths``.

    A file that is, or resolves to, something at or under ``skip`` is in neither
    list. A symlinked file is never rewritten; it is returned apart so that the
    caller can say so.

    A ``skip`` entry protects files, so one that protects nothing is an error:
    a misspelled name would otherwise let the files it meant be rewritten.
    """
    found: set[Path] = set()
    for path in paths:
        if path.is_dir():
            # A dangling link is not a file, but it is still worth reporting.
            found.update(
                p for p in path.rglob("*.adj") if p.is_file() or p.is_symlink()
            )
        elif path.is_file():
            found.add(path)
        else:
            raise Refused(f"{path}: no such file or directory")
    regular = {p: p.resolve() for p in found if not p.is_symlink()}
    skipped: list[Path] = []
    for entry in skip:
        if not entry.exists():
            raise Refused(f"--skip {entry}: no such file or directory")
        target = entry.resolve()
        if not any(r == target or target in r.parents for r in regular.values()):
            raise Refused(f"--skip {entry}: excludes no processed file")
        skipped.append(target)

    def kept(resolved: Path) -> bool:
        return not any(resolved == s or s in resolved.parents for s in skipped)

    return (
        sorted(p for p, resolved in regular.items() if kept(resolved)),
        sorted(p for p in found if p.is_symlink() and kept(p.resolve())),
    )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("paths", nargs="+", type=Path)
    parser.add_argument("--check", action="store_true", help="report, write nothing")
    parser.add_argument("--hold", action="append", default=[], type=Path)
    parser.add_argument("--multi-society", action="append", default=[], type=Path)
    parser.add_argument("--skip", action="append", default=[], type=Path)
    options = parser.parse_args(argv)

    try:
        files, symlinks = collect(options.paths, options.skip)
        for link in symlinks:
            print(f"skipped symlinked file: {link}", file=sys.stderr)
        held_files = {path.resolve() for path in options.hold}
        multi_files = {path.resolve() for path in options.multi_society}
        processed = {path.resolve() for path in files}
        # A misspelled name would silently turn the file's clauses into
        # ``secondary``, which is what the option is there to prevent.
        for option, named in (("--hold", held_files), ("--multi-society", multi_files)):
            unused = named - processed
            if unused:
                raise Refused(f"{option} names no processed file: {sorted(map(str, unused))}")
        both = held_files & multi_files
        if both:
            raise Refused(
                f"named by both --hold and --multi-society: {sorted(map(str, both))}"
            )
        pending: list[tuple[Path, str]] = []
        clauses = held = 0
        for path in files:
            try:
                text = path.read_bytes().decode("utf-8")
                new, count, kept = rewrite(
                    text,
                    hold_consensus=path.resolve() in held_files,
                    multi_society=path.resolve() in multi_files,
                )
            except (Refused, UnicodeDecodeError) as error:
                raise Refused(f"{path}: {error}") from error
            clauses += count
            held += kept
            if new != text:
                pending.append((path, new))
    except Refused as error:
        print(f"refused, nothing written: {error}", file=sys.stderr)
        return 2

    if not options.check:
        for path, new in pending:
            path.write_bytes(new.encode("utf-8"))
    verb = "would rewrite" if options.check else "rewrote"
    print(
        f"{verb} {clauses} clauses in {len(pending)} of {len(files)} files; "
        f"held {held} consensus clauses"
    )
    return 1 if options.check and pending else 0


if __name__ == "__main__":
    sys.exit(main())
