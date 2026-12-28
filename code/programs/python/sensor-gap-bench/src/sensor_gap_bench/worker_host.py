"""Observe one fixed Linux child with bounded IPC and direct-worker RSS."""

from __future__ import annotations

import os
import selectors
import subprocess
import sys
import time
from collections.abc import Callable, Iterator
from contextlib import AbstractContextManager, contextmanager, suppress
from dataclasses import dataclass
from typing import Protocol

from sensor_gap_bench.worker import READY_BYTES, read_ready

_NS_PER_SECOND = 1_000_000_000
_SAMPLE_NS = 50_000_000
_DEADLINE_NS = 900 * _NS_PER_SECOND
_RSS_CAP = 1024**3
_STATUS_CAP = 8192
_REAP_SECONDS = 2


class _Worker(Protocol):
    """No paths, commands, additional pipes or broader host authority."""

    def receive(self, size: int, timeout_s: float) -> bytes | None: ...
    def rss_kib(self) -> int | None: ...
    def wait(self, timeout_s: float) -> int: ...


def _timestamp(clock: Callable[[], int], previous: int, deadline: int) -> int:
    instant = clock()
    if type(instant) is not int or instant < previous:
        raise ValueError("startup clock regressed")
    if instant >= deadline:
        raise TimeoutError("startup deadline expired")
    return instant


def _guard_rss(rss_kib: int, cap_bytes: int) -> int:
    if type(rss_kib) is not int or rss_kib < 0:
        raise ValueError("invalid worker RSS sample")
    as_bytes = rss_kib * 1024
    if as_bytes > cap_bytes:
        raise ValueError("worker exceeded RSS budget")
    return as_bytes


def observe_startup(
    launch: Callable[[], AbstractContextManager[_Worker]],
    *,
    clock: Callable[[], int],
    timeout_ns: int = _DEADLINE_NS,
    rss_cap_bytes: int = _RSS_CAP,
) -> dict:
    """Require one valid ready record, EOF and a successful worker exit."""
    if type(timeout_ns) is not int or not 0 < timeout_ns <= _DEADLINE_NS:
        raise ValueError("startup deadline must be positive")
    if type(rss_cap_bytes) is not int or not 0 < rss_cap_bytes <= _RSS_CAP:
        raise ValueError("worker RSS budget must be positive")
    started = clock()
    if type(started) is not int or started < 0:
        raise ValueError("invalid startup clock")
    deadline = started + timeout_ns
    last = started
    received = bytearray()
    ready = None
    # The deadline is primary. This ceiling also stops an injected clock
    # that never advances, with room for one-byte framing and its EOF probe.
    polls = (timeout_ns + _SAMPLE_NS - 1) // _SAMPLE_NS + READY_BYTES + 1
    with launch() as worker:
        for _ in range(polls):
            last = _timestamp(clock, last, deadline)
            sampled_kib = worker.rss_kib()
            if sampled_kib is not None:
                _guard_rss(sampled_kib, rss_cap_bytes)
            size = READY_BYTES + 1 - len(received)
            timeout_s = min(_SAMPLE_NS, deadline - last) / _NS_PER_SECOND
            chunk = worker.receive(size, timeout_s)
            if chunk is None:
                continue
            if type(chunk) is not bytes or len(chunk) > size:
                raise ValueError("invalid worker receive result")
            if not chunk:
                break
            received.extend(chunk)
            if len(received) > READY_BYTES:
                raise ValueError("oversized worker ready output")
            if len(received) == READY_BYTES:
                last = ready = _timestamp(clock, last, deadline)
        else:
            raise TimeoutError("startup poll limit exhausted")
        last = _timestamp(clock, last, deadline)
        if ready is None or ready == started:
            raise ValueError("worker ready signal or positive duration missing")
        peak_bytes = _guard_rss(read_ready(bytes(received)), rss_cap_bytes)
        if worker.wait((deadline - last) / _NS_PER_SECOND) != 0:
            raise ValueError("worker exited unsuccessfully")
        _timestamp(clock, last, deadline)

    return {
        "schema_version": 1,
        "command": "measure startup",
        "startup_ns": ready - started,
        "startup_scope": "before launch through receipt of one complete ready record",
        "peak_rss_bytes": peak_bytes,
        "peak_rss_scope": "direct child through its ready signal",
        "peak_rss_source": "Linux getrusage(RUSAGE_SELF).ru_maxrss, KiB times 1024",
        "watchdog": {
            "timeout_ns": timeout_ns,
            "rss_cap_bytes": rss_cap_bytes,
            "read_poll_limit_ns": _SAMPLE_NS,
            "rss_sample_source": "direct child /proc status VmRSS, Linux KiB",
        },
        "fitting": "unavailable",
        "first_inference": "unavailable",
        "warm_lanes": "unavailable",
    }


def _parse_linux_rss(data: bytes) -> int | None:
    if len(data) > _STATUS_CAP:
        raise ValueError("worker status exceeded input limit")
    rows = [line.split() for line in data.splitlines() if line.startswith(b"VmRSS:")]
    if not rows:
        # A child exiting after its fixed ready write can already be a zombie.
        return None
    if len(rows) != 1:
        raise ValueError("duplicate worker RSS field")
    _, amount, units = rows[0]
    if units != b"kB" or len(amount) > 9 or not amount.isdigit():
        raise ValueError("invalid Linux RSS field")
    return int(amount)


@dataclass(slots=True)
class _LinuxWorker:
    process: subprocess.Popen[bytes]
    selector: selectors.BaseSelector
    fd: int

    def receive(self, size: int, timeout_s: float) -> bytes | None:
        if self.selector.select(timeout_s):
            with suppress(BlockingIOError):
                return os.read(self.fd, size)
        return None

    def rss_kib(self) -> int | None:
        # The PID is from this unreaped child, never from command arguments.
        # Request one sentinel byte beyond the bounded kernel status record.
        with (
            suppress(FileNotFoundError),
            open(f"/proc/{self.process.pid}/status", "rb", buffering=0) as src,
        ):
            return _parse_linux_rss(src.read(_STATUS_CAP + 1))
        return None

    def wait(self, timeout_s: float) -> int:
        return self.process.wait(timeout=timeout_s)


@contextmanager
def _launch_linux_worker(
    start: Callable[..., subprocess.Popen[bytes]] = subprocess.Popen,
) -> Iterator[_LinuxWorker]:
    executable = sys.executable
    if not os.path.isabs(executable):
        raise ValueError("absolute current Python executable required")
    process = start(
        [executable, "-I", "-m", "sensor_gap_bench.worker"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        shell=False,
        bufsize=0,
        env={},
    )
    stream = process.stdout
    try:
        if process.stdin is not None:
            process.stdin.close()
        if stream is None:
            raise RuntimeError("worker output pipe unavailable")
        fd = stream.fileno()
        os.set_blocking(fd, False)
        with selectors.DefaultSelector() as selector:
            selector.register(fd, selectors.EVENT_READ)
            yield _LinuxWorker(process, selector, fd)
    finally:
        try:
            with suppress(ProcessLookupError):
                if process.poll() is None:
                    process.kill()
            process.wait(timeout=_REAP_SECONDS)
        finally:
            if stream is not None:
                stream.close()


def installed_startup_probe(
    *,
    launch: Callable[[], AbstractContextManager[_Worker]] = _launch_linux_worker,
    clock: Callable[[], int] = time.monotonic_ns,
) -> dict:
    """Bind the process, clock and worker observation only on Linux."""
    if sys.platform != "linux":
        raise ValueError("unsupported startup measurement host")
    try:
        result = observe_startup(launch, clock=clock)
    except subprocess.TimeoutExpired as error:
        raise TimeoutError("worker exit deadline expired") from error
    result["observed_host"] = {
        "os": "linux",
        "architecture": os.uname().machine,
        "python_version": ".".join(str(part) for part in sys.version_info[:3]),
        "scope": "local OS and interpreter observation",
        "native_backend_import": "neural-framework/DenseNetwork/matrix/native",
        "cpu_fallback": "unmeasured",
        "build_identity": "unavailable",
    }
    return result
