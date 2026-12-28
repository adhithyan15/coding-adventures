"""Bound the host interaction to one selected member and one report write."""

from __future__ import annotations

import json
import math
import os
import stat
import sys
from collections.abc import Callable, Iterator, Sequence
from contextlib import AbstractContextManager, contextmanager, suppress
from typing import Protocol

from sensor_gap_comparison import ArtifactReplayResult, replay_artifact

from sensor_gap_bench.panel import run_synthetic, run_uci

_MAX_INPUT = 16 * 1024 * 1024
_MAX_ARTIFACT_INPUT = 32 * 1024
_MAX_OUTPUT = 256 * 1024
_CHUNK = 64 * 1024
_USAGE = "sensor-gap-bench: expected synthetic or uci374 --member FILE\n"
_MEASURE_USAGE = (
    "sensor-gap-bench: expected measure startup or measure uci374 --member FILE\n"
)
_ARTIFACT_USAGE = (
    "sensor-gap-bench: expected artifact replay --file FILE --sha256 DIGEST\n"
)
_MEASURE_UNAVAILABLE = "sensor-gap-bench: measurement worker unavailable\n"
_INPUT_ERROR = "sensor-gap-bench: unable to read member\n"
_COMPARISON_ERROR = "sensor-gap-bench: comparison failed\n"
_OUTPUT_ERROR = "sensor-gap-bench: unable to write report\n"
_ARTIFACT_INPUT_ERROR = "sensor-gap-bench: unable to read artifact\n"
_ARTIFACT_REPLAY_ERROR = "sensor-gap-bench: artifact replay failed\n"


class _Reader(Protocol):
    def read(self, size: int, /) -> bytes:
        """Return at most size bytes from this already selected member."""


def _read_member(reader: _Reader) -> bytes:
    # Budget the sentinel as part of each request. The real host bridge is
    # unbuffered so it cannot silently read ahead past this explicit ceiling.
    buffer = bytearray()
    while len(buffer) <= _MAX_INPUT:
        size = min(_CHUNK, _MAX_INPUT + 1 - len(buffer))
        block = reader.read(size)
        if type(block) is not bytes or len(block) > size:
            raise ValueError("invalid reader result")
        if not block:
            return bytes(buffer)
        buffer.extend(block)
    raise ValueError("member exceeds input limit")


def _read_artifact(reader: _Reader) -> bytes:
    """Read one artifact with exactly one byte of overflow sentinel."""
    buffer = bytearray()
    while len(buffer) <= _MAX_ARTIFACT_INPUT:
        size = min(_CHUNK, _MAX_ARTIFACT_INPUT + 1 - len(buffer))
        block = reader.read(size)
        if type(block) is not bytes or len(block) > size:
            raise ValueError("invalid artifact reader result")
        if not block:
            return bytes(buffer)
        buffer.extend(block)
    raise ValueError("artifact exceeds input limit")


def _valid_digest(value: object) -> bool:
    return (
        type(value) is str
        and len(value) == 64
        and all(character in "0123456789abcdef" for character in value)
    )


def _encode(document: dict) -> bytes:
    if type(document) is not dict:
        raise ValueError("report must be an object")
    # Bound the complete report before writing any success bytes. Keeping the
    # newline inside the limit makes its byte count a consumer-visible rule.
    encoder = json.JSONEncoder(sort_keys=True, separators=(",", ":"), allow_nan=False)
    report = bytearray()
    for part in encoder.iterencode(document):
        encoded = part.encode("utf-8")
        if len(report) + len(encoded) >= _MAX_OUTPUT:
            raise ValueError("report exceeds output limit")
        report.extend(encoded)
    return bytes(report) + b"\n"


def _error(write_error: Callable[[str], object], message: str, status: int) -> int:
    # A failed diagnostic stream cannot alter the command's failure status.
    with suppress(OSError):
        write_error(message)
    return status


def run(
    argv: Sequence[str],
    *,
    open_member: Callable[[str], AbstractContextManager[_Reader]],
    write_json: Callable[[bytes], object],
    write_error: Callable[[str], object],
    synthetic_runner: Callable[[], dict] = run_synthetic,
    uci_runner: Callable[[bytes], dict] = run_uci,
    measure_runner: Callable[[bytes], dict] | None = None,
    startup_runner: Callable[[], dict] | None = None,
    artifact_runner: Callable[..., ArtifactReplayResult] = replay_artifact,
) -> int:
    """Run one command using only the injected host boundaries."""
    args = tuple(argv)
    if args[:1] == ("artifact",):
        if (
            len(args) != 6
            or args[1:3] != ("replay", "--file")
            or args[4] != "--sha256"
            or not args[3]
            or not _valid_digest(args[5])
        ):
            return _error(write_error, _ARTIFACT_USAGE, 2)
        try:
            with open_member(args[3]) as reader:
                artifact_bytes = _read_artifact(reader)
        except (OSError, ValueError):
            return _error(write_error, _ARTIFACT_INPUT_ERROR, 1)

        def replay() -> dict:
            result = artifact_runner(artifact_bytes, expected_sha256=args[5])
            if (
                type(result) is not ArtifactReplayResult
                or type(result.keys) is not tuple
                or len(result.keys) != 3
                or type(result.residuals_c) is not tuple
                or len(result.residuals_c) != 3
                or type(result.temperatures_c) is not tuple
                or len(result.temperatures_c) != 3
            ):
                raise TypeError("artifact replay returned an invalid result")
            if any(
                type(key) is not tuple
                or len(key) != 3
                or type(key[0]) is not str
                or type(key[1]) is not int
                or type(key[2]) is not int
                for key in result.keys
            ):
                raise ValueError("artifact replay returned invalid row keys")
            first_series, first_start = result.keys[0][:2]
            if any(
                key[0] != first_series or key[1] != first_start or key[2] != offset
                for offset, key in enumerate(result.keys)
            ):
                raise ValueError("artifact replay row keys are not in stable order")
            values = (*result.residuals_c, *result.temperatures_c)
            if any(
                type(value) not in (int, float) or not math.isfinite(value)
                for value in values
            ):
                raise ValueError("artifact replay returned nonfinite numeric values")
            return {
                "command": "artifact-replay",
                "schema_version": 1,
                "keys": [list(key) for key in result.keys],
                "residuals_c": list(result.residuals_c),
                "temperatures_c": list(result.temperatures_c),
            }

        return _emit_report(
            replay,
            write_json,
            write_error,
            failure_message=_ARTIFACT_REPLAY_ERROR,
        )

    if args == ("measure", "startup"):
        if startup_runner is None:
            return _error(write_error, _MEASURE_UNAVAILABLE, 1)
        return _emit_report(startup_runner, write_json, write_error)
    if args[:1] == ("measure",):
        if len(args) != 4 or args[1:3] != ("uci374", "--member") or not args[3]:
            return _error(write_error, _MEASURE_USAGE, 2)
        if measure_runner is None:
            return _error(write_error, _MEASURE_UNAVAILABLE, 1)
        args = args[1:]
        uci_runner = measure_runner

    if args == ("synthetic",):
        comparison = synthetic_runner
    elif len(args) == 3 and args[:2] == ("uci374", "--member") and args[2]:
        try:
            with open_member(args[2]) as reader:
                member = _read_member(reader)
        except (OSError, ValueError):
            return _error(write_error, _INPUT_ERROR, 1)

        def comparison() -> dict:
            return uci_runner(member)
    else:
        return _error(write_error, _USAGE, 2)

    return _emit_report(comparison, write_json, write_error)


def _emit_report(
    comparison: Callable[[], dict],
    write_json: Callable[[bytes], object],
    write_error: Callable[[str], object],
    *,
    failure_message: str = _COMPARISON_ERROR,
) -> int:
    try:
        body = _encode(comparison())
    except (OSError, TypeError, ValueError, ArithmeticError, RuntimeError, KeyError):
        return _error(write_error, failure_message, 1)
    try:
        write_json(body)
    except OSError:
        return _error(write_error, _OUTPUT_ERROR, 1)
    return 0


@contextmanager
def _open_member(path: str) -> Iterator[_Reader]:
    # Bind this invocation's one path once. Nonblocking open avoids waiting
    # on a FIFO where the host supports it. Verify the opened stream is a
    # regular file before reading any bytes from it.
    flags = os.O_RDONLY | getattr(os, "O_BINARY", 0) | getattr(os, "O_NONBLOCK", 0)
    descriptor = os.open(path, flags)
    try:
        stream = os.fdopen(descriptor, "rb", buffering=0)
    except BaseException:
        os.close(descriptor)
        raise
    with stream:
        if not stat.S_ISREG(os.fstat(stream.fileno()).st_mode):
            raise OSError("member must be a regular file")
        yield stream


def _write_stdout(data: bytes) -> None:
    sink = sys.stdout.buffer
    if sink.write(data) != len(data):
        raise OSError("output stream accepted a partial report")
    sink.flush()


def main(argv: Sequence[str] | None = None) -> int:
    """Bind concrete host adapters at the installed entrypoint."""
    args = tuple(sys.argv[1:] if argv is None else argv)
    startup = None
    measure = None
    if args[:1] == ("measure",) and sys.platform == "linux":
        from sensor_gap_bench.worker_host import (
            installed_startup_probe,
            installed_workload_probe,
        )

        startup = installed_startup_probe
        measure = installed_workload_probe
    return run(
        args,
        open_member=_open_member,
        write_json=_write_stdout,
        write_error=sys.stderr.write,
        measure_runner=measure,
        startup_runner=startup,
    )


if __name__ == "__main__":
    raise SystemExit(main())
