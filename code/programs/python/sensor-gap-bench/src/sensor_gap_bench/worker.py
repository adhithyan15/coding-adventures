"""Fixed Linux worker for import and bounded validation-gap measurements."""

from __future__ import annotations

import struct
import sys
from collections.abc import Callable, Sequence
from typing import BinaryIO

_READY = struct.Struct(">4sQ")
READY_BYTES = _READY.size
WORKLOAD_RESULT_BYTES = 16 * 1024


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


def encode_workload(document: dict) -> bytes:
    """Use the canonical command encoder with a smaller internal wire bound."""
    from sensor_gap_bench.cli import _encode

    encoded = _encode(document)
    if len(encoded) > WORKLOAD_RESULT_BYTES:
        raise ValueError("worker measurement exceeds its wire bound")
    return encoded


def _exchange(
    sink: BinaryIO,
    sample_peak_kib: Callable[[], int],
    *,
    run_workload: Callable[[], dict] | None = None,
) -> None:
    """Flush readiness before consuming the single deferred workload."""
    emit_ready(sample_peak_kib(), sink.write)
    sink.flush()
    if run_workload is not None:
        report = run_workload()
        report["peak_rss_kib"] = sample_peak_kib()
        result = encode_workload(report)
        if sink.write(result) != len(result):
            raise OSError("incomplete worker measurement write")
        sink.flush()


def _run_worker(
    *,
    workload: bool,
    source: Callable[[], BinaryIO],
    sink: BinaryIO,
    sample_peak_kib: Callable[[], int],
    clock: Callable[[], int],
    workload_runner: Callable[..., dict] | None,
) -> None:
    run_workload: Callable[[], dict] | None = None
    if workload:
        from sensor_gap_bench.cli import _read_member

        if workload_runner is None:
            from sensor_gap_bench.workload import measure_workload

            workload_runner = measure_workload
        measure = workload_runner

        def run_workload() -> dict:
            return measure(_read_member(source()), clock=clock)

    _exchange(sink, sample_peak_kib, run_workload=run_workload)


def main(
    argv: Sequence[str] = (),
    *,
    source: BinaryIO | None = None,
    sink: BinaryIO | None = None,
    workload_runner: Callable[..., dict] | None = None,
) -> int:
    """Import the fixed comparison assembly before sampling worker peak RSS."""
    args = tuple(argv)
    if sys.platform != "linux" or args not in ((), ("--uci374",)):
        return 1

    import resource
    from time import monotonic_ns

    # Import the native CPU stack before the measured ready event.
    from sensor_gap_bench.panel import _BACKEND

    if _BACKEND != "neural-framework/DenseNetwork/matrix/native":
        return 1
    _run_worker(
        workload=bool(args),
        source=lambda: sys.stdin.buffer if source is None else source,
        sink=sys.stdout.buffer if sink is None else sink,
        sample_peak_kib=lambda: resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
        clock=monotonic_ns,
        workload_runner=workload_runner,
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
