"""Exercise fixed worker protocol logic without native host descriptors."""

import json
import selectors
import subprocess
import sys
from collections import deque
from contextlib import contextmanager
from io import BytesIO

import pytest

from sensor_gap_bench.worker import READY_BYTES, read_ready
from sensor_gap_bench.worker_host import _launch_linux_worker


class ScriptedChild:
    pid = 17

    def __init__(self, output=b"ready"):
        self.stdin = BytesIO()
        self.stdout = BytesIO(output)
        self.events = []
        self.returncode = None

    def start(self, argv, **kwargs):
        assert argv[:4] == [sys.executable, "-I", "-m", "sensor_gap_bench.worker"]
        assert kwargs == {
            "stdin": subprocess.PIPE,
            "stdout": subprocess.PIPE,
            "stderr": subprocess.STDOUT,
            "shell": False,
            "bufsize": 0,
            "env": {},
        }
        self.events.append(("start", argv[4:]))
        return self

    def poll(self):
        return self.returncode

    def kill(self):
        self.events.append("kill")
        self.returncode = -9

    def wait(self, *, timeout):
        assert 0 < timeout <= 2
        self.events.append(("wait", timeout))
        if self.returncode is None:
            self.returncode = 0
        return self.returncode

    @contextmanager
    def watch(self, stream, mode):
        self.events.append(("watch", mode))
        streams = {selectors.EVENT_READ: self.stdout, selectors.EVENT_WRITE: self.stdin}
        assert stream is streams[mode]
        readiness = deque([False, True])
        try:
            yield lambda timeout: self.ready(readiness, timeout)
        finally:
            self.events.append(("unwatch", mode))

    def ready(self, readiness, timeout):
        assert 0 < timeout <= 0.05
        return readiness.popleft() if readiness else True

    def status(self, pid, limit):
        assert (pid, limit) == (17, 8193)
        self.events.append("status")
        return b"VmRSS:\t257 kB\n"


def test_workload_pipe_waits_before_io_and_reaps_owned_child():
    child = ScriptedChild()
    with _launch_linux_worker(
        child.start, workload=True, watch=child.watch, read_status=child.status
    ) as worker:
        assert worker.receive(4, 0.05) is None
        assert worker.receive(4, 0.05) == b"read"
        assert worker.receive(4, 0.05) == b"y"
        assert worker.receive(4, 0.05) == b""
        assert worker.send(memoryview(b"member"), 0.05) is None
        assert worker.send(memoryview(b"member"), 0.05) == 6
        assert child.stdin.getvalue() == b"member"
        assert worker.rss_kib() == 257
        worker.close_input()
        assert child.stdin.closed
        assert worker.wait(0.05) == 0
    assert child.stdout.closed
    assert child.events == [
        ("start", ["--uci374"]),
        ("watch", selectors.EVENT_READ),
        ("watch", selectors.EVENT_WRITE),
        "status",
        ("wait", 0.05),
        ("unwatch", selectors.EVENT_WRITE),
        ("unwatch", selectors.EVENT_READ),
        ("wait", 2),
    ]


def test_startup_pipe_limits_scope_and_reaps_on_terminal_error():
    child = ScriptedChild()

    def missing_status(pid, limit):
        assert (pid, limit) == (17, 8193)
        raise FileNotFoundError

    with (
        pytest.raises(RuntimeError, match="worker input pipe unavailable"),
        _launch_linux_worker(
            child.start, watch=child.watch, read_status=missing_status
        ) as worker,
    ):
        assert child.stdin.closed
        assert worker.rss_kib() is None
        worker.send(memoryview(b"unavailable"), 0.05)
    assert child.stdout.closed
    assert child.events == [
        ("start", []),
        ("watch", selectors.EVENT_READ),
        ("unwatch", selectors.EVENT_READ),
        "kill",
        ("wait", 2),
    ]


def test_child_exchange_flushes_ready_before_one_workload():
    from sensor_gap_bench.worker import _exchange

    trace = []
    peaks = iter([256, 500])

    class RecordingSink(BytesIO):
        def flush(self):
            trace.append(("flush", len(self.getvalue())))

    sink = RecordingSink()

    def run_workload():
        trace.append(("run", len(sink.getvalue())))
        assert read_ready(sink.getvalue()) == 256
        return {"fit_ns": 13}

    _exchange(sink, lambda: next(peaks), run_workload=run_workload)
    assert json.loads(sink.getvalue()[READY_BYTES:]) == {
        "fit_ns": 13,
        "peak_rss_kib": 500,
    }
    assert trace == [
        ("flush", READY_BYTES),
        ("run", READY_BYTES),
        ("flush", len(sink.getvalue())),
    ]


def test_child_exchange_stops_after_short_workload_write():
    from sensor_gap_bench.worker import _exchange

    class ShortResult(BytesIO):
        def write(self, data):
            if len(data) == READY_BYTES:
                return super().write(data)
            return 0

    sink = ShortResult()
    with pytest.raises(OSError, match="incomplete worker measurement"):
        _exchange(sink, lambda: 256, run_workload=lambda: {"fit_ns": 13})
    assert len(sink.getvalue()) == READY_BYTES
