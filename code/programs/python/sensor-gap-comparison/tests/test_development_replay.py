"""Native development replay controls using fabricated observations and weights."""

import gc
import math
import sys
from dataclasses import replace
from statistics import median

import pytest
from sensor_gap_baseline import FeatureScaler
from sensor_gap_task import SensorRow
from test_development_projection import _STARTS, _pin
from test_replay_inputs import (
    _encode,
    _independent_pins,
    _owned_document,
    _owned_inputs,
    _slot,
)

_SERIES = "uci374-indoor-v1"
_SEEDS = (7, 17, 27)
_ROOM_INDICES = (0, 1, 2, 4, 6, 7, 8)


@pytest.fixture(scope="module")
def owned_prefix():
    # Deliberately separate humidity changes from temperature changes.
    # The artificial dropout affects only the context of the first 84 gap.
    return tuple(
        SensorRow(
            _SERIES,
            step,
            tuple(
                None
                if room == 5 or (room == 3 and step in (82, 83))
                else 20 + step / 8192
                if room == 3
                else 18 + room / 8 + step % 16 / 8
                for room in range(9)
            ),
            tuple(
                None
                if room == 5 or (room == 3 and step in (82, 83))
                else 45 + room / 4 + step % 16 / 2
                for room in range(9)
            ),
        )
        for step in range(6912)
    )


def _inputs(prefix, family="neighbor-change", arm=None):
    inputs = _owned_inputs(family, arm)
    checkpoints = []
    for record in inputs.checkpoints:
        toy = _owned_document(record.family, 0)
        if record.family == "tanh4":
            toy["layers"][0]["weights"][1][0] = 0.125
            toy["layers"][1]["weights"][0][0] = 2.0
            toy["layers"][1]["biases"][0] = record.seed / 100
        else:
            toy["layers"][0]["weights"][1][0] = -0.125
            toy["layers"][0]["biases"][0] = record.seed / 200
        checkpoints.append(replace(record, slot=_slot(_encode(toy))))
    scalers = tuple(
        replace(
            record,
            scaler=FeatureScaler(
                (0.0, 1.0 if record.arm == "real" else 3.0, *(0.0,) * 6),
                (1.0, 2.0 if record.arm == "real" else 4.0, *(1.0,) * 6),
            ),
        )
        for record in inputs.scalers
    )
    return replace(
        inputs, prefix=_pin(prefix), checkpoints=tuple(checkpoints), scalers=scalers
    )


def _replay(prefix, inputs, pins):
    from sensor_gap_comparison.development_replay import replay_development_prefix

    return replay_development_prefix(prefix, inputs, pins)


def _with_checkpoint(inputs, family, seed, update):
    records = []
    for record in inputs.checkpoints:
        if (record.family, record.seed) == (family, seed):
            document = _owned_document(family, 0)
            update(document)
            record = replace(record, slot=_slot(_encode(document)))
        records.append(record)
    return replace(inputs, checkpoints=tuple(records))


def _scalar_oracle(rows, family, arm):
    pairs = {}
    learned = {}
    for role, _, start, length in _STARTS:
        anchor_step = next(
            step
            for step in range(start - 1, start - 37, -1)
            if rows[step].temperatures_c[3] is not None
        )
        anchor = rows[anchor_step].temperatures_c[3]
        for step in range(start, start + length):
            observed = rows[step]
            target = observed.temperatures_c[3]
            elapsed = step - anchor_step
            differences = [
                observed.temperatures_c[room] - rows[anchor_step].temperatures_c[room]
                for room in _ROOM_INDICES
                if observed.temperatures_c[room] is not None
                and rows[anchor_step].temperatures_c[room] is not None
            ]
            for seed in _SEEDS:
                candidate = anchor + 2.0 * math.tanh((elapsed - 1) / 16) + seed / 100
                if family == "linear":
                    normalized = (
                        (elapsed - 1) / 2 if arm == "real" else (elapsed - 3) / 4
                    )
                    simple = anchor - normalized / 8 + seed / 200
                    learned.setdefault(("linear", arm, seed, role), []).append(
                        simple - target
                    )
                else:
                    change = (
                        median(differences)
                        if family == "neighbor-change" and differences
                        else 0
                    )
                    simple = anchor + change
                pairs.setdefault((role, length), []).append(
                    (candidate - target, simple - target)
                )
                learned.setdefault(("tanh4", "real", seed, role), []).append(
                    candidate - target
                )
    return pairs, learned


@pytest.mark.parametrize(
    ("family", "arm"),
    [
        ("carry-forward", None),
        ("neighbor-change", None),
        ("linear", "real"),
        ("linear", "synthetic"),
        ("linear", "mixed"),
    ],
)
def test_owned_native_replay_matches_independent_scalar_oracle(
    owned_prefix, family, arm
):
    inputs = _inputs(owned_prefix, family, arm)
    pins = _independent_pins(inputs)
    result = _replay(owned_prefix, inputs, pins)
    expected_pairs, learned = _scalar_oracle(owned_prefix, family, arm)
    assert result.prefix == pins.prefix
    assert result.diagnostic.simple_family == family
    assert result.diagnostic.simple_arm == arm
    assert result.diagnostic.failed_seeds == ()
    assert len(result.learned_seeds) == (6 if family == "linear" else 3)
    ranking = []
    for record in result.diagnostic.horizons:
        pairs = expected_pairs[record.role, record.horizon_steps]
        a, b = zip(*pairs, strict=True)
        count = len(pairs)
        rank = math.ceil(count * 0.95) - 1
        metrics = record.metrics
        assert record.paired_counts == tuple(
            (seed, record.expected_per_seed) for seed in _SEEDS
        )
        assert metrics.candidate_bias_c == pytest.approx(math.fsum(a) / count)
        assert metrics.simple_bias_c == pytest.approx(math.fsum(b) / count)
        assert metrics.candidate_mae_c == pytest.approx(math.fsum(map(abs, a)) / count)
        assert metrics.simple_mae_c == pytest.approx(math.fsum(map(abs, b)) / count)
        assert metrics.candidate_p95_c == pytest.approx(sorted(map(abs, a))[rank])
        assert metrics.simple_p95_c == pytest.approx(sorted(map(abs, b))[rank])
        excess = math.fsum(abs(x) - abs(y) for x, y in pairs) / count
        assert metrics.absolute_error_excess_c == pytest.approx(excess)
        if record.role == "validation":
            ranking.append((-excess, record.horizon_steps))
    assert result.diagnostic.validation_ranking == tuple(
        length for _, length in sorted(ranking)
    )
    expected_learned = [("tanh4", "real", seed) for seed in _SEEDS]
    if family == "linear":
        expected_learned += [("linear", arm, seed) for seed in _SEEDS]
    assert [
        (row.family, row.arm, row.seed) for row in result.learned_seeds
    ] == expected_learned
    for row in result.learned_seeds:
        assert (row.step, row.train_count, row.validation_count) == (256, 153, 153)
        assert row.failure_stage is None
        key = (row.family, row.arm, row.seed)
        assert row.train_mae_c == pytest.approx(
            math.fsum(map(abs, learned[*key, "train"])) / 153
        )
        assert row.validation_mae_c == pytest.approx(
            math.fsum(map(abs, learned[*key, "validation"])) / 153
        )


def test_neighbor_fallback_matches_unchanged_owned_v1_rule(owned_prefix):
    row = owned_prefix[84]
    updated = replace(
        row,
        temperatures_c=tuple(
            None if room in _ROOM_INDICES else value
            for room, value in enumerate(row.temperatures_c)
        ),
    )
    prefix = (*owned_prefix[:84], updated, *owned_prefix[85:])
    inputs = _inputs(prefix)
    result = _replay(prefix, inputs, _independent_pins(inputs))
    expected, _ = _scalar_oracle(prefix, "neighbor-change", None)
    group = expected["train", 12]
    # Step 84 is first in each seed for the first train block.
    assert group[0][1] == prefix[81].temperatures_c[3] - prefix[84].temperatures_c[3]
    train_12 = result.diagnostic.horizons[1]
    assert train_12.metrics.simple_mae_c == pytest.approx(
        math.fsum(abs(simple) for _, simple in group) / len(group)
    )


def test_numeric_scaler_failure_excludes_each_affected_seed(owned_prefix):
    inputs = _inputs(owned_prefix)
    tiny = FeatureScaler((0.0,) * 8, (sys.float_info.min,) * 8)
    inputs = replace(inputs, scalers=(replace(inputs.scalers[0], scaler=tiny),))
    result = _replay(owned_prefix, inputs, _independent_pins(inputs))
    assert result.diagnostic.failed_seeds == _SEEDS
    assert result.diagnostic.ineligible_reason == "failed-seed"
    assert result.diagnostic.selected_horizon is None
    for row in result.learned_seeds:
        assert row.failure_stage == "scaler"
        assert row.train_count == row.validation_count == 0
        assert row.train_mae_c is row.validation_mae_c is None


def test_native_overflow_invalidates_only_the_affected_seed(owned_prefix):
    def overflow(document):
        document["layers"][0]["weights"][1][0] = sys.float_info.max

    inputs = _with_checkpoint(_inputs(owned_prefix), "tanh4", 7, overflow)
    result = _replay(owned_prefix, inputs, _independent_pins(inputs))
    assert result.diagnostic.failed_seeds == (7,)
    assert result.learned_seeds[0].failure_stage == "prediction"
    assert all(row.failure_stage is None for row in result.learned_seeds[1:])
    assert result.diagnostic.horizons[0].paired_counts == ((7, 0), (17, 9), (27, 9))


def test_failed_locked_linear_seed_removes_its_otherwise_valid_tanh_pairs(owned_prefix):
    def high_residual(document):
        document["layers"][0]["biases"][0] = 2000.0

    inputs = _with_checkpoint(
        _inputs(owned_prefix, "linear", "mixed"), "linear", 17, high_residual
    )
    result = _replay(owned_prefix, inputs, _independent_pins(inputs))
    assert result.diagnostic.failed_seeds == (17,)
    assert result.diagnostic.ineligible_reason == "failed-seed"
    assert result.diagnostic.selected_horizon is None
    assert result.learned_seeds[1].train_count == 153
    assert result.learned_seeds[4].failure_stage == "error-bound"
    assert result.diagnostic.horizons[0].paired_counts == ((7, 9), (17, 0), (27, 9))


def test_invalid_admission_or_unverified_prefix_is_refused(owned_prefix):
    inputs = _inputs(owned_prefix)
    pins = _independent_pins(inputs)
    with pytest.raises(ValueError, match="identity"):
        _replay(owned_prefix, inputs, replace(pins, lock_sha256="0" * 64))
    with pytest.raises(ValueError, match="6912"):
        _replay((*owned_prefix, object()), inputs, pins)
    row = owned_prefix[-1]
    changed = replace(row, temperatures_c=(33.0, *row.temperatures_c[1:]))
    with pytest.raises(ValueError, match="digest"):
        _replay((*owned_prefix[:-1], changed), inputs, pins)


def test_unavailable_projected_rows_do_not_shift_exact_native_or_shared_keys():
    from sensor_gap_baseline import ProjectedGap

    from sensor_gap_comparison.development_projection import (
        DevelopmentWindow,
        DevelopmentWindowLabels,
    )
    from sensor_gap_comparison.development_replay import (
        _native_errors,
        _prepare_native_inputs,
        _restore_native_model,
        _shared_errors,
    )

    inputs = _owned_inputs()
    record, scaler = inputs.checkpoints[0], inputs.scalers[0].scaler
    model = _restore_native_model(record)
    labels = DevelopmentWindowLabels("train", 36, (20.0, 20.0, 20.0))

    empty = DevelopmentWindow("train", 0, 36, 3, 35, ProjectedGap("train", (None,) * 3))
    pair = ((empty, labels),)
    prepared = _prepare_native_inputs(pair, scaler)
    assert _native_errors(model, record.seed, prepared) == ((), None)
    assert _shared_errors(pair, "carry-forward") == ()

    row = (19.0, 1.0, 0.25, 0.0, 0.0, 0.0, 0.0, 0.0)
    partial = replace(empty, features=ProjectedGap("train", (row, None, row)))
    pair = ((partial, labels),)
    native, failure = _native_errors(
        model, record.seed, _prepare_native_inputs(pair, scaler)
    )
    shared = _shared_errors(pair, "neighbor-change")
    assert failure is None
    assert tuple(item.key for item in native) == ((_SERIES, 36, 0), (_SERIES, 36, 2))
    assert len(shared) == 6 and {item.key for item in shared} == {
        item.key for item in native
    }


def test_label_key_and_native_step_invariants_raise_instead_of_marking_lane_failure():
    from neural_framework import DenseNetwork
    from sensor_gap_baseline import ProjectedGap

    from sensor_gap_comparison.development_projection import (
        DevelopmentProjection,
        DevelopmentWindow,
        DevelopmentWindowLabels,
    )
    from sensor_gap_comparison.development_replay import (
        _paired_windows,
        _require_step_256,
    )

    inputs = _owned_inputs()
    window = DevelopmentWindow(
        "train", 0, 36, 3, 35, ProjectedGap("train", (None,) * 3)
    )
    projection = DevelopmentProjection(
        inputs.prefix,
        (window,),
        (DevelopmentWindowLabels("validation", 36, (1.0,) * 3),),
    )
    with pytest.raises(ValueError, match="window keys"):
        _paired_windows(projection)

    checkpoint = _owned_document("tanh4", 7)
    checkpoint["step"] = 255
    with pytest.raises(RuntimeError, match="step 256"):
        _require_step_256(DenseNetwork.from_checkpoint(checkpoint))


@pytest.mark.parametrize(
    ("family", "arm"),
    [
        ("carry-forward", None),
        ("linear", "real"),
        ("linear", "synthetic"),
        ("linear", "mixed"),
    ],
)
def test_owned_replay_prepares_each_admitted_arm_once(owned_prefix, family, arm):
    from neural_framework import DenseNetwork
    from sensor_gap_baseline import transform

    inputs = _inputs(owned_prefix, family, arm)
    pins = _independent_pins(inputs)
    scaler_ids = {id(record.scaler): record.arm for record in inputs.scalers}
    restore_code = DenseNetwork.from_checkpoint.__func__.__code__
    transform_code = transform.__code__
    predict_code = DenseNetwork.predict.__code__
    events = []

    def observe(frame, event, _arg):
        if event != "call":
            return
        if frame.f_code is restore_code:
            events.append(("restore", len(frame.f_locals["document"]["layers"])))
        elif frame.f_code is transform_code:
            events.append(("transform", scaler_ids[id(frame.f_locals["scaler"])]))
        elif frame.f_code is predict_code:
            events.append(("predict", None))

    previous = sys.getprofile()
    try:
        sys.setprofile(observe)
        for _ in range(2):
            replay = _replay(owned_prefix, inputs, pins)
            assert replay.diagnostic.failed_seeds == ()
    finally:
        sys.setprofile(previous)

    expected = []
    prepared = set()
    for record in inputs.checkpoints:
        expected.append(("restore", 2 if record.family == "tanh4" else 1))
        if record.arm not in prepared:
            expected.extend([("transform", record.arm)] * len(_STARTS))
            prepared.add(record.arm)
        expected.append(("predict", None))
    assert events == expected * 2


@pytest.mark.skipif(
    sys.implementation.name != "cpython", reason="checks immediate reference release"
)
@pytest.mark.parametrize(
    ("family", "arm", "restores"),
    [
        ("neighbor-change", None, (0, 2, 2)),
        ("linear", "real", (0, 2, 2, 2, 2, 2)),
        ("linear", "mixed", (0, 2, 2, 0, 2, 2)),
    ],
)
def test_owned_replay_releases_preparation_at_handoffs(
    owned_prefix, family, arm, restores
):
    from sensor_gap_comparison import development_replay

    inputs = _inputs(owned_prefix, family, arm)
    pins = _independent_pins(inputs)
    prepare_code = development_replay._prepare_native_inputs.__code__
    handoffs = {
        development_replay._restore_native_model.__code__: "restore",
        development_replay._shared_errors.__code__: "shared",
        development_replay.diagnose_development.__code__: "diagnose",
    }
    parts = {}
    observed = {name: [] for name in handoffs.values()}
    preparations = []

    def observe(frame, event, result):
        if frame.f_code is prepare_code and event == "return":
            # Keep only identity markers, without retaining the mutable buffers.
            # The length and first item identity distinguish a recycled list ID.
            parts.clear()
            parts.update((id(part), (len(part), id(part[0]))) for part in result)
            preparations.append(len(parts))
        elif event == "call" and frame.f_code in handoffs:
            live = sum(
                type(obj) is list
                and id(obj) in parts
                and bool(obj)
                and parts[id(obj)] == (len(obj), id(obj[0]))
                for obj in gc.get_objects()
            )
            observed[handoffs[frame.f_code]].append(live)

    previous = sys.getprofile()
    try:
        sys.setprofile(observe)
        replay = _replay(owned_prefix, inputs, pins)
    finally:
        sys.setprofile(previous)

    assert replay.diagnostic.failed_seeds == ()
    assert preparations == [2] * len(inputs.scalers)
    assert observed == {
        "restore": list(restores),
        "shared": [0] if family != "linear" else [],
        "diagnose": [0],
    }


def test_public_replay_streams_role_means_without_materialized_error_tuples(
    owned_prefix,
):
    import math

    inputs = _inputs(owned_prefix)
    pins = _independent_pins(inputs)
    materialized_float_collections = []

    def observe(frame, event, argument):
        if (
            event == "c_call"
            and argument is math.fsum
            and frame.f_globals.get("__name__")
            == "sensor_gap_comparison.development_replay"
        ):
            materialized_float_collections.extend(
                value
                for value in frame.f_locals.values()
                if type(value) is tuple
                and bool(value)
                and all(type(item) is float for item in value)
            )

    previous = sys.getprofile()
    try:
        sys.setprofile(observe)
        replay = _replay(owned_prefix, inputs, pins)
    finally:
        sys.setprofile(previous)

    assert replay.diagnostic.failed_seeds == ()
    counts = [
        (row.train_count, row.validation_count) for row in replay.learned_seeds
    ]
    assert counts == [(153, 153), (153, 153), (153, 153)]
    assert materialized_float_collections == []


def test_public_replay_releases_error_tuple_after_transfer(owned_prefix):
    from sensor_gap_comparison import development_replay

    inputs = _inputs(owned_prefix)
    pins = _independent_pins(inputs)
    callback_codes = {
        development_replay._restore_native_model.__code__: "restore",
        development_replay.diagnose_development.__code__: "diagnose",
    }
    callbacks = []
    retained_tuples = []

    def observe(frame, event, _argument):
        if event != "call" or frame.f_code not in callback_codes:
            return
        boundary = callback_codes[frame.f_code]
        callbacks.append(boundary)
        caller = frame.f_back
        if caller is None:
            return
        errors = caller.f_locals.get("errors")
        if type(errors) is tuple and errors:
            candidate = caller.f_locals.get("candidate", [])
            simple = caller.f_locals.get("simple", [])
            records_transferred = all(
                any(record is candidate_record for candidate_record in candidate)
                or any(record is simple_record for simple_record in simple)
                for record in errors
            )
            retained_tuples.append((boundary, len(errors), records_transferred))

    previous_profile = sys.getprofile()
    try:
        sys.setprofile(observe)
        replay = _replay(owned_prefix, inputs, pins)
    finally:
        sys.setprofile(previous_profile)

    _, learned = _scalar_oracle(owned_prefix, "neighbor-change", None)
    assert replay.diagnostic.failed_seeds == ()
    assert len(replay.learned_seeds) == len(_SEEDS)
    for summary in replay.learned_seeds:
        key = (summary.family, summary.arm, summary.seed)
        train = learned[*key, "train"]
        validation = learned[*key, "validation"]
        assert (summary.train_count, summary.validation_count) == (
            len(train),
            len(validation),
        )
        assert summary.train_mae_c == pytest.approx(
            math.fsum(map(abs, train)) / len(train)
        )
        assert summary.validation_mae_c == pytest.approx(
            math.fsum(map(abs, validation)) / len(validation)
        )

    assert callbacks == ["restore"] * len(inputs.checkpoints) + ["diagnose"]
    assert all(transferred for _, _, transferred in retained_tuples)
    assert retained_tuples == [], (
        "temporary per-checkpoint error tuples remained live at handoffs: "
        f"{retained_tuples}"
    )
