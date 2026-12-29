"""Observe one fixed Linux child with bounded IPC and direct-worker RSS."""

from __future__ import annotations

import json
import os
import re
import selectors
import subprocess
import sys
import time
from collections.abc import Callable, Iterator
from contextlib import AbstractContextManager, contextmanager, suppress
from dataclasses import dataclass
from importlib.metadata import PackageNotFoundError, version
from typing import BinaryIO, Protocol

from sensor_gap_bench.measure import validate_workload_lanes
from sensor_gap_bench.worker import (
    READY_BYTES,
    WORKLOAD_RESULT_BYTES,
    encode_workload,
    read_ready,
)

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


class _WorkloadWorker(_Worker, Protocol):
    """Two pipes belonging to the fixed direct child."""

    def send(self, data: memoryview, timeout_s: float) -> int | None: ...
    def close_input(self) -> None: ...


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


@contextmanager
def _watch_linux_pipe(
    stream: BinaryIO,
    events: int,
    *,
    selector_factory: Callable[[], selectors.BaseSelector] = selectors.DefaultSelector,
    set_blocking: Callable[[int, bool], None] = os.set_blocking,
) -> Iterator[Callable[[float], bool]]:
    fd = stream.fileno()
    set_blocking(fd, False)
    with selector_factory() as selector:
        selector.register(fd, events)
        yield lambda timeout: bool(selector.select(timeout))


def _read_linux_status(pid: int, limit: int) -> bytes:
    with open(f"/proc/{pid}/status", "rb", buffering=0) as src:
        return src.read(limit)


@dataclass(slots=True)
class _LinuxWorker:
    process: subprocess.Popen[bytes]
    output: BinaryIO
    output_ready: Callable[[float], bool]
    read_status: Callable[[int, int], bytes]
    input_ready: Callable[[float], bool] | None = None

    def receive(self, size: int, timeout_s: float) -> bytes | None:
        if self.output_ready(timeout_s):
            with suppress(BlockingIOError):
                return self.output.read(size)
        return None

    def rss_kib(self) -> int | None:
        # The PID is from this unreaped child, never from command arguments.
        # Request one sentinel byte beyond the bounded kernel status record.
        with suppress(FileNotFoundError):
            return _parse_linux_rss(self.read_status(self.process.pid, _STATUS_CAP + 1))
        return None

    def wait(self, timeout_s: float) -> int:
        return self.process.wait(timeout=timeout_s)

    def send(self, data: memoryview, timeout_s: float) -> int | None:
        stream, ready = self.process.stdin, self.input_ready
        if stream is None or ready is None:
            raise RuntimeError("worker input pipe unavailable")
        if ready(timeout_s):
            with suppress(BlockingIOError):
                return stream.write(data)
        return None

    def close_input(self) -> None:
        if self.process.stdin is not None:
            self.process.stdin.close()


@contextmanager
def _launch_linux_worker(
    start: Callable[..., subprocess.Popen[bytes]] = subprocess.Popen,
    *,
    workload: bool = False,
    watch: Callable[
        [BinaryIO, int], AbstractContextManager[Callable[[float], bool]]
    ] = _watch_linux_pipe,
    read_status: Callable[[int, int], bytes] = _read_linux_status,
) -> Iterator[_LinuxWorker]:
    executable = sys.executable
    if not os.path.isabs(executable):
        raise ValueError("absolute current Python executable required")
    args = [executable, "-I", "-m", "sensor_gap_bench.worker"]
    if workload:
        args.append("--uci374")
    process = start(
        args,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        shell=False,
        bufsize=0,
        env={},
    )
    stream = process.stdout
    try:
        if not workload and process.stdin is not None:
            process.stdin.close()
        if stream is None:
            raise RuntimeError("worker output pipe unavailable")
        with watch(stream, selectors.EVENT_READ) as output_ready:
            if workload:
                if process.stdin is None:
                    raise RuntimeError("worker input pipe unavailable")
                with watch(process.stdin, selectors.EVENT_WRITE) as input_ready:
                    yield _LinuxWorker(
                        process, stream, output_ready, read_status, input_ready
                    )
            else:
                yield _LinuxWorker(process, stream, output_ready, read_status)
    finally:
        try:
            with suppress(ProcessLookupError):
                if process.poll() is None:
                    process.kill()
            process.wait(timeout=_REAP_SECONDS)
        finally:
            try:
                if process.stdin is not None:
                    process.stdin.close()
            finally:
                if stream is not None:
                    stream.close()


@dataclass(slots=True)
class _WorkloadBudget:
    """Share one deadline across ready, input, report and process exit."""

    clock: Callable[[], int]
    current: int
    deadline: int
    cap_bytes: int
    idle_polls: int

    def tick(self, worker: _WorkloadWorker) -> float:
        self.current = _timestamp(self.clock, self.current, self.deadline)
        sampled_kib = worker.rss_kib()
        if sampled_kib is not None:
            _guard_rss(sampled_kib, self.cap_bytes)
        return min(_SAMPLE_NS, self.deadline - self.current) / _NS_PER_SECOND

    def check_idle(self) -> None:
        self.idle_polls -= 1
        if self.idle_polls == 0:
            raise TimeoutError("workload idle poll limit exhausted")


def _receive_frame(
    worker: _WorkloadWorker, budget: _WorkloadBudget, limit: int, *, ready: bool = False
) -> bytes:
    frame = bytearray()
    while True:
        if ready and len(frame) == limit:
            return bytes(frame)
        extent = limit - len(frame) + (not ready)
        chunk = worker.receive(extent, budget.tick(worker))
        if chunk is None:
            budget.check_idle()
            continue
        if type(chunk) is not bytes or len(chunk) > extent:
            raise ValueError("invalid worker receive result")
        if not chunk:
            return bytes(frame)
        frame.extend(chunk)
        if len(frame) > limit:
            raise ValueError("oversized worker measurement")


def _send_member(
    worker: _WorkloadWorker, budget: _WorkloadBudget, member: bytes
) -> None:
    from sensor_gap_bench.cli import _CHUNK

    remaining = memoryview(member)
    while remaining:
        chunk = remaining[:_CHUNK]
        sent = worker.send(chunk, budget.tick(worker))
        if sent is None:
            budget.check_idle()
            continue
        if type(sent) is not int or not 0 < sent <= len(chunk):
            raise ValueError("invalid worker send result")
        remaining = remaining[sent:]
    worker.close_input()


def _wait_for_workload_exit(worker: _WorkloadWorker, budget: _WorkloadBudget) -> None:
    while True:
        timeout = budget.tick(worker)
        try:
            status = worker.wait(timeout)
        except subprocess.TimeoutExpired:
            budget.check_idle()
            continue
        if status != 0:
            raise ValueError("worker exited unsuccessfully")
        # wait() has reaped the child. Its former PID is no longer ours to sample.
        budget.current = _timestamp(budget.clock, budget.current, budget.deadline)
        return


def _positive_fields(document: object, *names: str) -> dict:
    if type(document) is not dict:
        raise ValueError("worker measurement section is missing or invalid")
    for name in names:
        value = document.get(name)
        if type(value) is not int or value <= 0:
            raise ValueError(f"worker measurement field is invalid: {name}")
    return document


def _require_digests(document: dict, *fields: str) -> None:
    for field in fields:
        value = document.get(field)
        if type(value) is not str or re.fullmatch(r"[0-9a-f]{64}", value) is None:
            raise ValueError("worker measurement provenance is incomplete")


def _validate_workload_measurements(document: dict) -> None:
    _positive_fields(
        document, "preparation_ns", "fit_ns", "restore_ns", "first_inference_ns"
    )
    first = _positive_fields(
        document.get("first_inference_by_lane_ns"), "baseline", "candidate"
    )
    if first["baseline"] + first["candidate"] != document["first_inference_ns"]:
        raise ValueError("worker measurement first inference total is inconsistent")
    validate_workload_lanes(document.get("warm_lanes"))

    workload = _positive_fields(
        document.get("workload"),
        "row_start",
        "row_stop",
        "anchor_step",
        "seed",
        "training_rows",
        "training_updates",
        "training_matrix_macs",
    )
    if (
        workload.get("role") != "validation"
        or workload.get("simple") != "neighbor-change"
        or workload.get("candidate") != "tanh4"
        or workload.get("candidate_arm") != "real"
        or workload["seed"] != 7
        or workload["anchor_step"] + 1 != workload["row_start"]
        or workload["row_stop"] - workload["row_start"] != 36
    ):
        raise ValueError("worker measurement workload identity is invalid")
    sizes = _positive_fields(
        document.get("sizes"),
        "baseline_preprocessing_numeric_payload_bytes",
        "candidate_preprocessing_numeric_payload_bytes",
        "scaler_numeric_payload_bytes",
        "model_parameter_numeric_payload_bytes",
        "final_checkpoint_encoded_bytes",
        "all_checkpoint_encoded_bytes",
    )
    if sizes["final_checkpoint_encoded_bytes"] > sizes["all_checkpoint_encoded_bytes"]:
        raise ValueError("worker measurement checkpoint sizes are inconsistent")
    provenance = _positive_fields(
        document.get("provenance"),
        "member_bytes",
        "parsed_prefix_bytes",
        "parsed_row_stop",
    )
    if not (
        workload["row_stop"] <= provenance["parsed_row_stop"]
        and provenance["parsed_prefix_bytes"] < provenance["member_bytes"]
    ):
        raise ValueError("worker measurement member extent is inconsistent")
    _require_digests(
        provenance,
        "member_sha256",
        "parsed_prefix_sha256",
        "training_records_sha256",
        "final_checkpoint_sha256",
        "validation_lock_report_sha256",
    )
    vectors = provenance.get("checked_vector_sha256")
    if type(vectors) is not dict:
        raise ValueError("worker measurement vector evidence is missing")
    _require_digests(
        vectors,
        "baseline_preprocessed",
        "candidate_preprocessed",
        "baseline_predictions",
        "candidate_predictions",
    )
    scopes = document.get("measurement_scope")
    if type(scopes) is not dict or any(
        not isinstance(scopes.get(phase), str) or not scopes[phase].strip()
        for phase in (
            "preparation",
            "fit",
            "restore",
            "first_inference",
            "preprocessing",
            "prediction",
            "end_to_end",
        )
    ):
        raise ValueError("worker measurement phase scope is missing")


def _decode_workload(raw: bytes, ready_kib: int, cap_bytes: int) -> tuple[dict, int]:
    document = json.loads(raw)
    if encode_workload(document) != raw:
        raise ValueError("worker measurement must use canonical JSON")
    peak_kib = document.pop("peak_rss_kib", None)
    peak_bytes = _guard_rss(peak_kib, cap_bytes)
    if peak_kib < ready_kib:
        raise ValueError("worker peak RSS regressed after ready")
    _validate_workload_measurements(document)
    return document, peak_bytes


def observe_workload(
    member: bytes,
    launch: Callable[[], AbstractContextManager[_WorkloadWorker]],
    *,
    clock: Callable[[], int],
    timeout_ns: int = _DEADLINE_NS,
    rss_cap_bytes: int = _RSS_CAP,
) -> dict:
    """Measure one isolated child, waiting for ready before transmitting input."""
    from sensor_gap_bench.cli import _MAX_INPUT

    if type(member) is not bytes or not 0 < len(member) <= _MAX_INPUT:
        raise ValueError("workload member is outside the input bound")
    if type(timeout_ns) is not int or not 0 < timeout_ns <= _DEADLINE_NS:
        raise ValueError("workload deadline must be positive")
    if type(rss_cap_bytes) is not int or not 0 < rss_cap_bytes <= _RSS_CAP:
        raise ValueError("worker RSS budget must be positive")
    started = clock()
    if type(started) is not int or started < 0:
        raise ValueError("invalid workload clock")
    budget = _WorkloadBudget(
        clock,
        started,
        started + timeout_ns,
        rss_cap_bytes,
        (timeout_ns + _SAMPLE_NS - 1) // _SAMPLE_NS,
    )
    with launch() as worker:
        ready_kib = read_ready(_receive_frame(worker, budget, READY_BYTES, ready=True))
        _guard_rss(ready_kib, rss_cap_bytes)
        budget.tick(worker)
        startup_ns = budget.current - started
        if startup_ns <= 0:
            raise ValueError("workload startup duration must be positive")
        _send_member(worker, budget, member)
        raw = _receive_frame(worker, budget, WORKLOAD_RESULT_BYTES)
        _wait_for_workload_exit(worker, budget)
        result, peak_bytes = _decode_workload(raw, ready_kib, rss_cap_bytes)
    result.update(
        schema_version=1,
        command="measure uci374",
        startup_ns=startup_ns,
        startup_scope="launch to complete ready record, before member transfer",
        peak_rss_bytes=peak_bytes,
        peak_rss_scope="direct child through completion of workload measurements",
        peak_rss_source="Linux getrusage(RUSAGE_SELF).ru_maxrss, KiB times 1024",
        watchdog={
            "timeout_ns": timeout_ns,
            "rss_cap_bytes": rss_cap_bytes,
            "read_poll_limit_ns": _SAMPLE_NS,
            "rss_sample_source": "direct child /proc status VmRSS, Linux KiB",
        },
    )
    return result


def _launch_linux_workload() -> AbstractContextManager[_WorkloadWorker]:
    return _launch_linux_worker(workload=True)


def _linux_identity(
    architecture: str,
    python_version: tuple[int, ...],
    *,
    build_version: str | None = None,
) -> dict[str, str]:
    """Project the measured Linux host's already observed identity."""
    identity = {
        "os": "linux",
        "architecture": architecture,
        "python_version": ".".join(str(part) for part in python_version),
        "cpu_fallback": "unmeasured",
    }
    if build_version is None:
        identity.update(
            scope="local OS and interpreter observation",
            native_backend_import="neural-framework/DenseNetwork/matrix/native",
            build_identity="unavailable",
        )
    else:
        identity.update(
            scope="local OS, interpreter, and installed distribution metadata",
            native_backend="neural-framework/DenseNetwork/matrix/native",
            distribution_version=build_version,
        )
    return identity


def installed_workload_probe(
    member: bytes,
    *,
    launch: Callable[
        [], AbstractContextManager[_WorkloadWorker]
    ] = _launch_linux_workload,
    clock: Callable[[], int] = time.monotonic_ns,
) -> dict:
    """Bind the fixed installed launcher and Linux observation at the host edge."""
    if sys.platform != "linux":
        raise ValueError("unsupported workload measurement host")
    return _workload_report(
        member,
        launch,
        clock=clock,
        architecture=lambda: os.uname().machine,
        installed_version=version,
    )


def _workload_report(
    member: bytes,
    launch: Callable[[], AbstractContextManager[_WorkloadWorker]],
    *,
    clock: Callable[[], int],
    architecture: Callable[[], str],
    installed_version: Callable[[str], str],
) -> dict:
    result = observe_workload(member, launch, clock=clock)
    try:
        build_version = installed_version("coding-adventures-sensor-gap-bench")
    except PackageNotFoundError:
        build_version = "unavailable"
    result["observed_host"] = _linux_identity(
        architecture(), sys.version_info[:3], build_version=build_version
    )
    return result


def installed_startup_probe(
    *,
    launch: Callable[[], AbstractContextManager[_Worker]] = _launch_linux_worker,
    clock: Callable[[], int] = time.monotonic_ns,
) -> dict:
    """Bind the process, clock and worker observation only on Linux."""
    if sys.platform != "linux":
        raise ValueError("unsupported startup measurement host")
    return _startup_report(launch, clock=clock, architecture=lambda: os.uname().machine)


def _startup_report(
    launch: Callable[[], AbstractContextManager[_Worker]],
    *,
    clock: Callable[[], int],
    architecture: Callable[[], str],
) -> dict:
    try:
        result = observe_startup(launch, clock=clock)
    except subprocess.TimeoutExpired as error:
        raise TimeoutError("worker exit deadline expired") from error
    result["observed_host"] = _linux_identity(architecture(), sys.version_info[:3])
    return result
