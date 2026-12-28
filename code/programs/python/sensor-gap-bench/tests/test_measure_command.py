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
