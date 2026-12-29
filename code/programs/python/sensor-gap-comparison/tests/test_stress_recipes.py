"""Paired stress recipe controls using owned development errors."""

import json
from dataclasses import replace
from hashlib import sha256

import pytest
from coding_adventures_test_bootstrap.prng import SplitMix64
from sensor_gap_task import (
    DropoutEvent,
    GeneratorConfig,
    HeatPulse,
    SplitAssignment,
    generate_fixture,
    mask_gap,
    task_manifest,
)
from test_cases import _records

from sensor_gap_comparison.cases import diagnose_development


def _diagnostic(selected=12, bias=-0.5, *, outcome=None):
    def errors(role, seed, horizon, start, offset):
        if role == "train":
            return bias if horizon == selected else 5
        if outcome == "nonpositive":
            return 1
        if outcome == "tie":
            return 2
        return 2 if horizon == selected else -0.5

    candidate = _records(errors)
    simple = _records(lambda *_: 1)
    if outcome == "missing":
        candidate = candidate[1:]
    failed = ()
    if outcome == "failed":
        candidate = tuple(row for row in candidate if row.seed != 17)
        failed = (17,)
    return diagnose_development(
        candidate, simple, simple_family="carry-forward", failed_seeds=failed
    )


def _produce(diagnostic):
    from sensor_gap_comparison.stress_recipes import produce_paired_stress_recipe

    return produce_paired_stress_recipe(diagnostic)


def _regenerate(group, member):
    return generate_fixture(
        GeneratorConfig(
            member["series_id"],
            group["seed"],
            group["rows_per_series"],
            tuple(group["temperature_offsets_millicelsius"]),
            tuple(group["humidity_offsets_millipercent"]),
            tuple(HeatPulse(*pulse) for pulse in member["pulses"]),
            group["noise_millicelsius"],
            tuple(DropoutEvent(*event) for event in group["dropout_events"]),
            group["t4_outage_threshold_millicelsius"],
        )
    )


def _units(values):
    return tuple(round(value * 1000) for value in values)


def _towards_zero(value, divisor):
    return (1 if value >= 0 else -1) * (abs(value) // divisor)


def _assert_paired_truth(group, members, start, magnitude):
    first, second = tuple(_regenerate(group, member) for member in members)
    assert first.source_id == members[0]["source_id"]
    assert second.source_id == members[1]["source_id"]
    assert first.source_id != second.source_id
    assert first.generator_version == second.generator_version == 1
    assert first.building_parameters == second.building_parameters
    assert len(first.rows) == len(second.rows) == 192
    assert (
        first.missingness
        == second.missingness
        == (
            (82, "RH_4"),
            (82, "T4"),
            (83, "RH_4"),
            (83, "T4"),
        )
    )
    base = tuple(
        20_000 + offset for offset in group["temperature_offsets_millicelsius"]
    )

    # Independent initial-state scalar check with the public PRNG.
    rng = SplitMix64(group["seed"])
    expected_temperatures = []
    expected_humidities = []
    for room in range(9):
        temp_noise = rng.bounded(61) - 30
        humidity_noise = rng.bounded(61) - 30
        expected_temperatures.append(base[room] + temp_noise)
        expected_humidities.append(
            50_000
            + group["humidity_offsets_millipercent"][room]
            - _towards_zero(temp_noise, 2)
            + humidity_noise
        )
    assert _units(first.truth_rows[0].temperatures_c) == tuple(expected_temperatures)
    assert _units(first.truth_rows[0].humidities_percent) == tuple(expected_humidities)

    for neutral, pulse in zip(
        first.truth_rows[:start], second.truth_rows[:start], strict=True
    ):
        assert neutral.temperatures_c == pulse.temperatures_c
        assert neutral.humidities_percent == pulse.humidities_percent
    before = _units(first.truth_rows[start].temperatures_c)
    after = _units(second.truth_rows[start].temperatures_c)
    assert tuple(
        stress - neutral for neutral, stress in zip(before, after, strict=True)
    ) == (
        0,
        0,
        0,
        0,
        magnitude,
        0,
        0,
        0,
        0,
    )
    expected = []
    for room in range(9):
        neighbor = (room + 1) % 9
        expected.append(
            _towards_zero(3 * (after[room] - base[room]), 4)
            - _towards_zero(3 * (before[room] - base[room]), 4)
            + _towards_zero(after[neighbor] - base[neighbor], 8)
            - _towards_zero(before[neighbor] - base[neighbor], 8)
        )
    next_neutral = _units(first.truth_rows[start + 1].temperatures_c)
    next_stress = _units(second.truth_rows[start + 1].temperatures_c)
    assert tuple(
        stress - neutral
        for neutral, stress in zip(next_neutral, next_stress, strict=True)
    ) == tuple(expected)
    assert expected[3] and expected[4]
    assert all(not delta for index, delta in enumerate(expected) if index not in (3, 4))

    if start == 84:
        for fixture in (first, second):
            assignment = SplitAssignment(
                fixture.series_id, group["role"], 0, 192, 36, 189
            )
            masked = mask_gap(
                fixture.rows, 84, 12, task_manifest(), assignment, fixture
            )
            assert masked.features[0].elapsed_steps == 3
            assert (
                masked.features[0].preceding_t4_c == fixture.rows[81].temperatures_c[3]
            )
            assert masked.label_available == (True,) * 12
    return first.building_parameters


@pytest.mark.parametrize(
    ("horizon", "bias", "start", "magnitude"),
    [
        (3, -0.5, 36, 1000),
        (12, 0.0, 84, 1000),
        (36, 0.25, 144, -1000),
    ],
)
def test_recipe_pins_groups_and_exact_pulse_truth(horizon, bias, start, magnitude):
    diagnostic = _diagnostic(horizon, bias)
    result = _produce(diagnostic)
    assert _produce(diagnostic) == result
    assert sha256(result.canonical_json).hexdigest() == result.sha256
    recipe = json.loads(result.canonical_json)
    assert 0 < len(result.canonical_json) <= 16_384
    assert result.canonical_json == json.dumps(
        recipe,
        sort_keys=True,
        separators=(",", ":"),
        ensure_ascii=True,
        allow_nan=False,
    ).encode("utf-8")
    assert set(recipe) == {
        "recipe_revision",
        "generator",
        "selection",
        "limits",
        "groups",
    }
    assert recipe["recipe_revision"] == 1
    assert recipe["generator"] == {"name": "sensor-gap-task", "version": 1}
    assert recipe["selection"] == {
        "horizon_steps": horizon,
        "gap_start_step": start,
        "pulse_millicelsius": magnitude,
    }
    assert recipe["limits"] == {
        "series": 6,
        "rows_per_series": 192,
        "total_rows": 1152,
        "event_records_per_series": 3,
        "event_step_applications_per_series": 5,
        "total_event_records": 15,
        "total_event_step_applications": 27,
        "recipe_bytes": 16384,
    }
    expected_groups = (
        ("train-4101", "train", 4101),
        ("validation-4102", "validation", 4102),
        ("validation-4103", "validation", 4103),
    )
    vectors = []
    ids = set()
    sources = set()
    direction = "positive" if magnitude > 0 else "negative"
    for group, (group_id, role, seed) in zip(
        recipe["groups"], expected_groups, strict=True
    ):
        assert (group["group_id"], group["role"], group["seed"]) == (
            group_id,
            role,
            seed,
        )
        assert group["rows_per_series"] == 192 and group["noise_millicelsius"] == 30
        assert group["dropout_events"] == [["T4", 82, 2], ["RH_4", 82, 2]]
        assert group["t4_outage_threshold_millicelsius"] is None
        neutral, stress = group["members"]
        for member, variant in ((neutral, "neutral"), (stress, "stress")):
            assert set(member) == {"variant", "series_id", "pulses", "source_id"}
            assert member["variant"] == variant
            assert (
                member["series_id"]
                == f"gap-stress-v1-h{horizon}-{direction}-{group_id}-{variant}"
            )
            ids.add(member["series_id"])
            sources.add(member["source_id"])
        assert neutral["pulses"] == []
        assert stress["pulses"] == [[4, start, 1, magnitude]]
        vectors.append(_assert_paired_truth(group, (neutral, stress), start, magnitude))
    assert len(set(vectors)) == 3 and len(ids) == len(sources) == 6


@pytest.mark.parametrize("outcome", ["failed", "missing", "nonpositive"])
def test_honest_ineligible_diagnostic_yields_no_recipe(outcome):
    assert _produce(_diagnostic(outcome=outcome)) is None


def test_validation_tie_keeps_shorter_horizon_and_selected_train_bias():
    diagnostic = _diagnostic(3, -0.25, outcome="tie")
    result = _produce(diagnostic)
    assert json.loads(result.canonical_json)["selection"] == {
        "horizon_steps": 3,
        "gap_start_step": 36,
        "pulse_millicelsius": 1000,
    }


@pytest.mark.parametrize(
    "change",
    [
        {"simple_family": "tanh4"},
        {"failed_seeds": (17,)},
        {"failed_seeds": (17, 17)},
        {"failed_seeds": (True,)},
        {"failed_seeds": [17]},
        {"failed_seeds": (7, 17, 27, 7)},
        {"validation_ranking": (3, 12, 36)},
        {"validation_ranking": (True, 12, 36)},
        {"validation_ranking": (12, 3, 36, 36)},
        {"validation_ranking": [12, 3, 36]},
        {"selected_horizon": 3},
        {"selected_horizon": True},
        {"ineligible_reason": "missing-keys"},
        {"ineligible_reason": object()},
    ],
)
def test_rejects_inconsistent_or_untyped_evidence(change):
    with pytest.raises(ValueError):
        _produce(replace(_diagnostic(), **change))


def test_rejects_wrong_horizon_order_and_coverage():
    diagnostic = _diagnostic()
    first, second, *rest = diagnostic.horizons
    for horizons in (
        [first, second, *rest],
        (first, second),
        (second, first, *rest),
        (object(), second, *rest),
        (replace(first, role="test"), second, *rest),
        (replace(first, horizon_steps=True), second, *rest),
        (replace(first, expected_per_seed=36), second, *rest),
        (replace(first, paired_counts=((7, 9), (17, 9), (27, 10))), second, *rest),
        (replace(first, paired_counts=((7, 9), (17, 8), (27, 9))), second, *rest),
        (replace(first, paired_counts=((7, 9), (7, 9), (27, 9))), second, *rest),
        (replace(first, paired_counts=((7, 9), (17, 9), [27, 9])), second, *rest),
        (replace(first, metrics=None), second, *rest),
    ):
        with pytest.raises(ValueError):
            _produce(replace(diagnostic, horizons=horizons))


@pytest.mark.parametrize(
    "change",
    [
        {"candidate_bias_c": float("nan")},
        {"candidate_bias_c": -1_001},
        {"simple_bias_c": True},
        {"simple_bias_c": 2},  # Magnitude cannot exceed simple MAE of 1.
        {"candidate_mae_c": -1},
        {"candidate_p95_c": float("inf")},
        {"absolute_error_excess_c": 10},
    ],
)
def test_rejects_nonfinite_or_inconsistent_diagnostic_metrics(change):
    diagnostic = _diagnostic()
    first, *remaining = diagnostic.horizons
    invalid = replace(first, metrics=replace(first.metrics, **change))
    with pytest.raises(ValueError):
        _produce(replace(diagnostic, horizons=(invalid, *remaining)))


def test_rejects_candidate_nearest_rank_p95_inconsistent_with_mae():
    diagnostic = _diagnostic()
    first, *remaining = diagnostic.horizons
    metrics = replace(
        first.metrics,
        candidate_bias_c=0.0,
        candidate_mae_c=0.1,
        candidate_p95_c=10.0,
        absolute_error_excess_c=0.1 - first.metrics.simple_mae_c,
    )
    invalid = replace(first, metrics=metrics)
    with pytest.raises(ValueError, match="nearest-rank p95"):
        _produce(replace(diagnostic, horizons=(invalid, *remaining)))


def test_rejects_simple_nearest_rank_p95_inconsistent_with_mae():
    diagnostic = _diagnostic()
    first, *remaining = diagnostic.horizons
    metrics = replace(
        first.metrics,
        simple_bias_c=0.0,
        simple_mae_c=0.1,
        simple_p95_c=10.0,
        absolute_error_excess_c=first.metrics.candidate_mae_c - 0.1,
    )
    invalid = replace(first, metrics=metrics)
    with pytest.raises(ValueError, match="nearest-rank p95"):
        _produce(replace(diagnostic, horizons=(invalid, *remaining)))


def test_accepts_genuine_metrics_and_exact_nearest_rank_p95_mae_boundary():
    diagnostic = _diagnostic()
    assert _produce(diagnostic) is not None

    first, *remaining = diagnostic.horizons
    sample_count = 3 * first.expected_per_seed
    rank = (19 * sample_count + 19) // 20
    p95_tail_count = sample_count - rank + 1
    p95 = 10.0
    boundary_mae = p95 * p95_tail_count / sample_count
    metrics = replace(
        first.metrics,
        candidate_bias_c=0.0,
        candidate_mae_c=boundary_mae,
        candidate_p95_c=p95,
        absolute_error_excess_c=boundary_mae - first.metrics.simple_mae_c,
    )
    boundary = replace(first, metrics=metrics)
    assert _produce(replace(diagnostic, horizons=(boundary, *remaining))) is not None


def test_rejects_candidate_mae_above_nearest_rank_upper_bound():
    diagnostic = _diagnostic()
    first, *remaining = diagnostic.horizons
    sample_count = 3 * first.expected_per_seed
    rank = (19 * sample_count + 19) // 20
    p95 = 0.1
    upper_mae = (rank * p95 + (sample_count - rank) * 1000.0) / sample_count
    candidate_mae = upper_mae + 1.0
    metrics = replace(
        first.metrics,
        candidate_bias_c=0.0,
        candidate_mae_c=candidate_mae,
        candidate_p95_c=p95,
        absolute_error_excess_c=candidate_mae - first.metrics.simple_mae_c,
    )
    invalid = replace(first, metrics=metrics)
    with pytest.raises(ValueError, match="nearest-rank p95"):
        _produce(replace(diagnostic, horizons=(invalid, *remaining)))


def test_rejects_simple_mae_above_nearest_rank_upper_bound():
    diagnostic = _diagnostic()
    first, *remaining = diagnostic.horizons
    sample_count = 3 * first.expected_per_seed
    rank = (19 * sample_count + 19) // 20
    p95 = 0.1
    upper_mae = (rank * p95 + (sample_count - rank) * 1000.0) / sample_count
    simple_mae = upper_mae + 1.0
    metrics = replace(
        first.metrics,
        simple_bias_c=0.0,
        simple_mae_c=simple_mae,
        simple_p95_c=p95,
        absolute_error_excess_c=first.metrics.candidate_mae_c - simple_mae,
    )
    invalid = replace(first, metrics=metrics)
    with pytest.raises(ValueError, match="nearest-rank p95"):
        _produce(replace(diagnostic, horizons=(invalid, *remaining)))


def test_accepts_attainable_nearest_rank_upper_mae_boundary():
    diagnostic = _diagnostic()
    first, *remaining = diagnostic.horizons
    sample_count = 3 * first.expected_per_seed
    rank = (19 * sample_count + 19) // 20
    p95 = 999.0
    upper_mae = (rank * p95 + (sample_count - rank) * 1000.0) / sample_count
    metrics = replace(
        first.metrics,
        candidate_bias_c=1000.0 / sample_count,
        candidate_mae_c=upper_mae,
        candidate_p95_c=p95,
        absolute_error_excess_c=upper_mae - first.metrics.simple_mae_c,
    )
    boundary = replace(first, metrics=metrics)
    assert _produce(replace(diagnostic, horizons=(boundary, *remaining))) is not None


def test_rejects_non_diagnostic_inputs():
    with pytest.raises(ValueError, match="diagnostic"):
        _produce(object())


@pytest.mark.parametrize("shared_family", ["carry-forward", "neighbor-change"])
@pytest.mark.parametrize("mae", [0.9, 11.0], ids=["below-lower", "above-upper"])
def test_rejects_shared_p95_mae_outside_key_count_bounds(shared_family, mae):
    diagnostic = _diagnostic()
    first, *remaining = diagnostic.horizons
    assert (first.role, first.horizon_steps, first.expected_per_seed) == ("train", 3, 9)
    metrics = replace(
        first.metrics,
        simple_bias_c=0.0,
        simple_mae_c=mae,
        simple_p95_c=10.0,
        absolute_error_excess_c=first.metrics.candidate_mae_c - mae,
    )
    invalid = replace(first, metrics=metrics)
    with pytest.raises(ValueError, match="nearest-rank p95"):
        _produce(
            replace(
                diagnostic,
                simple_family=shared_family,
                horizons=(invalid, *remaining),
            )
        )


@pytest.mark.parametrize(
    ("profile", "expected_mae"), [("lower", 20 / 27), ("upper", 11.0)]
)
def test_accepts_linear_p95_mae_from_distinct_seed_errors(profile, expected_mae):
    def candidate_error(role, seed, horizon, start, offset):
        return 2 if role == "validation" and horizon == 12 else 1

    def simple_error(role, seed, horizon, start, offset):
        if (role, horizon) != ("train", 3):
            return 1
        first_gap = (seed, start) == (7, 36)
        if profile == "lower":
            return 10 if first_gap and offset < 2 else 0
        return 37 if first_gap and offset == 0 else 10

    diagnostic = diagnose_development(
        _records(candidate_error),
        _records(simple_error),
        simple_family="linear",
        simple_arm="real",
    )
    first = diagnostic.horizons[0]
    assert (first.metrics.simple_p95_c, first.metrics.simple_mae_c) == (
        10,
        expected_mae,
    )
    assert _produce(diagnostic) is not None


@pytest.mark.parametrize("shared_family", ["carry-forward", "neighbor-change"])
@pytest.mark.parametrize("signed_error", [1.0, -1.0], ids=["positive", "negative"])
def test_shared_p95_and_mae_require_nonzero_bias_for_one_error(
    shared_family, signed_error
):
    def candidate_error(role, seed, horizon, start, offset):
        return 2 if (role, horizon) == ("validation", 12) else 1

    def simple_error(role, seed, horizon, start, offset):
        if (role, horizon) != ("train", 3):
            return 1
        return signed_error if (start, offset) == (36, 0) else 0

    diagnostic = diagnose_development(
        _records(candidate_error),
        _records(simple_error),
        simple_family=shared_family,
    )
    first, *remaining = diagnostic.horizons
    assert (first.role, first.horizon_steps, first.expected_per_seed) == ("train", 3, 9)
    assert first.metrics.simple_p95_c == 1.0
    assert first.metrics.simple_mae_c == 1 / 9
    assert first.metrics.simple_bias_c == signed_error / 9
    genuine = _produce(diagnostic)
    assert genuine is not None

    def with_bias(bias):
        metrics = replace(first.metrics, simple_bias_c=bias)
        return replace(
            diagnostic, horizons=(replace(first, metrics=metrics), *remaining)
        )

    rounded_bias = first.metrics.simple_bias_c - signed_error * 0.5e-12
    assert _produce(with_bias(rounded_bias)) == genuine
    with pytest.raises(
        ValueError, match="signed bias is inconsistent with nearest-rank p95"
    ):
        _produce(with_bias(0.0))
