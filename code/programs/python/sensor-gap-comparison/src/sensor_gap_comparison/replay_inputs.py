"""Pure admission for pinned sensor-gap development replay inputs."""

from __future__ import annotations

import hashlib
import json
import sys
from dataclasses import dataclass

from sensor_gap_baseline import FeatureScaler

from sensor_gap_comparison import CheckpointSlot

__all__ = [
    "DevelopmentPrefixIdentity",
    "ReplayAdmission",
    "ReplayCheckpoint",
    "ReplayInputs",
    "ReplayLock",
    "ReplayPins",
    "ReplayScaler",
    "admit_replay_inputs",
]

_SERIES = "uci374-indoor-v1"
_TRAIN = (0, 5184)
_VALIDATION = (5184, 6912)
_SEEDS = (7, 17, 27)
_STEP = 256
_DOMAIN = "sensor-gap-development-replay-v1"
_CHECKPOINT_PROFILES = {
    "tanh4": ((8, 4, 1), ("tanh", "linear"), 41),
    "linear": ((8, 1), ("linear",), 9),
}
_HEX = "0123456789abcdef"


@dataclass(frozen=True, slots=True)
class DevelopmentPrefixIdentity:
    """Upstream assertion about an already verified development prefix."""

    sha256: str
    train: tuple[int, int] = _TRAIN
    validation: tuple[int, int] = _VALIDATION
    series_id: str = _SERIES


@dataclass(frozen=True, slots=True)
class ReplayLock:
    """The inherited validation-selected simple method and optional arm."""

    simple_family: str
    simple_arm: str | None = None


@dataclass(frozen=True, slots=True)
class ReplayCheckpoint:
    """One model/arm/seed's train-tagged step-256 checkpoint."""

    family: str
    arm: str
    seed: int
    fit_role: str
    slot: CheckpointSlot


@dataclass(frozen=True, slots=True)
class ReplayScaler:
    """One arm's frozen train-fitted scaler."""

    arm: str
    fit_role: str
    scaler: FeatureScaler


@dataclass(frozen=True, slots=True)
class ReplayInputs:
    """Minimal records proposed for admission by the caller."""

    prefix: DevelopmentPrefixIdentity
    lock: ReplayLock
    checkpoints: tuple[ReplayCheckpoint, ...]
    scalers: tuple[ReplayScaler, ...]


@dataclass(frozen=True, slots=True)
class ReplayPins:
    """Expected identities supplied by an independently trusted caller."""

    prefix: DevelopmentPrefixIdentity
    checkpoint_roster_sha256: str
    scalers_sha256: str
    lock_sha256: str


@dataclass(frozen=True, slots=True)
class ReplayAdmission:
    """The minimal records and trusted pins matched by this pure boundary."""

    inputs: ReplayInputs
    pins: ReplayPins


def _is_sha256(value: object) -> bool:
    return type(value) is str and len(value) == 64 and all(c in _HEX for c in value)


def _prefix_record(prefix: DevelopmentPrefixIdentity) -> tuple[object, ...]:
    if (
        type(prefix) is not DevelopmentPrefixIdentity
        or type(prefix.series_id) is not str
        or prefix.series_id != _SERIES
        or not _is_sha256(prefix.sha256)
    ):
        raise ValueError("invalid development prefix identity")
    for bounds, expected in ((prefix.train, _TRAIN), (prefix.validation, _VALIDATION)):
        if (
            type(bounds) is not tuple
            or len(bounds) != 2
            or any(type(step) is not int for step in bounds)
            or bounds != expected
        ):
            raise ValueError("development prefix role bounds are invalid")
    return prefix.series_id, prefix.train, prefix.validation, prefix.sha256


def _lock_record(lock: ReplayLock) -> tuple[str, str | None]:
    if type(lock) is not ReplayLock or type(lock.simple_family) is not str:
        raise ValueError("invalid replay lock")
    if lock.simple_family == "linear":
        if type(lock.simple_arm) is not str or lock.simple_arm not in (
            "real",
            "synthetic",
            "mixed",
        ):
            raise ValueError("linear replay lock requires an inherited arm")
    elif (
        lock.simple_family not in ("carry-forward", "neighbor-change")
        or lock.simple_arm is not None
    ):
        raise ValueError("invalid shared replay lock")
    return lock.simple_family, lock.simple_arm


def _canonical_json(value: object) -> bytes:
    return json.dumps(
        value, sort_keys=True, separators=(",", ":"), allow_nan=False
    ).encode("utf-8")


def _identity(
    kind: str,
    prefix: tuple[object, ...],
    lock: tuple[str, str | None],
    records: tuple[tuple[object, ...], ...] = (),
) -> str:
    return hashlib.sha256(
        _canonical_json((_DOMAIN, kind, prefix, lock, records))
    ).hexdigest()


def _vector(values: object, width: int) -> bool:
    return (
        type(values) is list
        and len(values) == width
        and all(
            type(value) in (float, int)
            and -sys.float_info.max <= value <= sys.float_info.max
            for value in values
        )
    )


def _validate_checkpoint_document(
    payload: bytes, widths: tuple[int, ...], activations: tuple[str, ...]
) -> None:
    # The caller has already checked the topology-derived byte ceiling.
    # JSON is inspected as data without calling the native restore API.
    try:
        document = json.loads(payload)
    except (ValueError, RecursionError) as error:
        raise ValueError("invalid checkpoint JSON") from error
    if (
        type(document) is not dict
        or document.keys() != {"format", "version", "step", "layers"}
        or document["format"] != "coding-adventures-dense"
        or type(document["version"]) is not int
        or document["version"] != 1
        or type(document["step"]) is not int
        or document["step"] != _STEP
        or type(document["layers"]) is not list
        or len(document["layers"]) != len(activations)
    ):
        raise ValueError("invalid checkpoint header")
    for index, (layer, activation) in enumerate(
        zip(document["layers"], activations, strict=True)
    ):
        if (
            type(layer) is not dict
            or layer.keys() != {"activation", "weights", "biases"}
            or layer["activation"] != activation
            or type(layer["weights"]) is not list
            or len(layer["weights"]) != widths[index]
            or not _vector(layer["biases"], widths[index + 1])
            or not all(_vector(row, widths[index + 1]) for row in layer["weights"])
        ):
            raise ValueError("invalid checkpoint layer shape or numeric field")
    if payload != _canonical_json(document):
        raise ValueError("checkpoint JSON is not canonical")


def _slot_record(family: str, slot: CheckpointSlot) -> tuple[object, ...]:
    widths, activations, parameter_count = _CHECKPOINT_PROFILES[family]
    if (
        type(slot) is not CheckpointSlot
        or type(slot.step) is not int
        or slot.step != _STEP
        or type(slot.parity) is not str
        or slot.parity != "pass"
        or type(slot.document_json) is not bytes
        or type(slot.canonical_json_bytes) is not int
        or not 0 < len(slot.document_json) <= 512 + 32 * parameter_count
        or slot.canonical_json_bytes != len(slot.document_json)
        or not _is_sha256(slot.sha256)
    ):
        raise ValueError("invalid step-256 checkpoint slot")
    digest = hashlib.sha256(slot.document_json).hexdigest()
    if digest != slot.sha256:
        raise ValueError("checkpoint bytes do not match their local digest")
    _validate_checkpoint_document(slot.document_json, widths, activations)
    return slot.step, slot.parity, slot.canonical_json_bytes, digest


def _checkpoint_records(
    records: tuple[ReplayCheckpoint, ...], linear_arm: str | None
) -> tuple[tuple[object, ...], ...]:
    expected = tuple(("tanh4", "real", seed) for seed in _SEEDS)
    if linear_arm is not None:
        expected += tuple(("linear", linear_arm, seed) for seed in _SEEDS)
    if type(records) is not tuple or len(records) != len(expected):
        raise ValueError("invalid development checkpoint roster size")
    framed = []
    for record, (family, arm, seed) in zip(records, expected, strict=True):
        if (
            type(record) is not ReplayCheckpoint
            or type(record.family) is not str
            or record.family != family
            or type(record.arm) is not str
            or record.arm != arm
            or type(record.seed) is not int
            or record.seed != seed
            or type(record.fit_role) is not str
            or record.fit_role != "train"
        ):
            raise ValueError("invalid development checkpoint roster identity or order")
        framed.append((family, arm, seed, "train", *_slot_record(family, record.slot)))
    return tuple(framed)


def _scaler_records(
    records: tuple[ReplayScaler, ...], linear_arm: str | None
) -> tuple[tuple[object, ...], ...]:
    arms = ("real",) if linear_arm in (None, "real") else ("real", linear_arm)
    if type(records) is not tuple or len(records) != len(arms):
        raise ValueError("invalid development scaler roster size")
    framed = []
    for record, arm in zip(records, arms, strict=True):
        if (
            type(record) is not ReplayScaler
            or type(record.arm) is not str
            or record.arm != arm
            or type(record.fit_role) is not str
            or record.fit_role != "train"
            or type(record.scaler) is not FeatureScaler
        ):
            raise ValueError("invalid development scaler identity or order")
        # Recheck exact built-in shapes before the existing scaler guard
        # validates finite means and positive, normal scales.
        means = getattr(record.scaler, "means", None)
        scales = getattr(record.scaler, "scales", None)
        if any(
            type(values) is not tuple
            or len(values) != 8
            or any(type(value) is not float for value in values)
            for values in (means, scales)
        ):
            raise ValueError("invalid development scaler fields")
        scaler = FeatureScaler(means, scales)
        framed.append((arm, "train", scaler.means, scaler.scales))
    return tuple(framed)


def admit_replay_inputs(inputs: ReplayInputs, pins: ReplayPins) -> ReplayAdmission:
    """Check minimal replay records against independently supplied trusted pins."""
    if type(inputs) is not ReplayInputs or type(pins) is not ReplayPins:
        raise ValueError("expected replay inputs and separate trusted pins")
    prefix = _prefix_record(inputs.prefix)
    if prefix != _prefix_record(pins.prefix):
        raise ValueError("asserted development prefix differs from the trusted pin")
    if not all(
        _is_sha256(value)
        for value in (
            pins.checkpoint_roster_sha256,
            pins.scalers_sha256,
            pins.lock_sha256,
        )
    ):
        raise ValueError("invalid trusted replay pin digest")

    lock = _lock_record(inputs.lock)
    if _identity("lock", prefix, lock) != pins.lock_sha256:
        raise ValueError("replay lock identity differs from the trusted pin")
    checkpoints = _checkpoint_records(inputs.checkpoints, lock[1])
    if (
        _identity("checkpoints", prefix, lock, checkpoints)
        != pins.checkpoint_roster_sha256
    ):
        raise ValueError("checkpoint roster identity differs from the trusted pin")
    scalers = _scaler_records(inputs.scalers, lock[1])
    if _identity("scalers", prefix, lock, scalers) != pins.scalers_sha256:
        raise ValueError("scaler roster identity differs from the trusted pin")
    return ReplayAdmission(inputs, pins)
