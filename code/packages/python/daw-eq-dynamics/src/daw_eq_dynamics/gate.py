"""Noise Gate / Downward Expander with hysteresis, attack/hold/release state
machine, attenuation floor/range dB, and optional external sidechain (``DAW05``).
"""

from __future__ import annotations

import math
from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass
from enum import Enum

from daw_eq_dynamics.error import (
    MAX_ATTACK_MS,
    MAX_GATE_FLOOR_DB,
    MAX_HOLD_MS,
    MAX_HYSTERESIS_DB,
    MAX_RATIO,
    MAX_RELEASE_MS,
    MIN_GAIN_DB,
    MIN_GATE_FLOOR_DB,
    MIN_HYSTERESIS_DB,
    MIN_RATIO,
    MIN_THRESHOLD_DB,
    EqDynamicsError,
    db_to_linear,
    flush_denormal_unchecked,
    linear_to_db_floored,
    ms_to_samples,
    time_constant_coeff,
    validate_channels,
    validate_mutable_audio_block,
    validate_positive_nonzero,
    validate_range,
    validate_sample_rate,
    validate_sidechain_block,
)


class GateState(Enum):
    """Operational phase of a ``NoiseGate`` detector channel."""

    CLOSED = "Closed"
    OPEN = "Open"
    HOLD = "Hold"


@dataclass(frozen=True, slots=True)
class NoiseGateConfig:
    """Configuration for ``NoiseGate``."""

    threshold_db: float = -40.0
    ratio: float = 10.0
    hysteresis_db: float = 4.0
    attack_ms: float = 1.0
    hold_ms: float = 50.0
    release_ms: float = 100.0
    floor_db: float = -80.0
    link_channels: bool = True


@dataclass(frozen=True, slots=True)
class GateTelemetry:
    """Telemetry emitted by ``NoiseGate.process_block``."""

    state: GateState
    min_gain_db: float
    peak_detector_db: float


class _GateChannel:
    __slots__ = ("state", "hold_remaining", "gain_db")

    def __init__(
        self, state: GateState, hold_remaining: int, gain_db: float
    ) -> None:
        self.state = state
        self.hold_remaining = hold_remaining
        self.gain_db = gain_db

    def clone(self) -> _GateChannel:
        return _GateChannel(self.state, self.hold_remaining, self.gain_db)

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, _GateChannel):
            return NotImplemented
        return (
            self.state is other.state
            and self.hold_remaining == other.hold_remaining
            and self.gain_db == other.gain_db
        )


@dataclass(frozen=True, slots=True)
class _ValidatedGate:
    config: NoiseGateConfig
    close_threshold_db: float
    attack_coeff: float
    release_coeff: float
    hold_samples: int


class NoiseGate:
    """Noise Gate / Downward Expander (``DAW05``)."""

    def __init__(
        self,
        sample_rate_hz: float,
        channels: int,
        config: NoiseGateConfig | None = None,
    ) -> None:
        cfg = NoiseGateConfig() if config is None else config
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channels(channels)
        validated = _validate_gate_config(sr, cfg)

        self._sample_rate_hz: float = sr
        self._channels: int = ch
        self._config: NoiseGateConfig = validated.config
        self._close_threshold_db: float = validated.close_threshold_db
        self._attack_coeff: float = validated.attack_coeff
        self._release_coeff: float = validated.release_coeff
        self._hold_samples: int = validated.hold_samples
        self._detectors: list[_GateChannel] = [
            _GateChannel(GateState.CLOSED, 0, validated.config.floor_db)
            for _ in range(ch)
        ]

    def clone(self) -> NoiseGate:
        """Return an independent copy of this noise gate."""
        copy_gate = NoiseGate.__new__(NoiseGate)
        copy_gate._sample_rate_hz = self._sample_rate_hz
        copy_gate._channels = self._channels
        copy_gate._config = self._config
        copy_gate._close_threshold_db = self._close_threshold_db
        copy_gate._attack_coeff = self._attack_coeff
        copy_gate._release_coeff = self._release_coeff
        copy_gate._hold_samples = self._hold_samples
        copy_gate._detectors = [det.clone() for det in self._detectors]
        return copy_gate

    def _assign_from(self, other: NoiseGate) -> None:
        self._detectors = other._detectors

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, NoiseGate):
            return NotImplemented
        return (
            self._sample_rate_hz == other._sample_rate_hz
            and self._channels == other._channels
            and self._config == other._config
            and self._close_threshold_db == other._close_threshold_db
            and self._attack_coeff == other._attack_coeff
            and self._release_coeff == other._release_coeff
            and self._hold_samples == other._hold_samples
            and self._detectors == other._detectors
        )

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._sample_rate_hz

    def channels(self) -> int:
        """Configured channel count."""
        return self._channels

    def config(self) -> NoiseGateConfig:
        """Current validated configuration."""
        return self._config

    def close_threshold_db(self) -> float:
        """Close threshold (``threshold_db - hysteresis_db``)."""
        return self._close_threshold_db

    def state(self) -> GateState:
        """Current gate state for channel 0 (or shared detector when linked)."""
        return self._detectors[0].state

    def set_config(self, config: NoiseGateConfig) -> None:
        """Atomically update gate configuration."""
        validated = _validate_gate_config(self._sample_rate_hz, config)
        self._config = validated.config
        self._close_threshold_db = validated.close_threshold_db
        self._attack_coeff = validated.attack_coeff
        self._release_coeff = validated.release_coeff
        self._hold_samples = validated.hold_samples
        for det in self._detectors:
            det.gain_db = min(max(det.gain_db, self._config.floor_db), 0.0)
            det.hold_remaining = min(det.hold_remaining, self._hold_samples)

    def reset(self) -> None:
        """Reset gate detectors to closed state at ``floor_db``."""
        for det in self._detectors:
            det.state = GateState.CLOSED
            det.hold_remaining = 0
            det.gain_db = self._config.floor_db

    def process_block(
        self, channels: Sequence[MutableSequence[float]]
    ) -> GateTelemetry:
        """Process ``channels`` in-place using self-keyed detection."""
        return self.process_block_with_sidechain(channels, None)

    def process_block_with_sidechain(
        self,
        channels: Sequence[MutableSequence[float]],
        sidechain: Sequence[Sequence[float]] | None = None,
    ) -> GateTelemetry:
        """Process ``channels`` in-place with optional external ``sidechain``."""
        frames, staged_out = validate_mutable_audio_block(self._channels, channels)
        staged_sc: list[list[float]] | None = None
        if sidechain is not None:
            staged_sc = validate_sidechain_block(self._channels, frames, sidechain)

        trial = self.clone()
        tel = trial._process_block_staged(staged_out, frames, staged_sc)
        for dst, src in zip(channels, staged_out, strict=True):
            dst[:] = src
        self._assign_from(trial)
        return tel

    def _process_block_staged(
        self,
        channels: list[list[float]],
        frames: int,
        sidechain: list[list[float]] | None,
    ) -> GateTelemetry:
        min_gain_db = 0.0
        peak_detector_amp = 0.0

        for f in range(frames):
            if self._config.link_channels:
                amp = 0.0
                sc_count = len(sidechain) if sidechain is not None else self._channels
                for c in range(sc_count):
                    raw = sidechain[c][f] if sidechain is not None else channels[c][f]
                    a = abs(flush_denormal_unchecked(raw))
                    if a > amp:
                        amp = a
                if amp > peak_detector_amp:
                    peak_detector_amp = amp

                gain_db = self._step_detector(0, amp)
                if gain_db < min_gain_db:
                    min_gain_db = gain_db
                lin_gain = db_to_linear(gain_db)
                for ch_buf in channels:
                    in_s = flush_denormal_unchecked(ch_buf[f])
                    out = in_s * lin_gain
                    if not math.isfinite(out):
                        raise EqDynamicsError.non_finite_output()
                    ch_buf[f] = flush_denormal_unchecked(out)
            else:
                for ch in range(self._channels):
                    in_s = flush_denormal_unchecked(channels[ch][f])
                    if sidechain is not None:
                        idx = 0 if len(sidechain) == 1 else ch
                        sc_s = flush_denormal_unchecked(sidechain[idx][f])
                    else:
                        sc_s = in_s
                    amp = abs(sc_s)
                    if amp > peak_detector_amp:
                        peak_detector_amp = amp

                    gain_db = self._step_detector(ch, amp)
                    if gain_db < min_gain_db:
                        min_gain_db = gain_db
                    lin_gain = db_to_linear(gain_db)
                    out = in_s * lin_gain
                    if not math.isfinite(out):
                        raise EqDynamicsError.non_finite_output()
                    channels[ch][f] = flush_denormal_unchecked(out)

        return GateTelemetry(
            state=self._detectors[0].state,
            min_gain_db=flush_denormal_unchecked(min_gain_db),
            peak_detector_db=linear_to_db_floored(peak_detector_amp, MIN_GAIN_DB),
        )

    def _step_detector(self, ch: int, amp: float) -> float:
        level_db = -240.0 if amp <= 0.0 else max(20.0 * math.log10(amp), -240.0)
        if not math.isfinite(level_db):
            raise EqDynamicsError.non_finite_output()

        det = self._detectors[ch]
        if det.state is GateState.OPEN:
            if level_db >= self._close_threshold_db:
                det.hold_remaining = self._hold_samples
                target_gain_db = 0.0
            elif det.hold_remaining > 0:
                det.state = GateState.HOLD
                det.hold_remaining -= 1
                target_gain_db = 0.0
            else:
                det.state = GateState.CLOSED
                target_gain_db = _expander_gain_db(
                    level_db,
                    self._close_threshold_db,
                    self._config.ratio,
                    self._config.floor_db,
                )
        elif det.state is GateState.HOLD:
            if level_db >= self._close_threshold_db:
                det.state = GateState.OPEN
                det.hold_remaining = self._hold_samples
                target_gain_db = 0.0
            elif det.hold_remaining > 0:
                det.hold_remaining -= 1
                target_gain_db = 0.0
            else:
                det.state = GateState.CLOSED
                target_gain_db = _expander_gain_db(
                    level_db,
                    self._close_threshold_db,
                    self._config.ratio,
                    self._config.floor_db,
                )
        else:
            if level_db >= self._config.threshold_db:
                det.state = GateState.OPEN
                det.hold_remaining = self._hold_samples
                target_gain_db = 0.0
            else:
                target_gain_db = _expander_gain_db(
                    level_db,
                    self._config.threshold_db,
                    self._config.ratio,
                    self._config.floor_db,
                )

        coeff = (
            self._attack_coeff
            if target_gain_db > det.gain_db
            else self._release_coeff
        )
        next_gain = flush_denormal_unchecked(
            coeff * det.gain_db + (1.0 - coeff) * target_gain_db
        )
        next_gain = min(max(next_gain, self._config.floor_db), 0.0)
        det.gain_db = next_gain
        return next_gain


def _expander_gain_db(
    level_db: float, threshold_db: float, ratio: float, floor_db: float
) -> float:
    diff = level_db - threshold_db
    if diff >= 0.0:
        return 0.0
    return min(max((ratio - 1.0) * diff, floor_db), 0.0)


def _validate_gate_config(
    sample_rate_hz: float, config: NoiseGateConfig
) -> _ValidatedGate:
    if not isinstance(config, NoiseGateConfig):
        raise EqDynamicsError.out_of_range("config", "expected NoiseGateConfig")
    if not isinstance(config.link_channels, bool):
        raise EqDynamicsError.out_of_range("link_channels", "must be a bool")

    threshold_db = validate_range(
        "threshold_db", config.threshold_db, MIN_THRESHOLD_DB, 0.0
    )
    ratio = validate_positive_nonzero("ratio", config.ratio, MIN_RATIO, MAX_RATIO)
    hysteresis_db = validate_range(
        "hysteresis_db",
        config.hysteresis_db,
        MIN_HYSTERESIS_DB,
        MAX_HYSTERESIS_DB,
    )
    attack_ms = validate_range("attack_ms", config.attack_ms, 0.0, MAX_ATTACK_MS)
    hold_ms = validate_range("hold_ms", config.hold_ms, 0.0, MAX_HOLD_MS)
    release_ms = validate_range("release_ms", config.release_ms, 0.0, MAX_RELEASE_MS)
    floor_db = validate_range(
        "floor_db", config.floor_db, MIN_GATE_FLOOR_DB, MAX_GATE_FLOOR_DB
    )

    close_threshold_db = threshold_db - hysteresis_db
    attack_coeff = time_constant_coeff(attack_ms, sample_rate_hz)
    release_coeff = time_constant_coeff(release_ms, sample_rate_hz)
    hold_samples = ms_to_samples("hold_ms", hold_ms, MAX_HOLD_MS, sample_rate_hz)

    clean = NoiseGateConfig(
        threshold_db=threshold_db,
        ratio=ratio,
        hysteresis_db=hysteresis_db,
        attack_ms=attack_ms,
        hold_ms=hold_ms,
        release_ms=release_ms,
        floor_db=floor_db,
        link_channels=config.link_channels,
    )
    return _ValidatedGate(
        config=clean,
        close_threshold_db=close_threshold_db,
        attack_coeff=attack_coeff,
        release_coeff=release_coeff,
        hold_samples=hold_samples,
    )
