"""Text a board sent, made safe to print.

A board is not trusted: its boot line and its logs can carry ESC, BEL, DEL or
the C1 controls, which a terminal acts on (OSC 52, for one, writes the
clipboard). Every parser of board text passes it through here first, so no
later message or table can hand those bytes to a terminal.

Each character Python does not call printable is replaced by its escape, so
ESC becomes the four characters \\x1b. A damaged value therefore stays
different from every expected one and is still refused. The newline is kept,
because whole logs and error tails are passed through too; a field value never
holds one, being split on white space.
"""

from __future__ import annotations


def printable(text: str) -> str:
    """`text` with every unprintable character but the newline escaped."""
    return "".join(
        c if c.isprintable() or c == "\n" else c.encode("unicode_escape").decode("ascii")
        for c in text
    )
