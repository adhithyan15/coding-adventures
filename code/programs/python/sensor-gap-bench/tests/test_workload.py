"""Exercise the fixed workload's clocks, phase boundaries and oracle guards."""

from __future__ import annotations

import hashlib
import json
import math
import struct
from dataclasses import replace
from itertools import count

import pytest
from neural_framework import DenseNetwork
from sensor_gap_baseline import project_gap, transform
from sensor_gap_task import SensorRow

from sensor_gap_bench.workload import (
    _candidate_vector,
    _checked_clock,
    _compare_paths,
    _measure_prepared,
    _member_prefix,
    _neighborhood_vector,
    _Path,
    _prepare_rows,
    _require_oracle,
    _timed,
    measure_workload,
)


def test_warm_phase_boundaries_account_for_only_selected_operations():
    tick = 0
    calls = {"simple": [], "learned": []}

    def clock():
        return tick

    def path(name, prep_ns, predict_ns, context, prediction):
        def prepare():
            nonlocal tick
            tick += prep_ns
            calls[name].append("preparation")
            return context

        def predict(prepared):
            nonlocal tick
            assert prepared == context
            tick += predict_ns
            calls[name].append("prediction")
            return (prediction,)

        return _Path(prepare, lambda value: (value,), predict, lambda _: (prediction,))

    first, lanes, vectors = _compare_paths(
        path("simple", 3, 11, 1.0, 30.0),
        path("learned", 5, 17, 2.0, 31.0),
        clock=clock,
    )
    assert first == {"baseline": 11, "candidate": 17}
    expected = {
        "preprocessing": (3, 5),
        "prediction": (11, 17),
        "end_to_end": (14, 22),
    }
    assert vectors == {
        "baseline_preprocessed": (1.0,),
        "candidate_preprocessed": (2.0,),
        "baseline_predictions": (30.0,),
        "candidate_predictions": (31.0,),
    }
    for phase, (simple, learned) in expected.items():
        metric = lanes[phase]
        assert metric["pairs"] == 40 and metric["batch_size"] == 1
        assert metric["baseline"] == {"p50_ns": simple, "p95_ns": simple}
        assert metric["candidate"] == {"p50_ns": learned, "p95_ns": learned}
    # One untimed preparation and one first inference. Each pair collector
    # then adds two calibration calls and forty observations per lane.
    for history in calls.values():
        assert history.count("preparation") == 85
        assert history.count("prediction") == 85


@pytest.mark.parametrize("values", [(-1,), (True,), (8, 7)])
def test_stage_clock_rejects_invalid_ticks_and_interphase_regression(values):
    clock = _checked_clock(iter(values).__next__)
    if len(values) > 1:
        assert clock() == values[0]
    with pytest.raises(ValueError, match="clock"):
        clock()


def test_zero_elapsed_stage_fails_closed():
    with pytest.raises(ValueError, match="duration"):
        _timed(lambda: None, lambda: 4)


@pytest.mark.parametrize("observed", [(4.1,), (4.0, 1.0), (float("nan"),)])
def test_oracle_drift_is_an_error(observed):
    with pytest.raises(ValueError, match="oracle"):
        _require_oracle(observed, (4.0,))


def test_unpinned_member_never_reaches_training():
    with pytest.raises(TypeError, match="immutable"):
        _member_prefix(bytearray())
    with pytest.raises(ValueError, match="pinned"):
        measure_workload(b"wrong member", clock=count().__next__)
    with pytest.raises(ValueError, match="pinned"):
        _member_prefix(b"\0" * 11_979_363)


def test_independent_scalar_oracles_use_only_the_supplied_prepared_context():
    layers = (
        {"weights": [[1.0, -1.0], [0.0, 0.5]], "biases": [0.0, 0.0]},
        {"weights": [[1.0], [2.0]], "biases": [0.25]},
    )
    prediction = _candidate_vector(((0.0, 0.0),), 10.0, layers)
    assert prediction == (10.25,)
    assert _neighborhood_vector(((14.0, 17.0), (None, 20.0)), (10.0, (11.0, 15.0))) == (
        12.5,
        15.0,
    )


# Constant temperatures and humidity are owned, predictable inputs. This
# checks the production fit and restore machinery without a deposit of UCI
# observations or any need for network access during BUILD.
_FIXTURE_TRAIN_SHA = "97e227b8526df1160291e0e88e98aef1a2eca32c0d97340029dea0850bd3b09e"


@pytest.fixture(scope="module")
def owned_rows():
    return tuple(
        SensorRow(
            "uci374-indoor-v1",
            step,
            (20.0, 21.0, 22.0, 23.0, 24.0, None, 25.0, 26.0, 27.0),
            (40.0, 41.0, 42.0, 43.0, 44.0, None, 45.0, 46.0, 47.0),
        )
        for step in range(6912)
    )


@pytest.fixture(scope="module")
def owned_prepared(owned_rows):
    return _prepare_rows(owned_rows, expected_training_sha256=_FIXTURE_TRAIN_SHA)


@pytest.fixture(scope="module")
def owned_native_reference(owned_prepared):
    # Compute the oracle by calling the native model directly. Serializing
    # float weights can expose libm differences between Linux and Windows.
    model = DenseNetwork.seeded([8, 4, 1], ["tanh", "linear"], 7)
    features = owned_prepared.training_features
    labels = owned_prepared.training_residuals
    assert len(features) == len(labels) == 153
    for update in range(256):
        batch = [(32 * update + offset) % 153 for offset in range(32)]
        trace = model.train_step(
            [list(features[index]) for index in batch],
            [[labels[index]] for index in batch],
            0.01,
        )
        assert math.isfinite(trace.loss)

    checkpoint = model.to_checkpoint()
    assert checkpoint["step"] == 256
    encoded = json.dumps(
        checkpoint, sort_keys=True, separators=(",", ":"), allow_nan=False
    ).encode("utf-8")
    restored = DenseNetwork.from_checkpoint(json.loads(encoded))
    assert restored.step == 256

    validation = project_gap(
        owned_prepared.example,
        series_id="uci374-indoor-v1",
        gap_start_step=5328,
        assignment=owned_prepared.assignment,
        anchor=owned_prepared.anchor,
    )
    scaled = transform(validation, owned_prepared.scaler)
    assert len(scaled.rows) == 36 and all(row is not None for row in scaled.rows)
    inputs = [list(row) for row in scaled.rows]
    predictions = model.predict(inputs)
    assert len(predictions) == 36 and all(
        len(row) == 1 and math.isfinite(row[0]) for row in predictions
    )
    assert restored.predict(inputs) == predictions
    return (
        hashlib.sha256(encoded).hexdigest(),
        len(encoded),
        {
            "baseline_predictions": hashlib.sha256(
                struct.pack("<36d", *((23.0,) * 36))
            ).hexdigest(),
            "candidate_predictions": hashlib.sha256(
                struct.pack("<36d", *(23.0 + row[0] for row in predictions))
            ).hexdigest(),
        },
    )


def test_owned_fit_restore_and_paired_lanes_use_the_fixed_gap(
    owned_prepared, owned_native_reference
):
    checkpoint_sha, checkpoint_size, expected_predictions = owned_native_reference
    result = _measure_prepared(
        owned_prepared,
        expected_checkpoint_sha256=checkpoint_sha,
        clock=count().__next__,
    )
    assert result["fit_ns"] == result["restore_ns"] == 1
    assert result["first_inference_by_lane_ns"] == {"baseline": 1, "candidate": 1}
    assert result["first_inference_ns"] == 2
    assert result["workload"] == {
        "role": "validation",
        "row_start": 5328,
        "row_stop": 5364,
        "anchor_step": 5327,
        "simple": "neighbor-change",
        "candidate": "tanh4",
        "candidate_arm": "real",
        "seed": 7,
        "training_rows": 153,
        "training_updates": 256,
        "training_matrix_macs": 1_245_184,
    }
    assert result["provenance"]["final_checkpoint_sha256"] == checkpoint_sha
    for lane, expected in expected_predictions.items():
        assert result["provenance"]["checked_vector_sha256"][lane] == expected
    assert result["sizes"]["model_parameter_numeric_payload_bytes"] == 328
    assert result["sizes"]["scaler_numeric_payload_bytes"] == 128
    assert result["sizes"]["final_checkpoint_encoded_bytes"] == checkpoint_size
    assert (
        result["sizes"]["candidate_preprocessing_numeric_payload_bytes"] == 36 * 8 * 8
    )
    assert all(lane["pairs"] == 40 for lane in result["warm_lanes"].values())


def test_validation_target_mutation_cannot_change_prepared_lanes(
    owned_rows, owned_prepared
):
    changed = replace(
        owned_rows[5328],
        temperatures_c=(20.0, 21.0, 22.0, 59.0, 24.0, None, 25.0, 26.0, 27.0),
        humidities_percent=(40.0, 41.0, 42.0, 90.0, 44.0, None, 45.0, 46.0, 47.0),
    )
    changed_rows = (*owned_rows[:5328], changed, *owned_rows[5329:])
    assert (
        _prepare_rows(changed_rows, expected_training_sha256=_FIXTURE_TRAIN_SHA)
        == owned_prepared
    )
    assert owned_prepared.example.targets == (None,) * 36
    assert owned_prepared.example.label_available == (False,) * 36


def test_training_and_checkpoint_identity_guards(owned_rows, owned_prepared):
    with pytest.raises(ValueError, match="training work differs"):
        _prepare_rows(owned_rows, expected_training_sha256="0" * 64)
    with pytest.raises(ValueError, match="final checkpoint differs"):
        _measure_prepared(
            owned_prepared,
            expected_checkpoint_sha256="0" * 64,
            clock=count().__next__,
        )


@pytest.mark.parametrize(
    ("column", "diagnostic"),
    [(3, "no T4 anchor"), (0, "incomplete anchor")],
)
def test_fixed_observed_anchor_must_be_complete(
    owned_prepared, owned_native_reference, column, diagnostic
):
    temperatures = list(owned_prepared.anchor.temperatures_c)
    temperatures[column] = None
    missing = replace(owned_prepared.anchor, temperatures_c=tuple(temperatures))
    with pytest.raises(ValueError, match=diagnostic):
        _measure_prepared(
            replace(owned_prepared, anchor=missing),
            expected_checkpoint_sha256=owned_native_reference[0],
            clock=count().__next__,
        )
