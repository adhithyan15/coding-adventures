"""Public command checks for the explicit measurement boundary."""

from sensor_gap_bench.cli import run


def test_measure_without_worker_fails_before_acquiring_member():
    def open_member(_):
        raise AssertionError("unbound measure command requested a member")

    messages = []
    status = run(
        ["measure", "uci374", "--member", "private-member"],
        open_member=open_member,
        write_json=lambda _: messages.append("unexpected-report"),
        write_error=messages.append,
    )
    assert status == 1
    assert messages == ["sensor-gap-bench: measurement worker unavailable\n"]


def test_measure_with_injected_worker_reads_one_member_and_calls_it_once():
    from contextlib import contextmanager
    from io import BytesIO

    input_paths, received, stdout, stderr = [], [], [], []

    @contextmanager
    def open_member(path):
        input_paths.append(path)
        yield BytesIO(b"owned fixture")

    def measure(member):
        received.append(member)
        return {"kind": "scripted"}

    status = run(
        ["measure", "uci374", "--member", "chosen-member"],
        open_member=open_member,
        write_json=stdout.append,
        write_error=stderr.append,
        measure_runner=measure,
    )
    assert status == 0
    assert input_paths == ["chosen-member"]
    assert received == [b"owned fixture"]
    assert stdout == [b'{"kind":"scripted"}\n']
    assert not stderr


def test_incomplete_measure_arguments_fail_before_acquiring_input():
    def unexpected(_):
        raise AssertionError("invalid measure command touched input/output")

    stderr = []
    assert (
        run(
            ["measure", "uci374", "--member", ""],
            open_member=unexpected,
            write_json=unexpected,
            write_error=stderr.append,
        )
        == 2
    )
    assert stderr == ["sensor-gap-bench: expected measure uci374 --member FILE\n"]


def test_startup_without_binding_fails_without_touching_member():
    def forbidden(_):
        raise AssertionError("startup touched an input or emitted a report")

    stderr = []
    assert (
        run(
            ["measure", "startup"],
            open_member=forbidden,
            write_json=forbidden,
            write_error=stderr.append,
        )
        == 1
    )
    assert stderr == ["sensor-gap-bench: measurement worker unavailable\n"]


def test_startup_emits_one_complete_report_without_opening_member():
    def no_member(_):
        raise AssertionError("startup requested a file")

    stdout, stderr = [], []
    assert (
        run(
            ["measure", "startup"],
            open_member=no_member,
            write_json=stdout.append,
            write_error=stderr.append,
            startup_runner=lambda: {"startup_ns": 55},
        )
        == 0
    )
    assert stdout == [b'{"startup_ns":55}\n']
    assert not stderr
