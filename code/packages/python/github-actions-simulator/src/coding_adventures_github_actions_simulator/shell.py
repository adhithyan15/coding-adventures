r"""Split a ``run:`` script into the lines bash would act on, or give up.

Nothing here executes or interprets a script.  The recognisers compare scripts
line by line, and that is only safe if "line" means what it means to bash.
Python's ideas differ in ways that hide commands:

====================  =====================  =================================
text                  Python                 bash
====================  =====================  =================================
form feed, U+2028...  ``splitlines`` splits  an ordinary character of the word
no-break space        ``strip`` removes it   an ordinary character of the word
``# note \`` + line   (naive joining) one    the comment ends; the next line
                      comment                **runs**
``a \`` + line        two lines              one command
====================  =====================  =================================

So a line ends at ``\n`` only, only spaces and tabs are blank, and whatever
this module is not sure about makes it answer ``None``: the model then reports
the script as unresolved.
"""

from __future__ import annotations

import re
import unicodedata
from functools import lru_cache

_BLANK = " \t"


def readable(script: str) -> bool:
    """No control characters but tab and newline, no unusual separators."""
    for character in set(script):
        if character in " \t\n":
            continue
        # C* is control, format, private and unassigned; Z* is separators.
        if unicodedata.category(character)[0] in "CZ":
            return False
    return True


def _continues(line: str) -> bool:
    """An odd number of final backslashes escapes the newline."""
    return (len(line) - len(line.rstrip("\\"))) % 2 == 1


@lru_cache(maxsize=256)  # the simulator asks about the same few steps often
def logical_lines(script: str) -> tuple[str, ...] | None:
    """The commands, continuations joined, without blank and comment lines.

    Comment lines are dropped *before* anything is joined, so a backslash at
    the end of a comment joins nothing.  ``None`` means the script has a shape
    whose reading is not certain:

    * characters that :func:`readable` refuses;
    * a blank or comment line after a line that ends in a backslash;
    * a ``#`` on a continued line (it may start a comment there);
    * a final backslash followed by blanks (an escaped blank, not a
      continuation).
    """
    if not readable(script):
        return None
    done: list[str] = []
    parts: list[str] = []  # joined once, so a long chain stays linear
    for line in script.split("\n"):
        bare = line.strip(_BLANK)
        if not bare or bare.startswith("#"):
            if parts:
                return None
            continue
        if _continues(line):
            if "#" in line:
                return None
            parts.append(line[:-1])
            continue
        if _continues(bare):
            return None
        parts.append(line)
        done.append(_join(parts).strip(_BLANK))
        parts = []
    return None if parts else tuple(done)


# One token at a time.  Quoting beyond a plain double-quoted string, expansion,
# redirection, grouping and every operator but `;` and `&&` match nothing.
_PART = r'"[^"`$\\]*"'
_PLAIN = r""" \t;&|<>()$`"'\\"""
_TOKEN = re.compile(
    rf"""(?P<blank>[ \t]+)
    |(?P<operator>;|&&)
    |(?P<comment>\#.*)
    |(?P<word>(?:[^{_PLAIN}\#]|{_PART})(?:[^{_PLAIN}]|{_PART})*)""",
    re.VERBOSE,
)


def simple_commands(script: str) -> list[list[str]] | None:
    """The script as commands of words, for scripts made of nothing else.

    Words keep their quotes.  A ``#`` starts a comment only where a word could
    start, as in bash: ``a#`` is a word, ``a #`` is a word and a comment.
    ``None`` for anything more than words joined by newlines, ``;`` and ``&&``.
    """
    lines = logical_lines(script)
    if lines is None:
        return None
    commands: list[list[str]] = []
    for line in lines:
        words: list[str] = []
        position, operator = 0, ""
        while position < len(line):
            token = _TOKEN.match(line, position)
            if token is None:
                return None
            position = token.end()
            if token["comment"]:
                break
            if token["word"]:
                words.append(token["word"])
                operator = ""
            elif token["operator"]:
                if not words:
                    return None  # bash: a syntax error
                commands.append(words)
                words, operator = [], token["operator"]
        if words:
            commands.append(words)
        elif operator != ";":
            return None  # nothing but a comment, or `&&` left hanging
    return commands


def _join(parts: list[str]) -> str:
    """Remove backslash-newline; blanks around the joint become one space."""
    pieces = [parts[0]]
    for before, after in zip(parts, parts[1:], strict=False):
        if before.endswith((" ", "\t")) or after.startswith((" ", "\t")):
            pieces[-1] = pieces[-1].rstrip(_BLANK)
            pieces.append(" " + after.lstrip(_BLANK))
        else:
            pieces.append(after)
    return "".join(pieces)
