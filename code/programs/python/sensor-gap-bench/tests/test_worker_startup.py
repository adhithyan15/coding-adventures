"""Script the ready boundary and exercise the real Linux process adapter."""

from __future__ import annotations

import itertools
import subprocess
import sys
from collections import deque
from contextlib import contextmanager

import pytest

from sensor_gap_bench.worker import READY_BYTES, emit_ready, read_ready, ready_record
from sensor_gap_bench.worker_host import (
    _launch_linux_worker,
    _parse_linux_rss,
    _startup_report,
    installed_startup_probe,
    observe_startup,
)


class ScriptedWorker:
    def __init__(self, chunks, *, rss=1, status=0):
        self.chunks = deque(chunks)
        self.rss = rss
        self.status = status
        self.sizes = []
        self.launches = self.closed = 0

    @contextmanager
    def launch(self):
        self.launches += 1
        try:
            yield self
        finally:
            self.closed += 1

    def receive(self, size, timeout_s):
        self.sizes.append(size)
        assert 0 < timeout_s <= 0.05
        assert 1 <= size <= READY_BYTES + 1
        return self.chunks.popleft()

    def rss_kib(self):
        return self.rss

    def wait(self, timeout_s):
        assert timeout_s > 0
        if isinstance(self.status, Exception):
            raise self.status
        return self.status


def test_split_ready_captures_arrival_before_eof_and_scales_kib():
    payload = ready_record(257)
    worker = ScriptedWorker([None, payload[:3], payload[3:], b""], rss=None)
    tick = itertools.count(100, 10)
    report = observe_startup(worker.launch, clock=lambda: next(tick))
    assert report["startup_ns"] == 40
    assert report["peak_rss_bytes"] == 257 * 1024
    assert worker.sizes == [13, 13, 10, 1]
    assert worker.launches == worker.closed == 1
    assert report["first_inference"] == report["fitting"] == "unavailable"
    assert report["warm_lanes"] == "unavailable"


@pytest.mark.parametrize(
    ("chunks", "message"),
    [
        ([b"x" * 13], "oversized"),
        ([b"x" * 14], "invalid worker receive"),
        ([b"partial", b""], "ready signal"),
        ([ready_record(9), b"x"], "oversized"),
        ([b"ERR!" + ready_record(9)[4:], b""], "invalid worker ready"),
        ([b"RDY1" + b"\0" * 8, b""], "invalid worker ready"),
        ([4], "invalid worker receive"),
    ],
)
def test_malformed_ready_fails_and_closes_worker(chunks, message):
    worker = ScriptedWorker(chunks)
    tick = itertools.count(1)
    with pytest.raises(ValueError, match=message):
        observe_startup(worker.launch, clock=lambda: next(tick))
    assert worker.launches == worker.closed == 1


@pytest.mark.parametrize(
    ("rss", "peak", "status", "message"),
    [
        (129, 128, 0, "exceeded RSS"),
        (True, 128, 0, "invalid worker RSS"),
        (128, 129, 0, "exceeded RSS"),
        (128, 128, 1, "exited unsuccessfully"),
    ],
)
def test_rss_limits_and_nonzero_exit(rss, peak, status, message):
    worker = ScriptedWorker([ready_record(peak), b""], rss=rss, status=status)
    tick = itertools.count(1)
    with pytest.raises(ValueError, match=message):
        observe_startup(
            worker.launch, clock=lambda: next(tick), rss_cap_bytes=128 * 1024
        )
    assert worker.launches == worker.closed == 1


def test_deadline_regression_and_zero_elapsed_fail_closed():
    worker = ScriptedWorker([None, None, None])
    tick = itertools.count(0, 10)
    with pytest.raises(TimeoutError, match="deadline"):
        observe_startup(worker.launch, clock=lambda: next(tick), timeout_ns=25)
    assert worker.launches == worker.closed == 1
    tick = iter((2, 1))
    with pytest.raises(ValueError, match="regressed"):
        observe_startup(worker.launch, clock=lambda: next(tick))
    complete = ScriptedWorker([ready_record(1), b""])
    with pytest.raises(ValueError, match="positive duration"):
        observe_startup(complete.launch, clock=lambda: 0)


def test_budget_and_clock_inputs_validate_before_launch():
    worker = ScriptedWorker([])
    for args in ({"timeout_ns": 0}, {"rss_cap_bytes": 0}):
        with pytest.raises(ValueError, match="positive"):
            observe_startup(worker.launch, clock=lambda: 0, **args)
    with pytest.raises(ValueError, match="invalid startup clock"):
        observe_startup(worker.launch, clock=lambda: -1)
    assert worker.launches == 0


def test_startup_report_uses_host_observation_only_after_worker_exit():
    worker = ScriptedWorker([ready_record(128), b""])

    def architecture():
        assert worker.closed == 1
        return "owned-cpu"

    tick = itertools.count(1)
    report = _startup_report(
        worker.launch, clock=lambda: next(tick), architecture=architecture
    )
    assert report["peak_rss_bytes"] == 128 * 1024
    assert report["observed_host"]["architecture"] == "owned-cpu"
    assert report["observed_host"]["build_identity"] == "unavailable"

    expired = ScriptedWorker(
        [ready_record(128), b""], status=subprocess.TimeoutExpired("worker", 1)
    )
    with pytest.raises(TimeoutError, match="exit deadline"):
        _startup_report(
            expired.launch,
            clock=lambda: next(tick),
            architecture=lambda: pytest.fail("timed-out worker gave a host report"),
        )
    assert expired.closed == 1


def test_wire_encoding_and_linux_kernel_units():
    assert READY_BYTES == 12
    assert read_ready(ready_record(257)) == 257
    with pytest.raises(ValueError, match="invalid worker peak"):
        ready_record(True)
    with pytest.raises(ValueError, match="extent"):
        read_ready(b"RDY1")
    with pytest.raises(OSError, match="incomplete"):
        emit_ready(257, lambda _: 0)
    output = []
    emit_ready(257, lambda data: output.append(data) or len(data))
    assert output == [b"RDY1\x00\x00\x00\x00\x00\x00\x01\x01"]
    assert _parse_linux_rss(b"Name:\tpython\nVmRSS:\t257 kB\n") == 257
    assert _parse_linux_rss(b"State:\tZ (zombie)\n") is None
    for data in (b"VmRSS: 12 MB\n", b"VmRSS: 12 kB\nVmRSS: 13 kB\n", b"x" * 8193):
        with pytest.raises(ValueError):
            _parse_linux_rss(data)


@pytest.mark.skipif(sys.platform != "linux", reason="Linux worker process target")
def test_linux_adapter_reaps_fixed_launch_on_protocol_or_deadline_failure():
    children = []
    payload = ready_record(1024)
    valid = f"import os; os.write(1, {payload!r})"

    def launch_source(source):
        def start(argv, **kwargs):
            assert argv == [sys.executable, "-I", "-m", "sensor_gap_bench.worker"]
            assert kwargs["shell"] is False
            assert kwargs["env"] == {}
            child = subprocess.Popen([sys.executable, "-I", "-c", source], **kwargs)
            children.append(child)
            return child

        return lambda: _launch_linux_worker(start=start)

    report = installed_startup_probe(launch=launch_source(valid))
    assert report["peak_rss_bytes"] == 1024 * 1024
    assert report["startup_ns"] > 0
    assert report["observed_host"]["os"] == "linux"
    assert children[-1].poll() == 0
    assert children[-1].stdout.closed
    with pytest.raises(ValueError, match="oversized"):
        installed_startup_probe(
            launch=launch_source("import os; os.write(1, b'x'*4096)")
        )
    assert children[-1].poll() is not None
    assert children[-1].stdout.closed
    with pytest.raises(TimeoutError, match="deadline"):
        import time

        observe_startup(
            launch_source("import time; time.sleep(60)"),
            clock=time.monotonic_ns,
            timeout_ns=50_000_000,
        )
    assert children[-1].returncode < 0
    assert children[-1].stdout.closed

    worker = ScriptedWorker(
        [ready_record(1024), b""], status=subprocess.TimeoutExpired("worker", 1)
    )
    with pytest.raises(TimeoutError, match="exit deadline"):
        installed_startup_probe(launch=worker.launch)


@pytest.mark.skipif(sys.platform != "linux", reason="Linux worker process target")
def test_worker_entry_writes_a_kernel_peak_ready_record(capsysbinary):
    from sensor_gap_bench.worker import main

    assert main() == 0
    streams = capsysbinary.readouterr()
    assert not streams.err
    assert read_ready(streams.out) > 0


def test_missing_output_pipe_still_kills_and_reaps_direct_child():
    class AbsentPipeChild:
        stdin = stdout = None

        def __init__(self):
            self.actions = []

        def poll(self):
            return None

        def kill(self):
            self.actions.append("kill")

        def wait(self, timeout):
            assert 0 < timeout <= 2
            self.actions.append("reap")
            return -9

    child = AbsentPipeChild()
    with (
        pytest.raises(RuntimeError, match="output pipe unavailable"),
        _launch_linux_worker(start=lambda *args, **kwargs: child),
    ):
        pytest.fail("missing worker output pipe was accepted")
    assert child.actions == ["kill", "reap"]


def test_nonadvancing_clock_cannot_keep_worker_polling():
    worker = ScriptedWorker([None] * 20)
    with pytest.raises(TimeoutError, match="poll limit"):
        observe_startup(worker.launch, clock=lambda: 0, timeout_ns=1)
    assert len(worker.sizes) == 14
    assert worker.launches == worker.closed == 1
