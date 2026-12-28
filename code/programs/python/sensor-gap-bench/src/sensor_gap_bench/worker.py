"""The fixed Linux import probe writes one small ready record and exits."""

from __future__ import annotations

import struct
import sys
from collections.abc import Callable

_READY = struct.Struct(">4sQ")
READY_BYTES = _READY.size


def ready_record(peak_kib: int) -> bytes:
    """Encode the child process's Linux peak RSS in one fixed record."""
    if type(peak_kib) is not int or not 0 < peak_kib < 2**64:
        raise ValueError("invalid worker peak RSS")
    return _READY.pack(b"RDY1", peak_kib)


def read_ready(record: bytes) -> int:
    """Get RSS in Linux KiB from the complete protocol record."""
    if type(record) is not bytes or len(record) != READY_BYTES:
        raise ValueError("invalid worker ready extent")
    marker, peak_kib = _READY.unpack(record)
    if marker != b"RDY1" or peak_kib == 0:
        raise ValueError("invalid worker ready record")
    return peak_kib


def emit_ready(peak_kib: int, write: Callable[[bytes], int]) -> None:
    """Write the record with no buffering or retry at the protocol layer."""
    data = ready_record(peak_kib)
    if write(data) != len(data):
        raise OSError("incomplete worker ready write")


def main() -> int:
    """Import the fixed comparison assembly before sampling worker peak RSS."""
    if sys.platform != "linux":
        return 1

    import resource

    # This import is part of the measured cold startup and imports the native
    # CPU comparison stack. The worker does not invoke any comparison.
    from sensor_gap_bench.panel import _BACKEND

    if _BACKEND != "neural-framework/DenseNetwork/matrix/native":
        return 1
    sink = sys.stdout.buffer
    emit_ready(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss, sink.write)
    sink.flush()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
