"""``sim://``: the virtual board, with no hardware.

Python holds no simulator and no sensor driver.  The board is the Rust virtual
board that ``board-vm --endpoint sim://`` uses, and the reading comes from the
Rust BME280 driver (BVM26 sections 1 and 6).  This module is its Python face::

    connect(endpoint="sim://uno-r4-wifi")   a board of its own, no discovery

The endpoint is text, never a path: ``sim://`` (the ``esp32`` profile),
``sim://<profile>``, or ``sim://<scenario text>`` starting ``board <profile>``.
Only ``uno-r4-wifi`` mirrors a firmware; the other profiles are unqualified and
show nothing about a board.
"""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass
from typing import Any, Self

from . import board_vm_native as _native
from .errors import TransportError

SIM_ENDPOINT_SCHEME = "sim://"

def is_sim_endpoint(endpoint: object) -> bool:
    return isinstance(endpoint, str) and endpoint.startswith(SIM_ENDPOINT_SCHEME)


class SimTransportError(TransportError):
    """The virtual board did not answer, or the transport is closed."""


class SimDeviceError(RuntimeError):
    """A sensor read failed.  ``kind`` is the driver's stable error name."""

    def __init__(self, kind: str, message: str) -> None:
        super().__init__(message)
        self.kind = kind


@dataclass(frozen=True)
class SimEvents:
    """What the board did to its pins, as short words, oldest first."""

    listed: tuple[str, ...]
    dropped: int


@dataclass(frozen=True)
class SimChannel:
    """One integer of a reading: the quantity is ``value / scale`` ``unit``."""

    unit: str
    scale: int
    value: int


class SimTransport:
    """The ``transact(frame, timeout_ms=...)`` transport ``Session`` accepts.

    One object is one board: it keeps its pins and programs until ``close``.
    """

    def __init__(self, endpoint: str = SIM_ENDPOINT_SCHEME) -> None:
        self._handle: int | None = None
        if not is_sim_endpoint(endpoint):
            raise ValueError("a simulated board endpoint starts with sim://")
        try:
            self._handle = _native.sim_open(endpoint)
        except RuntimeError as error:
            # A refused endpoint is a bad argument.  A native panic is a fault
            # of ours, and stays the RuntimeError it was raised as.
            if str(error).startswith("native_panic:"):
                raise
            raise ValueError(str(error)) from error
        self.endpoint = endpoint
        self.profile, self.label, self.board_id = _native.sim_describe(self._handle)

    def transact(self, frame: bytes, timeout_ms: int | None = None) -> bytes:
        """Send one request frame and return the frame that answers it.

        The board answers at once or not at all, so ``timeout_ms`` is unused.
        """
        handle = self._open_handle()
        return self._call(lambda: _native.sim_transact(handle, bytes(frame)))

    def events(self) -> SimEvents:
        """The pin activity since the last call."""
        handle = self._open_handle()
        listed, dropped = self._call(lambda: _native.sim_events(handle))
        return SimEvents(tuple(listed), dropped)

    def read_bme280(self, bus: int = 0, address: int = 0x76) -> dict[str, SimChannel]:
        """Read a BME280 with the Rust driver: ``temperature``, ``pressure``,
        ``humidity``.

        Provisional until the device layer (BVM26 P1a).  It resets the VM,
        so a background run ends, and it replaces stored program slot 1.
        """
        handle = self._open_handle()
        kind, result = self._call(lambda: _native.sim_read_bme280(handle, bus, address))
        if kind is not None:
            raise SimDeviceError(kind, result)
        return {name: SimChannel(unit, scale, value) for name, unit, scale, value in result}

    def is_open(self) -> bool:
        return self._handle is not None

    def close(self) -> None:
        """Forget the board.  Safe to call twice."""
        if self._handle is not None:
            handle, self._handle = self._handle, None
            _native.sim_close(handle)

    def __enter__(self) -> Self:
        return self

    def __exit__(self, *_exc: object) -> None:
        self.close()

    def __del__(self) -> None:
        self.close()

    def _call(self, work: Callable[[], Any]) -> Any:
        try:
            return work()
        except RuntimeError as error:
            raise SimTransportError(f"Board VM {self.label}: {error}") from error

    def _open_handle(self) -> int:
        if self._handle is None:
            raise SimTransportError("the simulated board is closed")
        return self._handle
