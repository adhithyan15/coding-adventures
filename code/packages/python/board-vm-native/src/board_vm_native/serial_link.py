"""A board on a serial port.

Python holds no serial code.  A fresh serial port can be full of answers to an
earlier session, console text, or bytes a host driver is replaying, and getting
past that is written once, in Rust (``board_vm_session::link``, BVM04h 2.3).
This module is the Python face of it::

    transact(frame) -> open (in step, first time) -> exchange -> reply frame
                       any failure closes the port; the next call reopens it

Nothing is retried for you: a RUN that timed out may still have run.
"""

from __future__ import annotations

from .errors import TransportError

import math
from collections.abc import Callable
from typing import Any, Self

from . import board_vm_native as _native

DEFAULT_BAUD_RATE = 115_200
DEFAULT_TIMEOUT_MS = 1_000
DEFAULT_SETTLE_MS = 2_000


class SerialTransportError(TransportError):
    """The cable or the board failed; the port has been closed."""


class NativeSerialLink:
    """The Rust link, as an object.  The default of ``SerialTransport``."""

    def __init__(self) -> None:
        self._handle: int | None = None

    def open(
        self,
        path: str,
        baud_rate: int,
        timeout_ms: int,
        console_prefix: str,
        settle_ms: int,
        pseudo_terminal: bool,
    ) -> None:
        self.close()
        self._handle = _native.serial_open(
            path,
            baud_rate,
            timeout_ms,
            console_prefix,
            settle_ms,
            int(pseudo_terminal),
        )

    def transact(self, frame: bytes, timeout_ms: int) -> bytes:
        return _native.serial_transact(self._open_handle(), frame, timeout_ms)

    def ping(self, timeout_ms: int) -> None:
        _native.serial_ping(self._open_handle(), timeout_ms)

    def is_open(self) -> bool:
        return self._handle is not None and _native.serial_is_open(self._handle)

    def close(self) -> None:
        if self._handle is not None:
            handle, self._handle = self._handle, None
            _native.serial_close(handle)

    def _open_handle(self) -> int:
        if self._handle is None:
            raise RuntimeError("the serial link is closed")
        return self._handle

    def __del__(self) -> None:
        self.close()


class SerialTransport:
    """The ``transact(frame, timeout_ms=...)`` transport ``Session`` accepts.

    ``console_prefix`` names the text chunks of firmware that prints on the
    protocol's wire (``"#BVM"`` for the benchmark build); ``""`` drops none.
    ``pseudo_terminal`` is for tests with a fake board behind a pty.
    ``link`` is anything with the five methods of ``NativeSerialLink``.
    """

    def __init__(
        self,
        port: str,
        *,
        baud_rate: int = DEFAULT_BAUD_RATE,
        timeout_ms: int = DEFAULT_TIMEOUT_MS,
        console_prefix: str = "",
        settle_ms: int = DEFAULT_SETTLE_MS,
        pseudo_terminal: bool = False,
        link: Any = None,
    ) -> None:
        self.port = str(port)
        self.baud_rate = baud_rate
        self.timeout_ms = timeout_ms
        self._console_prefix = console_prefix
        self._settle_ms = settle_ms
        self._pseudo_terminal = pseudo_terminal
        self._link = NativeSerialLink() if link is None else link
        self._opened = False

    def open(self) -> Self:
        """Open the port now instead of on the first frame."""
        if not self._opened:
            self._call(
                lambda: self._link.open(
                    self.port,
                    self.baud_rate,
                    self.timeout_ms,
                    self._console_prefix,
                    self._settle_ms,
                    self._pseudo_terminal,
                )
            )
            self._opened = True
        return self

    def transact(self, frame: bytes, timeout_ms: int | None = None) -> bytes:
        """Send one request frame and return the frame that answers it."""
        self.open()
        limit = self._limit(timeout_ms)
        return self._call(lambda: self._link.transact(bytes(frame), limit))

    def ping(self, timeout_ms: int | None = None) -> None:
        """PING.  A board that is printing answers once it has printed."""
        self.open()
        limit = self._limit(timeout_ms)
        self._call(lambda: self._link.ping(limit))

    def is_open(self) -> bool:
        return self._opened and bool(self._link.is_open())

    def close(self) -> None:
        """Wait for the line to be quiet, then close.  Safe to call twice."""
        try:
            self._link.close()
        finally:
            self._opened = False

    def __enter__(self) -> Self:
        return self.open()

    def __exit__(self, *_exc: object) -> None:
        self.close()

    def _limit(self, timeout_ms: float | None) -> int:
        return math.ceil(self.timeout_ms if timeout_ms is None else timeout_ms)

    def _call(self, work: Callable[[], Any]) -> Any:
        try:
            return work()
        except RuntimeError as error:
            raise SerialTransportError(
                f"Board VM serial port {self.port}: {error}"
            ) from error
