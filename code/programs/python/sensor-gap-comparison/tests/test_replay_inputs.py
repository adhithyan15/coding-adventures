"""Exercise pure admission with owned, fabricated checkpoint data only."""

import json
from dataclasses import replace
from hashlib import sha256

import pytest
from sensor_gap_baseline import FeatureScaler

from sensor_gap_comparison import CheckpointSlot


def _encode(value):
    # This encoder is deliberately independent of the admission module.
    return json.dumps(
        value, sort_keys=True, separators=(",", ":"), ensure_ascii=True
    ).encode("utf-8")


def _slot(payload):
    return CheckpointSlot(
        256, payload, sha256(payload).hexdigest(), "pass", len(payload)
    )


def _owned_document(family, seed, *, offset=0):
    shapes = (
        ((8, 4, "tanh"), (4, 1, "linear")) if family == "tanh4" else ((8, 1, "linear"),)
    )
    return dict(
        format="coding-adventures-dense",
        version=1,
        step=256,
        layers=[
            dict(
                activation=activation,
                weights=[[float(seed + offset)] * outputs for _ in range(inputs)],
                biases=[0.0] * outputs,
            )
            for inputs, outputs, activation in shapes
        ],
    )


def _owned_inputs(family="neighbor-change", arm=None):
    from sensor_gap_comparison.replay_inputs import (
        DevelopmentPrefixIdentity,
        ReplayCheckpoint,
        ReplayInputs,
        ReplayLock,
        ReplayScaler,
    )

    prefix = DevelopmentPrefixIdentity("a1" * 32)
    lock = ReplayLock(family, arm)
    checkpoints = tuple(
        ReplayCheckpoint(
            "tanh4",
            "real",
            seed,
            "train",
            _slot(_encode(_owned_document("tanh4", seed))),
        )
        for seed in (7, 17, 27)
    )
    scalers = (ReplayScaler("real", "train", FeatureScaler((0.0,) * 8, (1.0,) * 8)),)
    if family == "linear":
        checkpoints += tuple(
            ReplayCheckpoint(
                "linear",
                arm,
                seed,
                "train",
                _slot(_encode(_owned_document("linear", seed))),
            )
            for seed in (7, 17, 27)
        )
        if arm != "real":
            scalers += (
                ReplayScaler(arm, "train", FeatureScaler((0.25,) * 8, (1.5,) * 8)),
            )
    return ReplayInputs(prefix, lock, checkpoints, scalers)


def _independent_pins(inputs):
    from sensor_gap_comparison.replay_inputs import ReplayPins

    prefix = inputs.prefix
    header = [prefix.series_id, prefix.train, prefix.validation, prefix.sha256]
    lock = [inputs.lock.simple_family, inputs.lock.simple_arm]

    def identity(kind, records):
        framed = ["sensor-gap-development-replay-v1", kind, header, lock, records]
        return sha256(_encode(framed)).hexdigest()

    checkpoints = [
        [
            row.family,
            row.arm,
            row.seed,
            row.fit_role,
            row.slot.step,
            row.slot.parity,
            len(row.slot.document_json),
            sha256(row.slot.document_json).hexdigest(),
        ]
        for row in inputs.checkpoints
    ]
    scalers = [
        [row.arm, row.fit_role, row.scaler.means, row.scaler.scales]
        for row in inputs.scalers
    ]
    return ReplayPins(
        prefix,
        identity("checkpoints", checkpoints),
        identity("scalers", scalers),
        identity("lock", []),
    )


def _admit(inputs, pins):
    from sensor_gap_comparison.replay_inputs import admit_replay_inputs

    return admit_replay_inputs(inputs, pins)


@pytest.mark.parametrize(
    ("family", "arm", "checkpoints", "scalers"),
    [
        ("carry-forward", None, 3, 1),
        ("neighbor-change", None, 3, 1),
        ("linear", "real", 6, 1),
        ("linear", "synthetic", 6, 2),
        ("linear", "mixed", 6, 2),
    ],
)
def test_admits_only_the_fixed_development_roster(family, arm, checkpoints, scalers):
    from sensor_gap_comparison.replay_inputs import ReplayAdmission

    inputs = _owned_inputs(family, arm)
    pins = _independent_pins(inputs)
    result = _admit(inputs, pins)
    assert type(result) is ReplayAdmission
    assert (result.inputs, result.pins) == (inputs, pins)
    assert len(result.inputs.checkpoints) == checkpoints
    assert len(result.inputs.scalers) == scalers
    assert tuple(row.seed for row in result.inputs.checkpoints) == (7, 17, 27) * (
        checkpoints // 3
    )


def test_a_changed_claimed_source_cannot_reuse_trusted_artifact_pins():
    inputs = _owned_inputs()
    pins = _independent_pins(inputs)
    other = replace(inputs.prefix, sha256="1a" * 32)
    with pytest.raises(ValueError, match="prefix"):
        _admit(replace(inputs, prefix=other), pins)
    # Independently asserting a different source still cannot reuse
    # previously bound checkpoint, scaler and lock digests.
    with pytest.raises(ValueError, match="identity"):
        _admit(replace(inputs, prefix=other), replace(pins, prefix=other))


@pytest.mark.parametrize(
    "change",
    [
        {"train": (False, 5184)},
        {"train": (-1, 5184)},
        {"validation": (5184, 8640)},
        {"validation": [5184, 6912]},
        {"series_id": "test"},
        {"sha256": "A" * 64},
        {"sha256": "a" * 63},
        {"sha256": 17},
    ],
)
def test_rejects_invalid_prefix_assertions_even_when_both_agree(change):
    inputs = _owned_inputs()
    bad_prefix = replace(inputs.prefix, **change)
    with pytest.raises(ValueError, match="prefix"):
        _admit(
            replace(inputs, prefix=bad_prefix),
            replace(_independent_pins(inputs), prefix=bad_prefix),
        )


@pytest.mark.parametrize(
    "change",
    [
        {"simple_family": "tanh4"},
        {"simple_family": "linear", "simple_arm": None},
        {"simple_family": "linear", "simple_arm": "validation"},
        {"simple_family": "carry-forward", "simple_arm": "real"},
    ],
)
def test_rejects_unsupported_lock(change):
    inputs = _owned_inputs()
    with pytest.raises(ValueError, match="lock"):
        _admit(
            replace(inputs, lock=replace(inputs.lock, **change)),
            _independent_pins(inputs),
        )


@pytest.mark.parametrize(
    "pin_field",
    [
        "checkpoint_roster_sha256",
        "scalers_sha256",
        "lock_sha256",
    ],
)
def test_each_trusted_digest_is_required(pin_field):
    inputs = _owned_inputs()
    pins = _independent_pins(inputs)
    with pytest.raises(ValueError, match="identity"):
        _admit(inputs, replace(pins, **{pin_field: "0" * 64}))
    with pytest.raises(ValueError, match="pin"):
        _admit(inputs, replace(pins, **{pin_field: "0" * 63}))


def test_rejects_splicing_changed_valid_data_under_old_pins():
    inputs = _owned_inputs("linear", "mixed")
    pins = _independent_pins(inputs)
    first, second, *rest = inputs.checkpoints
    swapped = (
        replace(first, slot=second.slot),
        replace(second, slot=first.slot),
        *rest,
    )
    with pytest.raises(ValueError, match="identity"):
        _admit(replace(inputs, checkpoints=swapped), pins)
    changed_scaler = replace(
        inputs.scalers[0], scaler=FeatureScaler((0.0,) * 8, (2.0,) * 8)
    )
    with pytest.raises(ValueError, match="identity"):
        _admit(replace(inputs, scalers=(changed_scaler, inputs.scalers[1])), pins)
    other = replace(inputs.lock, simple_arm="synthetic")
    with pytest.raises(ValueError):
        _admit(replace(inputs, lock=other), pins)


def test_rejects_wrong_roster_count_order_identity_and_role():
    inputs = _owned_inputs()
    pins = _independent_pins(inputs)
    a, b, c = inputs.checkpoints
    for checkpoints in (
        (a, b),
        (a, b, c, c),
        (a, a, c),
        (b, a, c),
        [a, b, c],
        (replace(a, family="linear"), b, c),
        (replace(a, arm="mixed"), b, c),
        (replace(a, fit_role="validation"), b, c),
        (replace(a, seed=True), b, c),
        (None, b, c),
    ):
        with pytest.raises(ValueError, match="roster"):
            _admit(replace(inputs, checkpoints=checkpoints), pins)

    linear = _owned_inputs("linear", "mixed")
    with pytest.raises(ValueError, match="roster"):
        _admit(
            replace(linear, checkpoints=linear.checkpoints[:3]),
            _independent_pins(linear),
        )


def test_rejects_wrong_scaler_count_role_order_and_type():
    inputs = _owned_inputs("linear", "synthetic")
    pins = _independent_pins(inputs)
    a, b = inputs.scalers
    for scalers in (
        (a,),
        (a, b, a),
        [a, b],
        (b, a),
        (a, a),
        (None, b),
        (replace(a, fit_role="validation"), b),
        (replace(a, scaler=object()), b),
    ):
        with pytest.raises(ValueError, match="scaler"):
            _admit(replace(inputs, scalers=scalers), pins)


@pytest.mark.parametrize(
    "change",
    [
        {"step": 128},
        {"step": True},
        {"parity": "drift"},
        {"canonical_json_bytes": 0},
        {"canonical_json_bytes": True},
        {"sha256": "0" * 64},
        {"sha256": "f" * 63},
        {"document_json": b""},
        {"document_json": "not bytes"},
        {"document_json": b"x" * 1_825, "canonical_json_bytes": 1_825},
    ],
)
def test_rejects_invalid_slot_metadata_before_admission(change):
    inputs = _owned_inputs()
    pins = _independent_pins(inputs)
    first, *others = inputs.checkpoints
    slot = replace(first.slot, **change)
    with pytest.raises(ValueError, match="checkpoint"):
        _admit(replace(inputs, checkpoints=(replace(first, slot=slot), *others)), pins)


@pytest.mark.parametrize(
    "kind",
    [
        "incomplete",
        "deep",
        "not-utf8",
        "array",
        "wrong-format",
        "wrong-version",
        "wrong-step",
        "boolean-step",
        "extra-header",
        "missing-layer",
        "wrong-activation",
        "extra-layer-field",
        "wrong-width",
        "wrong-fanout",
        "wrong-biases",
        "boolean-weight",
        "nonfinite-weight",
        "nonfinite-bias",
        "noncanonical",
        "duplicate-field",
    ],
)
def test_rejects_payload_even_with_matching_owned_slot_digests(kind):
    inputs = _owned_inputs()
    first, *others = inputs.checkpoints
    document = _owned_document("tanh4", 7)
    if kind == "wrong-format":
        document["format"] = "other"
    elif kind == "wrong-version":
        document["version"] = True
    elif kind == "wrong-step":
        document["step"] = 128
    elif kind == "boolean-step":
        document["step"] = True
    elif kind == "extra-header":
        document["extra"] = 1
    elif kind == "missing-layer":
        document["layers"].pop()
    elif kind == "wrong-activation":
        document["layers"][0]["activation"] = "linear"
    elif kind == "extra-layer-field":
        document["layers"][0]["extra"] = 1
    elif kind == "wrong-width":
        document["layers"][0]["weights"].pop()
    elif kind == "wrong-fanout":
        document["layers"][0]["weights"][0].pop()
    elif kind == "wrong-biases":
        document["layers"][0]["biases"].pop()
    elif kind == "boolean-weight":
        document["layers"][0]["weights"][0][0] = True
    elif kind == "nonfinite-weight":
        document["layers"][0]["weights"][0][0] = float("inf")
    elif kind == "nonfinite-bias":
        document["layers"][0]["biases"][0] = float("nan")
    payload = {
        "incomplete": b"{",
        "deep": b"[" * 1_100,
        "not-utf8": b"\xff",
        "array": b"[]",
        "noncanonical": b" " + _encode(document),
        "duplicate-field": b'{"step":256,' + _encode(document)[1:],
    }.get(kind, _encode(document))
    poisoned = replace(
        inputs, checkpoints=(replace(first, slot=_slot(payload)), *others)
    )
    with pytest.raises(ValueError, match="checkpoint"):
        _admit(poisoned, _independent_pins(poisoned))


def test_rejects_untyped_arguments_and_respects_linear_byte_cap():
    inputs = _owned_inputs("linear", "real")
    pins = _independent_pins(inputs)
    for candidate, trusted in ((object(), pins), (inputs, object())):
        with pytest.raises(ValueError):
            _admit(candidate, trusted)
    oversized = replace(inputs.checkpoints[3], slot=_slot(b"x" * 801))
    records = (*inputs.checkpoints[:3], oversized, *inputs.checkpoints[4:])
    with pytest.raises(ValueError, match="checkpoint"):
        _admit(replace(inputs, checkpoints=records), pins)


def test_rejects_missing_scaler_fields_and_untyped_lock():
    inputs = _owned_inputs()
    pins = _independent_pins(inputs)
    with pytest.raises(ValueError, match="lock"):
        _admit(replace(inputs, lock=object()), pins)
    # An uninitialized value bypasses the scaler constructor. Admission
    # must reject it without relying on constructor invariants alone.
    uninitialized = replace(inputs.scalers[0], scaler=object.__new__(FeatureScaler))
    with pytest.raises(ValueError, match="scaler fields"):
        _admit(replace(inputs, scalers=(uninitialized,)), pins)
