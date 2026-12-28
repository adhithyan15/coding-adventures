"""Drive timing and numeric failure paths with an explicit clock."""

from __future__ import annotations

import math

import pytest
from test_bootstrap import shuffled

from sensor_gap_bench.measure import GapLane, _checked, paired_gap_latency


def test_pair_summary_uses_each_lanes_output_and_sorted_rank_38():
    timestamp = 0
    call_counts = [0, 0]

    def clock():
        return timestamp

    def lane(index, expected, durations):
        times = iter(durations)

        def invoke():
            nonlocal timestamp
            call_counts[index] += 1
            timestamp += next(times)
            return expected

        return GapLane(invoke, expected)

    baseline = lane(0, (8.0, 9.0), (3, 5, *range(1, 41)))
    candidate = lane(1, (6.0, 7.0), (4, 6, *range(140, 100, -1)))
    result = paired_gap_latency(baseline, candidate, clock=clock)
    assert result["pairs"] == 40
    assert result["batch_size"] == 1
    assert result["order_seed"] == 23807
    assert result["pair_order"].count("baseline-first") == 20
    assert result["pair_order"].count("candidate-first") == 20
    assert call_counts == [42, 42]
    assert result["baseline"] == {"p50_ns": 20.5, "p95_ns": 38}
    assert result["candidate"] == {"p50_ns": 120.5, "p95_ns": 138}
    assert result["includes_output_check"]


@pytest.mark.parametrize("clock_case", shuffled(23807, ["regress", "zero"]))
def test_regressing_and_zero_clock_fail_closed(clock_case):
    lane = GapLane(lambda: (1.0,), (1.0,))
    if clock_case == "regress":
        times = iter((2, 1))
        with pytest.raises(ValueError, match="nonregressing"):
            paired_gap_latency(lane, lane, clock=lambda: next(times))
    else:
        with pytest.raises(ValueError, match="calibration limit"):
            paired_gap_latency(lane, lane, clock=lambda: 0)


def test_drift_and_invalid_expected_values_produce_no_report():
    valid = GapLane(lambda: (1.0,), (1.0,))
    with pytest.raises(ValueError, match="output drift"):
        paired_gap_latency(valid, GapLane(lambda: (2.0,), (1.0,)), clock=lambda: 0)
    with pytest.raises(ValueError, match="output drift"):
        paired_gap_latency(valid, GapLane(lambda: (True,), (1.0,)), clock=lambda: 0)
    with pytest.raises(ValueError, match="invalid frozen lane output"):
        paired_gap_latency(
            valid, GapLane(lambda: (math.nan,), (math.nan,)), clock=lambda: 0
        )


def test_lane_rejects_batch_larger_than_one_gap_before_work():
    def unexpected():
        pytest.fail("lane invoked for multiple gaps")

    run = _checked(GapLane(unexpected, (1.0,)))
    with pytest.raises(ValueError, match="requires one whole gap"):
        run(2)
