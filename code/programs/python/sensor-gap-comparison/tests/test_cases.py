"""Test the development diagnostic using owned signed errors only."""

from dataclasses import replace
from fractions import Fraction

import pytest
from coding_adventures_test_bootstrap.prng import SplitMix64

_SERIES = "uci374-indoor-v1"
_SEEDS = (7, 17, 27)
_STARTS = {
    "train": (
        (36, 3),
        (84, 12),
        (144, 36),
        (1812, 3),
        (1860, 12),
        (1920, 36),
        (3588, 3),
        (3636, 12),
        (3696, 36),
    ),
    "validation": (
        (5220, 3),
        (5268, 12),
        (5328, 36),
        (5844, 3),
        (5892, 12),
        (5952, 36),
        (6468, 3),
        (6516, 12),
        (6576, 36),
    ),
}


def _records(errors):
    from sensor_gap_comparison.cases import DevelopmentError

    return tuple(
        DevelopmentError(
            role,
            seed,
            (_SERIES, start, offset),
            errors(role, seed, horizon, start, offset),
        )
        for role, gaps in _STARTS.items()
        for seed in _SEEDS
        for start, horizon in gaps
        for offset in range(horizon)
    )


def _candidate(role, seed, horizon, start, offset):
    if role == "train":
        return -4
    if horizon == 36:
        return -1
    return {7: -4, 17: 2, 27: 4}[seed]


def _simple(*args):
    return -1


def _diagnose(candidate, simple, **options):
    from sensor_gap_comparison.cases import diagnose_development

    return diagnose_development(
        candidate,
        simple,
        simple_family=options.pop("simple_family", "neighbor-change"),
        **options,
    )


def test_paired_diagnostic_ranks_only_validation_with_shorter_tie_break():
    result = _diagnose(_records(_candidate), _records(_simple))
    assert result.validation_ranking == (3, 12, 36)
    assert result.selected_horizon == 3
    assert result.ineligible_reason is None
    assert (result.simple_family, result.simple_arm, result.failed_seeds) == (
        "neighbor-change",
        None,
        (),
    )

    train_3, train_12, train_36, dev_3, dev_12, dev_36 = result.horizons
    for row, expected_count in zip(result.horizons, (9, 36, 108) * 2, strict=True):
        assert row.expected_per_seed == expected_count
        assert row.paired_counts == tuple((seed, expected_count) for seed in _SEEDS)
    assert (train_3.role, train_3.horizon_steps) == ("train", 3)
    assert (dev_3.role, dev_3.horizon_steps) == ("validation", 3)
    for row in (train_3, train_12, train_36):
        assert row.metrics.candidate_bias_c == -4
        assert row.metrics.absolute_error_excess_c == 3
    for row in (dev_3, dev_12):
        assert row.metrics.candidate_bias_c == pytest.approx(2 / 3)
        assert row.metrics.simple_bias_c == -1
        assert row.metrics.candidate_mae_c == pytest.approx(10 / 3)
        assert row.metrics.simple_mae_c == 1
        assert row.metrics.candidate_p95_c == 4
        assert row.metrics.simple_p95_c == 1
        assert row.metrics.absolute_error_excess_c == pytest.approx(7 / 3)
    assert dev_36.metrics.absolute_error_excess_c == 0


def test_independent_scalar_oracle_for_same_seed_linear_errors():
    generator = SplitMix64(23814)
    candidate = _records(lambda *_: generator.bounded(129) / 8 - 8)
    simple = _records(lambda *_: generator.bounded(65) / 8 - 4)
    actual = _diagnose(candidate, simple, simple_family="linear", simple_arm="mixed")
    key_horizons = {
        (role, start): horizon
        for role, gaps in _STARTS.items()
        for start, horizon in gaps
    }

    def for_horizon(records, role, steps):
        return [
            Fraction(row.error_c)
            for row in records
            if row.role == role and key_horizons[row.role, row.key[1]] == steps
        ]

    ranked = []
    for result in actual.horizons:
        a = for_horizon(candidate, result.role, result.horizon_steps)
        b = for_horizon(simple, result.role, result.horizon_steps)
        count = len(a)
        rank = (19 * count + 19) // 20 - 1
        metrics = result.metrics
        assert metrics.candidate_bias_c == float(sum(a) / count)
        assert metrics.simple_bias_c == float(sum(b) / count)
        assert metrics.candidate_mae_c == float(sum(map(abs, a)) / count)
        assert metrics.simple_mae_c == float(sum(map(abs, b)) / count)
        assert metrics.candidate_p95_c == float(sorted(map(abs, a))[rank])
        assert metrics.simple_p95_c == float(sorted(map(abs, b))[rank])
        paired = sum(abs(left) - abs(right) for left, right in zip(a, b, strict=True))
        assert metrics.absolute_error_excess_c == float(paired / count)
        if result.role == "validation":
            ranked.append((-paired / count, result.horizon_steps))
    ranking = tuple(horizon for _, horizon in sorted(ranked))
    assert actual.validation_ranking == ranking
    assert actual.selected_horizon == ranking[0]



@pytest.mark.parametrize(
    "residual_sign", [1, -1, 0], ids=["positive", "negative", "zero"]
)
def test_paired_excess_preserves_small_signed_residuals(residual_sign):
    residual = Fraction(residual_sign, 2**48)
    small, large = (float(abs(residual)), -512.0, 0.0), (-512.0, 0.0, 0.0)
    candidate, simple = (large, small) if residual_sign < 0 else (small, large)

    def records(values):
        return _records(
            lambda role, _seed, horizon, _start, offset: (
                values[offset] if role == "validation" and horizon == 3 else 0.0
            )
        )

    result = _diagnose(
        records(candidate), records(simple), simple_family="linear", simple_arm="real"
    )
    expected = float(residual / 3)
    assert result.horizons[3].metrics.absolute_error_excess_c == expected
    assert result.selected_horizon == (3 if residual_sign > 0 else None)
    assert result.ineligible_reason == (
        None if residual_sign > 0 else "nonpositive-excess"
    )


def test_paired_excess_ranking_preserves_larger_small_positive_horizon():
    short_residual = Fraction(1, 2**51)
    middle_residual = Fraction(1, 2**47)

    def candidate(role, _seed, horizon, _start, offset):
        if role != "validation":
            return 0.0
        if horizon == 3 and offset == 0:
            return float(short_residual)
        if horizon == 12:
            return (float(middle_residual), -512.0)[offset] if offset < 2 else 0.0
        return 0.0

    def simple(role, _seed, horizon, _start, offset):
        return -512.0 if role == "validation" and horizon == 12 and offset == 0 else 0.0

    result = _diagnose(_records(candidate), _records(simple))
    assert result.selected_horizon == 12
    assert result.validation_ranking == (12, 3, 36)
    assert result.horizons[3].metrics.absolute_error_excess_c == float(
        short_residual / 3
    )
    assert result.horizons[4].metrics.absolute_error_excess_c == float(
        middle_residual / 12
    )


@pytest.mark.parametrize("missing_from", ["candidate", "simple", "both"])
def test_missing_key_reports_paired_coverage_and_prevents_selection(missing_from):
    candidate, simple = _records(_candidate), _records(_simple)
    if missing_from in ("candidate", "both"):
        candidate = candidate[1:]
    if missing_from in ("simple", "both"):
        simple = simple[1:]
    result = _diagnose(candidate, simple)
    assert (
        result.selected_horizon is None and result.ineligible_reason == "missing-keys"
    )
    assert result.horizons[0].paired_counts == ((7, 8), (17, 9), (27, 9))
    assert result.horizons[0].metrics is None
    assert result.validation_ranking == (3, 12, 36)


def test_explicit_failed_seed_keeps_coverage_and_prevents_selection():
    candidate = tuple(row for row in _records(_candidate) if row.seed != 17)
    result = _diagnose(candidate, _records(_simple), failed_seeds=(17,))
    assert result.failed_seeds == (17,)
    assert result.selected_horizon is None
    assert result.ineligible_reason == "failed-seed"
    assert result.validation_ranking == ()
    assert result.horizons[-1].paired_counts == ((7, 108), (17, 0), (27, 108))


@pytest.mark.parametrize("error", [-1.0, 0.0])
def test_no_positive_validation_excess_is_a_valid_result(error):
    candidate = _records(lambda role, *_: 9 if role == "train" else error)
    result = _diagnose(candidate, _records(_simple), simple_family="carry-forward")
    assert result.validation_ranking == (3, 12, 36)
    assert result.selected_horizon is None
    assert result.ineligible_reason == "nonpositive-excess"


@pytest.mark.parametrize(
    "options",
    [
        {"simple_family": "tanh4"},
        {"simple_family": "linear"},
        {"simple_family": "linear", "simple_arm": "test"},
        {"simple_family": "carry-forward", "simple_arm": "real"},
        {"failed_seeds": (27, 7)},
        {"failed_seeds": (7, 7)},
        {"failed_seeds": (1,)},
        {"failed_seeds": (7, 17, 27, 27)},
        {"failed_seeds": (True,)},
        {"failed_seeds": [7]},
        {"failed_seeds": (7,)},  # Failure cannot carry candidate records.
    ],
)
def test_invalid_lock_or_seed_evidence_is_rejected(options):
    with pytest.raises(ValueError):
        _diagnose(_records(_candidate), _records(_simple), **options)


@pytest.mark.parametrize(
    "changes",
    [
        {"role": "test"},
        {"role": "validation"},  # A TRAIN key relabeled as validation.
        {"seed": 8},
        {"seed": True},
        {"key": (_SERIES, 36)},
        {"key": ["uci374-indoor-v1", 36, 0]},
        {"key": ("other", 36, 0)},
        {"key": (_SERIES, True, 0)},
        {"key": (_SERIES, 36, True)},
        {"key": (_SERIES, 36, 3)},
        {"key": (_SERIES, 36, -1)},
        {"key": (_SERIES, 35, 0)},
        {"error_c": float("nan")},
        {"error_c": float("inf")},
        {"error_c": True},
        {"error_c": 1_001},
        {"error_c": 10**300},
    ],
)
def test_rejects_outside_schedule_and_invalid_error_fields(changes):
    candidate, simple = _records(_candidate), _records(_simple)
    with pytest.raises(ValueError):
        _diagnose((replace(candidate[0], **changes), *candidate[1:]), simple)


def test_rejects_swaps_duplicates_oversize_and_arbitrary_inputs():
    candidate, simple = _records(_candidate), _records(_simple)
    for invalid in (
        (candidate[1], candidate[0], *candidate[2:]),
        (candidate[0], *candidate[:-1]),
        (*candidate, candidate[-1]),
        list(candidate),
        (object(),),
    ):
        with pytest.raises(ValueError):
            _diagnose(invalid, simple)
    with pytest.raises(ValueError):
        _diagnose(candidate, (*simple, simple[-1]))


def test_shared_rule_cannot_change_between_comparison_seeds():
    candidate, simple = _records(_candidate), _records(_simple)
    row = replace(simple[153], error_c=-2)
    with pytest.raises(ValueError):
        _diagnose(candidate, (*simple[:153], row, *simple[154:]))
