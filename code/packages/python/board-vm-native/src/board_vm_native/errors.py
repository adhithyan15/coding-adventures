"""What goes wrong, in the same three kinds as the Ruby SDK.

```text
  TransportError   the cable, the radio or the socket failed
    ProtocolError  what came back cannot be taken as the reply: nothing at
                   all, or another request's, or another kind of message
  BoardError       the link worked and the board said no
```

A call that raises none of these was answered by the board, and was done.
"""

from __future__ import annotations

from typing import Any


# The longest piece of a board's own words an exception message carries.
_MAX_BOARD_TEXT = 200


def _printable(text: str) -> str:
    """A board's words, safe to show on a terminal or write to a log.

    A message can hold anything, and a terminal obeys some of it: ESC starts a
    command, CR or LF forges a line, and a bidirectional control (U+202E)
    reorders the text around it.  Each character Python does not call
    printable, which includes all of those, is spelled as its escape.
    """
    shown = "".join(
        char if char.isprintable() else char.encode("unicode_escape").decode("ascii")
        for char in text[:_MAX_BOARD_TEXT]
    )
    return shown + "..." if len(text) > _MAX_BOARD_TEXT else shown


class TransportError(OSError):
    """The bytes did not get there, or the answer did not get back."""


class ProtocolError(TransportError):
    """No reply where one was owed, or a reply that is not to this request."""


class BoardError(RuntimeError):
    """The board refused a request, or the program it ran faulted.

    ``command`` is the step that failed, ``code`` and ``board_message`` are the
    board's own error number and words (``None`` for a fault), and ``result``
    is the whole reply.
    """

    def __init__(self, result: Any) -> None:
        payload = result.payload or {}
        self.result = result
        self.command: str = result.command
        self.code: int | None = payload.get("code")
        self.board_message: str | None = payload.get("message")
        if result.kind == "run_report":
            detail = f"program {payload.get('status')}"
        else:
            # ``board_message`` stays as sent; only what is shown is escaped.
            detail = " ".join(
                _printable(str(part))
                for part in (self.code, self.board_message)
                if part is not None
            )
        super().__init__(
            f"Board VM board rejected {result.command}: {detail or 'an error reply'}"
        )
