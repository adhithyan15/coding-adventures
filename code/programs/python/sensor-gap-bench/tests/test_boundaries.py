"""Exercise size, source integrity and stream admission using bounded fakes."""

from __future__ import annotations

import io
import json
import math
import os
import stat
from contextlib import contextmanager

import pytest
from test_bootstrap import shuffled

from sensor_gap_bench.cli import main, run
from sensor_gap_bench.panel import run_synthetic, run_uci

_INPUT_LIMIT = 16 * 1024 * 1024
_OUTPUT_LIMIT = 256 * 1024
_MEMBER_BYTES = 11_979_363


class _Reader:
    def __init__(self, remaining):
        self.remaining = remaining
        self.requested = []
        self.transferred = 0

    def read(self, size):
        self.requested.append(size)
        chunk_size = min(self.remaining, size)
        self.remaining -= chunk_size
        self.transferred += chunk_size
        return b"x" * chunk_size


def _call(argv, loader, *, synth=lambda: {}, uci=lambda _: {}):
    output = []
    errors = []
    status = run(
        argv,
        open_member=loader,
        write_json=output.append,
        write_error=errors.append,
        synthetic_runner=synth,
        uci_runner=uci,
    )
    return status, output, errors


def _unexpected(_):
    raise AssertionError("input must not be opened")


_INVALID_ARGUMENTS = {
    "empty": [],
    "unknown": ["other"],
    "synthetic-extra": ["synthetic", "unexpected"],
    "uci-without-member": ["uci374"],
    "empty-member": ["uci374", "--member", ""],
    "two-members": ["uci374", "--member", "hidden", "--member", "another"],
}


@pytest.mark.parametrize("case", shuffled(23806, tuple(_INVALID_ARGUMENTS)))
def test_invalid_arguments_never_open_or_emit(case):
    argv = _INVALID_ARGUMENTS[case]
    status, output, errors = _call(argv, _unexpected)
    assert status == 2 and not output
    assert errors == ["sensor-gap-bench: expected synthetic or uci374 --member FILE\n"]


@pytest.mark.parametrize("size", [0, _INPUT_LIMIT, _INPUT_LIMIT + 1])
def test_stream_uses_one_file_and_at_most_one_sentinel(size):
    reader = _Reader(size)
    selected = []
    compared = []

    @contextmanager
    def load(path):
        selected.append(path)
        try:
            yield reader
        finally:
            selected.append("closed")

    def compare(data):
        assert selected == ["one-private-file", "closed"]
        compared.append(len(data))
        return {"observed_bytes": len(data)}

    status, output, errors = _call(
        ["uci374", "--member", "one-private-file"], load, uci=compare
    )
    assert selected == ["one-private-file", "closed"]
    assert 0 < min(reader.requested) <= max(reader.requested) <= 64 * 1024
    assert reader.transferred == size
    if size == _INPUT_LIMIT + 1:
        assert reader.requested[-1] == 1
        assert status == 1 and not output and not compared
        assert errors == ["sensor-gap-bench: unable to read member\n"]
    else:
        assert status == 0 and not errors and compared == [size]
        assert json.loads(output[0]) == {"observed_bytes": size}


def test_denials_and_inconsistent_readers_disclose_no_inputs():
    calls = []

    def denied(path):
        raise PermissionError(path)

    class InvalidReader:
        def read(self, size):
            return b"private" * size

    @contextmanager
    def invalid(path):
        yield InvalidReader()

    for bind in (denied, invalid):
        status, output, errors = _call(
            ["uci374", "--member", "private-name"], bind, uci=calls.append
        )
        assert status == 1 and not output and not calls
        assert errors == ["sensor-gap-bench: unable to read member\n"]


@pytest.mark.parametrize("size", [_MEMBER_BYTES - 1, _MEMBER_BYTES])
def test_actual_pinned_loader_rejects_before_factory(size):
    calls = []

    class Factory:
        def create(self, plan, seed):
            calls.append((plan, seed))
            raise AssertionError("changed member reached training")

    source = _Reader(size)

    @contextmanager
    def load(_):
        yield source

    status, output, errors = _call(
        ["uci374", "--member", "private-name"],
        load,
        uci=lambda data: run_uci(data, candidate_factory=Factory()),
    )
    assert status == 1 and not output and not calls
    assert errors == ["sensor-gap-bench: comparison failed\n"]


def test_exact_and_over_output_budget_and_nonfinite_values():
    overhead = len(b'{"fill":""}\n')
    exact = _OUTPUT_LIMIT - overhead
    status, output, errors = _call(
        ["synthetic"], _unexpected, synth=lambda: {"fill": "x" * exact}
    )
    assert status == 0 and not errors
    assert len(output) == 1 and len(output[0]) == _OUTPUT_LIMIT
    for invalid in ({"fill": "x" * (exact + 1)}, {"score": math.inf}, ["not-object"]):
        status, output, errors = _call(
            ["synthetic"], _unexpected, synth=lambda invalid=invalid: invalid
        )
        assert status == 1 and not output
        assert errors == ["sensor-gap-bench: comparison failed\n"]


def test_write_failure_never_retries_or_exposes_report():
    attempts = []
    errors = []

    def reject(payload):
        attempts.append(payload)
        raise BrokenPipeError("private-destination")

    status = run(
        ["synthetic"],
        open_member=_unexpected,
        write_json=reject,
        write_error=errors.append,
        synthetic_runner=lambda: {"example": "private"},
    )
    assert status == 1 and len(attempts) == 1
    assert errors == ["sensor-gap-bench: unable to write report\n"]


def test_failure_in_error_stream_preserves_nonzero_status():
    def reject(_):
        raise BrokenPipeError("private")

    assert run([], open_member=_unexpected, write_json=reject, write_error=reject) == 2


def test_no_eligible_network_retains_the_actual_negative_report():
    class Factory:
        def create(self, plan, seed):
            raise RuntimeError("private diagnostic")

    status, output, errors = _call(
        ["synthetic"],
        _unexpected,
        synth=lambda: run_synthetic(candidate_factory=Factory()),
    )
    assert status == 0 and not errors
    report = json.loads(output[0])
    assert report["locks"]["network_family"] is None
    assert all(attempt["status"] == "failed" for attempt in report["attempts"])
    assert len(report["attempts"]) == 9
    assert len(report["test_scores"]) == 1
    assert report["paired_test_mae_differences"] == []
    assert b"private diagnostic" not in output[0]


def test_host_open_admits_only_regular_files(tmp_path, capsys):
    missing = tmp_path / "private-missing.csv"
    regular = tmp_path / "private-short.csv"
    regular.write_bytes(b"not an accepted CSV")
    for path, reason in (
        (missing, "unable to read member"),
        (tmp_path, "unable to read member"),
        (regular, "comparison failed"),
    ):
        assert main(["uci374", "--member", str(path)]) == 1
        output = capsys.readouterr()
        assert output.out == ""
        assert output.err == f"sensor-gap-bench: {reason}\n"
    if not stat.S_ISREG(os.stat(os.devnull).st_mode):
        assert main(["uci374", "--member", os.devnull]) == 1
        output = capsys.readouterr()
        assert output.out == ""
        assert output.err == "sensor-gap-bench: unable to read member\n"


def test_public_main_returns_canonical_output(capsys):
    assert main(["synthetic"]) == 0
    emitted = capsys.readouterr()
    assert emitted.err == ""
    assert json.loads(emitted.out)["command"] == "synthetic"


def test_byte_reader_does_not_consume_after_first_eof():
    stream = io.BytesIO(b"x")

    @contextmanager
    def load(_):
        yield stream

    status, output, errors = _call(
        ["uci374", "--member", "one"], load, uci=lambda data: {"size": len(data)}
    )
    assert status == 0 and not errors and json.loads(output[0]) == {"size": 1}
