"""VCA / RMS Compressor with soft knee, optional external sidechain, bounded
lookahead (``0.0..=50.0 ms``), and multichannel linked/unlinked detection (``DAW05``).
"""

from __future__ import annotations

import math
from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass
from enum import Enum

from daw_eq_dynamics.error import (
    MAX_ATTACK_MS,
    MAX_KNEE_DB,
    MAX_LOOKAHEAD_MS,
    MAX_MAKEUP_DB,
    MAX_RATIO,
    MAX_RELEASE_MS,
    MAX_RMS_WINDOW_MS,
    MAX_THRESHOLD_DB,
    MIN_GAIN_DB,
    MIN_KNEE_DB,
    MIN_MAKEUP_DB,
    MIN_RATIO,
    MIN_RMS_WINDOW_MS,
    MIN_THRESHOLD_DB,
    EqDynamicsError,
    ScaledPower,
    ScaledSqAccum,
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


class DetectionMode(Enum):
    """Level-detection mode for ``Compressor``."""

    PEAK = "Peak"
    RMS = "Rms"


@dataclass(frozen=True, slots=True)
class CompressorConfig:
    """Configuration for ``Compressor``."""

    mode: DetectionMode = DetectionMode.PEAK
    threshold_db: float = -18.0
    ratio: float = 4.0
    knee_db: float = 6.0
    attack_ms: float = 10.0
    release_ms: float = 100.0
    makeup_db: float = 0.0
    lookahead_ms: float = 0.0
    rms_window_ms: float = 10.0
    link_channels: bool = True


@dataclass(frozen=True, slots=True)
class CompressorTelemetry:
    """Telemetry emitted by ``Compressor.process_block``."""

    max_gain_reduction_db: float
    peak_detector_db: float


@dataclass(frozen=True, slots=True)
class _ValidatedCompressor:
    config: CompressorConfig
    attack_coeff: float
    release_coeff: float
    rms_coeff: float
    makeup_linear: float
    lookahead_frames: int


class Compressor:
    """VCA / RMS Compressor (``DAW05``)."""

    def __init__(
        self,
        sample_rate_hz: float,
        channels: int,
        config: CompressorConfig | None = None,
    ) -> None:
        cfg = CompressorConfig() if config is None else config
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channels(channels)
        validated = _validate_compressor_config(sr, cfg)

        self._sample_rate_hz: float = sr
        self._channels: int = ch
        self._config: CompressorConfig = validated.config
        self._attack_coeff: float = validated.attack_coeff
        self._release_coeff: float = validated.release_coeff
        self._rms_coeff: float = validated.rms_coeff
        self._makeup_linear: float = validated.makeup_linear
        self._lookahead_frames: int = validated.lookahead_frames
        self._delay_lines: list[list[float]] = (
            [[0.0] * validated.lookahead_frames for _ in range(ch)]
            if validated.lookahead_frames > 0
            else []
        )
        self._delay_pos: int = 0
        self._gr_db: list[float] = [0.0] * ch
        self._rms_power: list[ScaledPower] = [ScaledPower() for _ in range(ch)]

    def clone(self) -> Compressor:
        """Return an independent copy of this compressor."""
        copy_comp = Compressor.__new__(Compressor)
        copy_comp._sample_rate_hz = self._sample_rate_hz
        copy_comp._channels = self._channels
        copy_comp._config = self._config
        copy_comp._attack_coeff = self._attack_coeff
        copy_comp._release_coeff = self._release_coeff
        copy_comp._rms_coeff = self._rms_coeff
        copy_comp._makeup_linear = self._makeup_linear
        copy_comp._lookahead_frames = self._lookahead_frames
        copy_comp._delay_lines = [line.copy() for line in self._delay_lines]
        copy_comp._delay_pos = self._delay_pos
        copy_comp._gr_db = self._gr_db.copy()
        copy_comp._rms_power = [p.clone() for p in self._rms_power]
        return copy_comp

    def _assign_from(self, other: Compressor) -> None:
        self._config = other._config
        self._attack_coeff = other._attack_coeff
        self._release_coeff = other._release_coeff
        self._rms_coeff = other._rms_coeff
        self._makeup_linear = other._makeup_linear
        self._lookahead_frames = other._lookahead_frames
        self._delay_lines = other._delay_lines
        self._delay_pos = other._delay_pos
        self._gr_db = other._gr_db
        self._rms_power = other._rms_power

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Compressor):
            return NotImplemented
        return (
            self._sample_rate_hz == other._sample_rate_hz
            and self._channels == other._channels
            and self._config == other._config
            and self._attack_coeff == other._attack_coeff
            and self._release_coeff == other._release_coeff
            and self._rms_coeff == other._rms_coeff
            and self._makeup_linear == other._makeup_linear
            and self._lookahead_frames == other._lookahead_frames
            and self._delay_lines == other._delay_lines
            and self._delay_pos == other._delay_pos
            and self._gr_db == other._gr_db
            and self._rms_power == other._rms_power
        )

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._sample_rate_hz

    def channels(self) -> int:
        """Configured channel count."""
        return self._channels

    def config(self) -> CompressorConfig:
        """Current validated configuration."""
        return self._config

    def lookahead_frames(self) -> int:
        """Lookahead delay in discrete sample frames."""
        return self._lookahead_frames

    def set_config(self, config: CompressorConfig) -> None:
        """Atomically update configuration (leaves state unchanged if invalid)."""
        validated = _validate_compressor_config(self._sample_rate_hz, config)
        if validated.lookahead_frames != self._lookahead_frames:
            self._delay_lines = (
                [[0.0] * validated.lookahead_frames for _ in range(self._channels)]
                if validated.lookahead_frames > 0
                else []
            )
            self._delay_pos = 0
        self._config = validated.config
        self._attack_coeff = validated.attack_coeff
        self._release_coeff = validated.release_coeff
        self._rms_coeff = validated.rms_coeff
        self._makeup_linear = validated.makeup_linear
        self._lookahead_frames = validated.lookahead_frames

    def reset(self) -> None:
        """Reset delay lines and envelope followers to idle zero state."""
        for line in self._delay_lines:
            line[:] = [0.0] * len(line)
        self._delay_pos = 0
        self._gr_db = [0.0] * self._channels
        self._rms_power = [ScaledPower() for _ in range(self._channels)]

    def process_block(
        self,
        channels: Sequence[MutableSequence[float]],
        sidechain: Sequence[Sequence[float]] | None = None,
    ) -> CompressorTelemetry:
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

    def _update_channel_gr(self, slot: int, det_level: float) -> tuple[float, float]:
        target_gr = soft_knee_gain_reduction_db(
            det_level,
            self._config.threshold_db,
            self._config.ratio,
            self._config.knee_db,
        )
        coeff = (
            self._attack_coeff
            if target_gr < self._gr_db[slot]
            else self._release_coeff
        )
        gr = min(
            flush_denormal_unchecked(
                coeff * self._gr_db[slot] + (1.0 - coeff) * target_gr
            ),
            0.0,
        )
        self._gr_db[slot] = gr
        lin_gain = db_to_linear(gr) * self._makeup_linear
        if not math.isfinite(lin_gain):
            raise EqDynamicsError.non_finite_output()
        return gr, lin_gain

    def _apply_gain_to_sample(
        self, ch: int, in_sample: float, lin_gain: float
    ) -> float:
        dry = self._push_pop_delay(ch, in_sample)
        out = dry * lin_gain
        if not math.isfinite(out):
            raise EqDynamicsError.non_finite_output()
        return flush_denormal_unchecked(out)

    def _process_block_staged(
        self,
        channels: list[list[float]],
        frames: int,
        sidechain: list[list[float]] | None,
    ) -> CompressorTelemetry:
        max_gr_db = 0.0
        peak_detector_amp = 0.0
        is_rms = self._config.mode is DetectionMode.RMS

        for f in range(frames):
            if self._config.link_channels:
                sc_amp = 0.0
                frame_sq = ScaledSqAccum()
                sc_count = len(sidechain) if sidechain is not None else self._channels
                for c in range(sc_count):
                    raw = sidechain[c][f] if sidechain is not None else channels[c][f]
                    s = flush_denormal_unchecked(raw)
                    a = abs(s)
                    if a > sc_amp:
                        sc_amp = a
                    frame_sq.add_sample(s)

                if is_rms:
                    mean_power = frame_sq.mean_power(sc_count)
                    det_level = self._rms_power[0].ema_step(self._rms_coeff, mean_power)
                else:
                    det_level = sc_amp

                if det_level > peak_detector_amp:
                    peak_detector_amp = det_level

                gr, lin_gain = self._update_channel_gr(0, det_level)
                if gr < max_gr_db:
                    max_gr_db = gr

                for ch in range(self._channels):
                    in_s = flush_denormal_unchecked(channels[ch][f])
                    channels[ch][f] = self._apply_gain_to_sample(ch, in_s, lin_gain)
            else:
                for ch in range(self._channels):
                    in_s = flush_denormal_unchecked(channels[ch][f])
                    if sidechain is not None:
                        idx = 0 if len(sidechain) == 1 else ch
                        sc_s = flush_denormal_unchecked(sidechain[idx][f])
                    else:
                        sc_s = in_s
                    if is_rms:
                        frame_sq = ScaledSqAccum()
                        frame_sq.add_sample(sc_s)
                        det_level = self._rms_power[ch].ema_step(
                            self._rms_coeff, frame_sq.mean_power(1)
                        )
                    else:
                        det_level = abs(sc_s)

                    if det_level > peak_detector_amp:
                        peak_detector_amp = det_level

                    gr, lin_gain = self._update_channel_gr(ch, det_level)
                    if gr < max_gr_db:
                        max_gr_db = gr

                    channels[ch][f] = self._apply_gain_to_sample(ch, in_s, lin_gain)

            if self._lookahead_frames > 0:
                self._delay_pos = (self._delay_pos + 1) % self._lookahead_frames

        return CompressorTelemetry(
            max_gain_reduction_db=flush_denormal_unchecked(max_gr_db),
            peak_detector_db=linear_to_db_floored(peak_detector_amp, MIN_GAIN_DB),
        )

    def _push_pop_delay(self, ch: int, sample: float) -> float:
        if self._lookahead_frames == 0:
            return sample
        line = self._delay_lines[ch]
        delayed = line[self._delay_pos]
        line[self._delay_pos] = sample
        return delayed


def _validate_compressor_config(
    sample_rate_hz: float, config: CompressorConfig
) -> _ValidatedCompressor:
    if not isinstance(config, CompressorConfig):
        raise EqDynamicsError.out_of_range("config", "expected CompressorConfig")
    if not isinstance(config.mode, DetectionMode):
        raise EqDynamicsError.out_of_range("mode", "invalid DetectionMode")
    if not isinstance(config.link_channels, bool):
        raise EqDynamicsError.out_of_range("link_channels", "must be a bool")

    threshold_db = validate_range(
        "threshold_db", config.threshold_db, MIN_THRESHOLD_DB, MAX_THRESHOLD_DB
    )
    ratio = validate_positive_nonzero("ratio", config.ratio, MIN_RATIO, MAX_RATIO)
    knee_db = validate_range("knee_db", config.knee_db, MIN_KNEE_DB, MAX_KNEE_DB)
    attack_ms = validate_range("attack_ms", config.attack_ms, 0.0, MAX_ATTACK_MS)
    release_ms = validate_range("release_ms", config.release_ms, 0.0, MAX_RELEASE_MS)
    makeup_db = validate_range(
        "makeup_db", config.makeup_db, MIN_MAKEUP_DB, MAX_MAKEUP_DB
    )
    lookahead_ms = validate_range(
        "lookahead_ms", config.lookahead_ms, 0.0, MAX_LOOKAHEAD_MS
    )
    rms_window_ms = validate_positive_nonzero(
        "rms_window_ms",
        config.rms_window_ms,
        MIN_RMS_WINDOW_MS,
        MAX_RMS_WINDOW_MS,
    )

    lookahead_frames = ms_to_samples(
        "lookahead_ms", lookahead_ms, MAX_LOOKAHEAD_MS, sample_rate_hz
    )
    attack_coeff = time_constant_coeff(attack_ms, sample_rate_hz)
    release_coeff = time_constant_coeff(release_ms, sample_rate_hz)
    rms_coeff = time_constant_coeff(rms_window_ms, sample_rate_hz)
    makeup_linear = db_to_linear(makeup_db)

    clean = CompressorConfig(
        mode=config.mode,
        threshold_db=threshold_db,
        ratio=ratio,
        knee_db=knee_db,
        attack_ms=attack_ms,
        release_ms=release_ms,
        makeup_db=makeup_db,
        lookahead_ms=lookahead_ms,
        rms_window_ms=rms_window_ms,
        link_channels=config.link_channels,
    )
    return _ValidatedCompressor(
        config=clean,
        attack_coeff=attack_coeff,
        release_coeff=release_coeff,
        rms_coeff=rms_coeff,
        makeup_linear=makeup_linear,
        lookahead_frames=lookahead_frames,
    )


def soft_knee_gain_reduction_db(
    level_linear: float,
    threshold_db: float,
    ratio: float,
    knee_db: float,
) -> float:
    """C1-continuous soft-knee gain reduction computation (returns ``<= 0.0`` dB)."""
    if not math.isfinite(level_linear):
        raise EqDynamicsError.non_finite_output()
    if level_linear <= 0.0:
        return 0.0
    x_db = max(20.0 * math.log10(level_linear), -240.0)
    diff = x_db - threshold_db
    inv_ratio_minus_one = (1.0 / ratio) - 1.0

    if knee_db <= 0.0:
        gr = inv_ratio_minus_one * diff if diff > 0.0 else 0.0
    else:
        half_knee = 0.5 * knee_db
        if diff <= -half_knee:
            gr = 0.0
        elif diff >= half_knee:
            gr = inv_ratio_minus_one * diff
        else:
            d = diff + half_knee
            gr = inv_ratio_minus_one * (d * d) / (2.0 * knee_db)

    if not math.isfinite(gr):
        raise EqDynamicsError.non_finite_output()
    return flush_denormal_unchecked(min(gr, 0.0))
