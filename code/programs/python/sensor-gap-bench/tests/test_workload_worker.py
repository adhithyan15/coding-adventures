"""Verify the bounded workload exchange independently of model computation."""

from __future__ import annotations

import itertools
import subprocess
import sys
import time
from collections import deque
from contextlib import contextmanager

import pytest

from sensor_gap_bench.worker import WORKLOAD_RESULT_BYTES, encode_workload, ready_record
from sensor_gap_bench.worker_host import (
    _launch_linux_worker,
    installed_workload_probe,
    observe_workload,
)


def _payload(**changes):
    return {
        "fit_ns": 100,
        "first_inference_ns": 7,
        "peak_rss_kib": 512,
        "warm_lanes": {"preprocessing": {}, "prediction": {}, "end_to_end": {}},
        **changes,
    }


class _Wire:
    def __init__(self, incoming, *, rss=10, status=0, writes=(), wait_once=False):
        self.incoming = deque(incoming)
        self.writes = deque(writes)
        self.rss = rss
        self.status = status
        self.wait_once = wait_once
        self.trace = []

    @contextmanager
    def launch(self):
        self.trace.append("launch")
        try:
            yield self
        finally:
            self.trace.append("cleanup")

    def receive(self, extent, timeout_s):
        assert 0 < timeout_s <= 0.05
        assert 0 < extent <= WORKLOAD_RESULT_BYTES + 1
        self.trace.append(("read", extent))
        return self.incoming.popleft()

    def send(self, data, timeout_s):
        assert 0 < timeout_s <= 0.05
        self.trace.append(("write", bytes(data)))
        return self.writes.popleft() if self.writes else len(data)

    def close_input(self):
        self.trace.append("close-input")

    def rss_kib(self):
        return self.rss

    def wait(self, timeout_s):
        assert 0 < timeout_s <= 0.05
        self.trace.append("wait")
        if self.wait_once:
            self.wait_once = False
            raise subprocess.TimeoutExpired("fixed worker", timeout_s)
        return self.status


def _clock():
    return itertools.count(100, 10).__next__


def test_full_exchange_times_ready_before_member_and_checks_exit():
    ready = ready_record(256)
    result = encode_workload(_payload())
    wire = _Wire(
        [None, ready[:4], ready[4:], result[:2], result[2:], b""],
        writes=(None, 2),
        wait_once=True,
    )
    report = observe_workload(b"member", wire.launch, clock=_clock())
    assert report["command"] == "measure uci374"
    assert report["startup_ns"] == 40
    assert report["fit_ns"] == 100
    assert report["first_inference_ns"] == 7
    assert report["peak_rss_bytes"] == 512 * 1024
    assert wire.trace == [
        "launch",
        ("read", 12),
        ("read", 12),
        ("read", 8),
        ("write", b"member"),
        ("write", b"member"),
        ("write", b"mber"),
        "close-input",
        ("read", WORKLOAD_RESULT_BYTES + 1),
        ("read", WORKLOAD_RESULT_BYTES - 1),
        ("read", WORKLOAD_RESULT_BYTES - len(result) + 1),
        "wait",
        "wait",
        "cleanup",
    ]


@pytest.mark.parametrize(
    ("chunks", "message"),
    [
        ([b""], "ready extent"),
        ([b"RDY1", b""], "ready extent"),
        ([b"x" * 13], "invalid worker receive"),
        ([ready_record(256), b"x" * (WORKLOAD_RESULT_BYTES + 1)], "oversized"),
        ([ready_record(256), b"null\n", b""], "report must be an object"),
        ([ready_record(256), b" {}\n", b""], "canonical JSON"),
        (
            [ready_record(256), encode_workload(_payload(peak_rss_kib=4)), b""],
            "RSS regressed",
        ),
        ([ready_record(256), encode_workload(_payload(fit_ns=True)), b""], "duration"),
        (
            [ready_record(256), encode_workload(_payload(first_inference_ns=0)), b""],
            "duration",
        ),
        (
            [ready_record(256), encode_workload(_payload(warm_lanes={})), b""],
            "warm lanes",
        ),
    ],
)
def test_rejects_incomplete_or_malformed_result_without_leaking_process(
    chunks, message
):
    wire = _Wire(chunks)
    with pytest.raises(ValueError, match=message):
        observe_workload(b"member", wire.launch, clock=_clock())
    assert wire.trace[-1] == "cleanup"


def test_rejects_invalid_send_and_wait_failure():
    response = [ready_record(256), encode_workload(_payload()), b""]
    for sent in (False, 0, 7):
        wire = _Wire(response, writes=[sent])
        with pytest.raises(ValueError, match="invalid worker send"):
            observe_workload(b"member", wire.launch, clock=_clock())
        assert wire.trace[-1] == "cleanup"
    wire = _Wire(response, status=2)
    with pytest.raises(ValueError, match="exited unsuccessfully"):
        observe_workload(b"member", wire.launch, clock=_clock())
    assert wire.trace[-1] == "cleanup"


def test_budget_clock_and_limits_cover_both_directions():
    for kwargs, message in [
        ({"member": b""}, "input bound"),
        ({"member": bytearray(b"member")}, "input bound"),
        ({"timeout_ns": False}, "deadline"),
        ({"rss_cap_bytes": 0}, "budget"),
        ({"clock": lambda: -1}, "invalid workload clock"),
    ]:
        wire = _Wire(())
        settings = {"member": b"member", "clock": _clock(), **kwargs}
        with pytest.raises(ValueError, match=message):
            observe_workload(launch=wire.launch, **settings)
        assert not wire.trace
    wire = _Wire([ready_record(1)])
    with pytest.raises(ValueError, match="positive"):
        observe_workload(b"member", wire.launch, clock=lambda: 2)
    wire = _Wire([ready_record(1)], writes=(None,))
    ticks = iter((100, 110, 120, 130, 140, 141))
    with pytest.raises(TimeoutError, match="idle poll"):
        observe_workload(b"member", wire.launch, clock=ticks.__next__, timeout_ns=50)
    assert wire.trace[-1] == "cleanup"
    wire = _Wire([ready_record(256)], rss=256)
    with pytest.raises(ValueError, match="exceeded RSS"):
        observe_workload(
            b"member", wire.launch, clock=_clock(), rss_cap_bytes=200 * 1024
        )
    assert wire.trace[-1] == "cleanup"
    wire = _Wire([ready_record(256), encode_workload(_payload()), b""])
    with pytest.raises(ValueError, match="exceeded RSS"):
        observe_workload(
            b"member", wire.launch, clock=_clock(), rss_cap_bytes=400 * 1024
        )
    with pytest.raises(ValueError, match="wire bound"):
        encode_workload({"big": "a" * WORKLOAD_RESULT_BYTES})


@pytest.mark.skipif(sys.platform != "linux", reason="Linux worker process adapter")
def test_installed_adapter_transfers_input_and_reaps_real_fixed_child():
    member = b"canonical bytes for the local adapter oracle"
    response = ready_record(1024)
    payload = encode_workload(_payload(peak_rss_kib=2048))
    source = (
        "import sys; "
        f"sys.stdout.buffer.write({response!r}); sys.stdout.flush(); "
        f"assert sys.stdin.buffer.read() == {member!r}; "
        f"sys.stdout.buffer.write({payload!r}); sys.stdout.flush()"
    )
    children = []

    def start(argv, **kwargs):
        assert argv == [
            sys.executable,
            "-I",
            "-m",
            "sensor_gap_bench.worker",
            "--uci374",
        ]
        assert kwargs["shell"] is False and kwargs["env"] == {}
        child = subprocess.Popen([sys.executable, "-I", "-c", source], **kwargs)
        children.append(child)
        return child

    def launch():
        return _launch_linux_worker(start, workload=True)

    report = installed_workload_probe(member, launch=launch, clock=time.monotonic_ns)
    assert report["startup_ns"] > 0
    assert report["peak_rss_bytes"] == 2048 * 1024
    assert report["observed_host"]["os"] == "linux"
    assert children[0].returncode == 0
    assert children[0].stdin.closed and children[0].stdout.closed


@pytest.mark.skipif(sys.platform != "linux", reason="Linux worker kernel RSS")
def test_workload_worker_reports_ready_then_reads_and_writes_once():
    from io import BytesIO

    from sensor_gap_bench.worker import READY_BYTES, main, read_ready

    sink = BytesIO()

    def measure(member, *, clock):
        assert member == b"selected bytes"
        assert read_ready(sink.getvalue()) > 0
        assert clock() > 0
        return _payload()

    assert (
        main(
            ("--uci374",),
            source=BytesIO(b"selected bytes"),
            sink=sink,
            workload_runner=measure,
        )
        == 0
    )
    data = sink.getvalue()
    warm = data[READY_BYTES:]
    assert read_ready(data[:READY_BYTES]) > 0
    assert b'"fit_ns":100' in warm
    assert b'"peak_rss_kib":' in warm
    assert len(warm.splitlines()) == 1
    assert main(("--unsigned",), sink=sink) == 1
    assert sink.getvalue() == data


@pytest.mark.skipif(sys.platform != "linux", reason="Linux worker kernel RSS")
def test_short_workload_response_write_is_an_explicit_failure():
    from io import BytesIO

    from sensor_gap_bench.worker import READY_BYTES, main

    class ShortWrite(BytesIO):
        def write(self, data):
            return super().write(data) if len(data) == READY_BYTES else 0

    sink = ShortWrite()
    with pytest.raises(OSError, match="incomplete worker measurement"):
        main(
            ("--uci374",),
            source=BytesIO(b"member"),
            sink=sink,
            workload_runner=lambda member, *, clock: _payload(),
        )
    assert len(sink.getvalue()) == READY_BYTES


def test_omitted_restore_and_empty_warm_lanes_cannot_pass_as_a_measurement():
    report = _payload(warm_lanes={"preprocessing": [], "prediction": {}, "end_to_end": {}})
    report.pop("restore_ns", None)
    worker = _Wire([ready_record(256), encode_workload(report), b""])
    with pytest.raises(ValueError, match="measurement"):
        observe_workload(b"member", worker.launch, clock=_clock())
    assert worker.trace[-1] == "cleanup"


def test_rss_is_never_sampled_after_direct_child_is_reaped():
    class ExitedWire(_Wire):
        reaped = False

        def wait(self, timeout_s):
            result = super().wait(timeout_s)
            self.reaped = True
            return result

        def rss_kib(self):
            assert not self.reaped, "sample after direct child reap"
            return super().rss_kib()

    worker = ExitedWire([ready_record(256), encode_workload(_payload()), b""])
    assert observe_workload(b"member", worker.launch, clock=_clock())["fit_ns"] == 100
