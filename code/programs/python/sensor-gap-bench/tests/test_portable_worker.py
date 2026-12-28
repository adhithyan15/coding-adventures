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
from sensor_gap_bench.worker_host import (
    _launch_linux_worker,
    _linux_identity,
    _watch_linux_pipe,
)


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


def test_workload_launch_without_required_input_reaps_child():
    child = ScriptedChild()
    child.stdin.close()
    child.stdin = None
    with (
        pytest.raises(RuntimeError, match="worker input pipe unavailable"),
        _launch_linux_worker(
            child.start, workload=True, watch=child.watch, read_status=child.status
        ),
    ):
        pytest.fail("workload accepted a missing input pipe")
    assert child.stdout.closed
    assert child.events == [
        ("start", ["--uci374"]),
        ("watch", selectors.EVENT_READ),
        ("unwatch", selectors.EVENT_READ),
        "kill",
        ("wait", 2),
    ]


def test_startup_without_input_can_close_and_reap_normally():
    child = ScriptedChild()
    child.stdin.close()
    child.stdin = None
    with _launch_linux_worker(
        child.start, watch=child.watch, read_status=child.status
    ) as worker:
        worker.close_input()
        assert worker.wait(0.05) == 0
    assert child.stdout.closed
    assert "kill" not in child.events


def test_pipe_readiness_may_become_stale_before_a_bounded_operation():
    class ContendedPipe(BytesIO):
        def read(self, size):
            assert size == 1
            raise BlockingIOError

        def write(self, data):
            assert data == b"x"
            raise BlockingIOError

    child = ScriptedChild()
    child.stdin.close()
    child.stdout.close()
    child.stdin = ContendedPipe()
    child.stdout = ContendedPipe()
    with _launch_linux_worker(
        child.start, workload=True, watch=child.watch, read_status=child.status
    ) as worker:
        assert worker.receive(1, 0.05) is None
        assert worker.receive(1, 0.05) is None
        assert worker.send(memoryview(b"x"), 0.05) is None
        assert worker.send(memoryview(b"x"), 0.05) is None
        assert worker.wait(0.05) == 0
    assert child.stdin.closed and child.stdout.closed


def test_child_exchange_flushes_ready_before_one_workload():
    from sensor_gap_bench.worker import _run_worker

    trace = []
    peaks = iter([256, 500])

    class RecordingSink(BytesIO):
        def flush(self):
            trace.append(("flush", len(self.getvalue())))

    sink = RecordingSink()

    def source():
        trace.append(("source", len(sink.getvalue())))
        return BytesIO(b"owned member")

    def run_workload(member, *, clock):
        trace.append(("run", len(sink.getvalue())))
        assert read_ready(sink.getvalue()) == 256
        assert (member, clock()) == (b"owned member", 27)
        return {"fit_ns": 13}

    _run_worker(
        workload=True,
        source=source,
        sink=sink,
        sample_peak_kib=lambda: next(peaks),
        clock=lambda: 27,
        workload_runner=run_workload,
    )
    assert json.loads(sink.getvalue()[READY_BYTES:]) == {
        "fit_ns": 13,
        "peak_rss_kib": 500,
    }
    assert trace == [
        ("flush", READY_BYTES),
        ("source", READY_BYTES),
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


def test_child_exchange_publishes_only_ready_without_workload():
    from sensor_gap_bench.worker import _run_worker, ready_record

    peak = iter([768])
    sink = BytesIO()
    _run_worker(
        workload=False,
        source=lambda: pytest.fail("startup read input"),
        sink=sink,
        sample_peak_kib=lambda: next(peak),
        clock=lambda: pytest.fail("startup ran the workload clock"),
        workload_runner=None,
    )
    assert sink.getvalue() == ready_record(768)


def test_worker_default_workload_authenticates_before_emitting_result():
    from sensor_gap_bench.worker import _run_worker, ready_record

    sink = BytesIO()
    with pytest.raises(ValueError, match="pinned canonical source"):
        _run_worker(
            workload=True,
            source=lambda: BytesIO(b"not the canonical member"),
            sink=sink,
            sample_peak_kib=lambda: 768,
            clock=lambda: 0,
            workload_runner=None,
        )
    assert sink.getvalue() == ready_record(768)


def test_pipe_wait_registers_nonblocking_descriptor_and_releases_on_error():
    trace = []

    class Descriptor:
        def fileno(self):
            return 77

    class Selector:
        def __enter__(self):
            trace.append("enter")
            return self

        def __exit__(self, *_):
            trace.append("release")

        def register(self, fd, events):
            trace.append(("register", fd, events))

        def select(self, timeout):
            trace.append(("wait", timeout))
            return [(77, selectors.EVENT_WRITE)] if timeout == 0.02 else []

    with (
        pytest.raises(TimeoutError, match="owned"),
        _watch_linux_pipe(
            Descriptor(),
            selectors.EVENT_WRITE,
            selector_factory=Selector,
            set_blocking=lambda fd, blocking: trace.append(("blocking", fd, blocking)),
        ) as ready,
    ):
        assert not ready(0.01)
        assert ready(0.02)
        raise TimeoutError("owned")
    assert trace == [
        ("blocking", 77, False),
        "enter",
        ("register", 77, selectors.EVENT_WRITE),
        ("wait", 0.01),
        ("wait", 0.02),
        "release",
    ]


def test_ready_write_failure_prevents_workload_execution():
    from sensor_gap_bench.worker import _exchange

    class ShortReady(BytesIO):
        def write(self, data):
            return super().write(data[:1])

    def workload():
        pytest.fail("workload entered without a complete ready record")

    with pytest.raises(OSError, match="incomplete worker ready"):
        _exchange(ShortReady(), lambda: 256, run_workload=workload)


def test_installed_identity_retains_distinct_startup_and_workload_scopes():
    startup = _linux_identity("observed-cpu", (3, 12, 10))
    workload = _linux_identity("observed-cpu", (3, 12, 10), build_version="0.1.0")
    assert startup == {
        "os": "linux",
        "architecture": "observed-cpu",
        "python_version": "3.12.10",
        "cpu_fallback": "unmeasured",
        "scope": "local OS and interpreter observation",
        "native_backend_import": "neural-framework/DenseNetwork/matrix/native",
        "build_identity": "unavailable",
    }
    assert workload == {
        "os": "linux",
        "architecture": "observed-cpu",
        "python_version": "3.12.10",
        "cpu_fallback": "unmeasured",
        "scope": "local OS, interpreter, and installed distribution metadata",
        "native_backend": "neural-framework/DenseNetwork/matrix/native",
        "distribution_version": "0.1.0",
    }


def test_worker_entry_rejects_unknown_mode_without_writing():
    from sensor_gap_bench.worker import main

    sink = BytesIO()
    assert main(("--unsupported",), sink=sink) == 1
    assert sink.getvalue() == b""


@pytest.mark.skipif(sys.platform == "linux", reason="unsupported-host refusal")
def test_non_linux_entries_reject_before_opening_or_launching(tmp_path, capsys):
    from sensor_gap_bench.cli import main as cli_main
    from sensor_gap_bench.worker import main as worker_main
    from sensor_gap_bench.worker_host import (
        installed_startup_probe,
        installed_workload_probe,
    )

    def fail_launch():
        pytest.fail("unsupported host launched a measurement worker")

    assert worker_main(("--uci374",)) == 1
    with pytest.raises(ValueError, match="unsupported startup"):
        installed_startup_probe(launch=fail_launch)
    with pytest.raises(ValueError, match="unsupported workload"):
        installed_workload_probe(b"owned bytes", launch=fail_launch)
    assert (
        cli_main(["measure", "uci374", "--member", str(tmp_path / "absent.csv")]) == 1
    )
    assert cli_main(["measure", "startup"]) == 1
    captured = capsys.readouterr()
    assert not captured.out
    assert captured.err == "sensor-gap-bench: measurement worker unavailable\n" * 2
