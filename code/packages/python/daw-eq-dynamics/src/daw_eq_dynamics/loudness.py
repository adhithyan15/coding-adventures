"""ITU-R BS.1770-4 Loudness (Momentary, Short-Term, Integrated Gated LUFS),
RMS, and 4x Polyphase True-Peak Meter (``DAW05``).
"""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import dataclass

from daw_eq_dynamics.eq import verify_biquad_poles
from daw_eq_dynamics.error import (
    MIN_GAIN_DB,
    EqDynamicsError,
    ScaledPower,
    ScaledSqAccum,
    eval_polyphase_window,
    flush_denormal_unchecked,
    linear_to_db_floored,
    round_half_away_from_zero,
    validate_channels,
    validate_finite,
    validate_loudness_sample_rate,
    validate_readonly_audio_block,
)

_ABSOLUTE_GATE_LUFS: float = -70.0
_RELATIVE_GATE_OFFSET_LU: float = -10.0
_SHORT_TERM_SUBBLOCKS: int = 30
_MOMENTARY_SUBBLOCKS: int = 4

_HIST_MIN_LUFS: float = -120.0
_HIST_MAX_LUFS: float = 20.0
_HIST_BIN_WIDTH_LU: float = 0.01
_HIST_NUM_BINS: int = 14_000

SURROUND_WEIGHT: float = 1.412_537_544_622_754_4
"""Surround channel power weight (``+1.5 dB = 10^(1.5 / 10)``) per ITU-R BS.1770-4."""


@dataclass(frozen=True, slots=True)
class LoudnessSnapshot:
    """Loudness and peak measurement snapshot returned by ``LoudnessMeter``."""

    momentary_lufs: float
    short_term_lufs: float
    integrated_lufs: float
    rms_linear: float
    rms_dbfs: float
    sample_peak: float
    true_peak: float
    true_peak_dbfs: float


@dataclass(frozen=True, slots=True)
class _KWeightBiquad:
    b0: float
    b1: float
    b2: float
    a1: float
    a2: float

    def step(self, x: float, state: list[float]) -> float:
        y = self.b0 * x + state[0]
        s0_next = self.b1 * x - self.a1 * y + state[1]
        s1_next = self.b2 * x - self.a2 * y
        if (
            not math.isfinite(y)
            or not math.isfinite(s0_next)
            or not math.isfinite(s1_next)
        ):
            raise EqDynamicsError.non_finite_output()
        state[0] = flush_denormal_unchecked(s0_next)
        state[1] = flush_denormal_unchecked(s1_next)
        return flush_denormal_unchecked(y)


class LoudnessMeter:
    """ITU-R BS.1770-4 LUFS, RMS, and 4x Polyphase True-Peak Meter (``DAW05``)."""

    def __init__(self, sample_rate_hz: float, channels: int) -> None:
        ch = validate_channels(channels)
        weights = _default_channel_weights(ch)
        self._init_with_weights(sample_rate_hz, weights)

    @classmethod
    def with_channel_weights(
        cls, sample_rate_hz: float, channel_weights: Sequence[float]
    ) -> LoudnessMeter:
        """Construct a ``LoudnessMeter`` with explicit non-negative finite weights."""
        if not isinstance(channel_weights, Sequence) or isinstance(
            channel_weights, str | bytes | bytearray
        ):
            raise EqDynamicsError.shape_mismatch(
                "channel_weights must be a sequence of floats"
            )
        meter = cls.__new__(cls)
        meter._init_with_weights(sample_rate_hz, channel_weights)
        return meter

    def _init_with_weights(
        self, sample_rate_hz: float, channel_weights: Sequence[float]
    ) -> None:
        sr = validate_loudness_sample_rate(sample_rate_hz)
        ch = validate_channels(len(channel_weights))
        weights: list[float] = []
        for w in channel_weights:
            wf = validate_finite("channel_weight", w)
            if not (0.0 <= wf <= 16.0):
                raise EqDynamicsError.out_of_range(
                    "channel_weight", f"must be in [0.0, 16.0], got {wf}"
                )
            weights.append(flush_denormal_unchecked(wf))

        stage1, stage2 = _design_k_weighting(sr)
        hop_frames = max(round_half_away_from_zero(0.1 * sr), 1)

        self._sample_rate_hz: float = sr
        self._channels: int = ch
        self._channel_weights: list[float] = weights
        self._stage1: _KWeightBiquad = stage1
        self._stage2: _KWeightBiquad = stage2
        self._stage1_state: list[list[float]] = [[0.0, 0.0] for _ in range(ch)]
        self._stage2_state: list[list[float]] = [[0.0, 0.0] for _ in range(ch)]
        self._hop_frames: int = hop_frames
        self._hop_accum_sq: list[ScaledSqAccum] = [ScaledSqAccum() for _ in range(ch)]
        self._hop_pos: int = 0
        self._subblocks: list[ScaledPower] = [
            ScaledPower() for _ in range(_SHORT_TERM_SUBBLOCKS)
        ]
        self._subblock_head: int = 0
        self._subblock_count: int = 0
        self._hist_bins: dict[int, tuple[int, ScaledPower]] = {}
        self._total_frames: int = 0
        self._total_unweighted_sq: ScaledSqAccum = ScaledSqAccum()
        self._sample_peak: float = 0.0
        self._true_peak: float = 0.0
        self._tp_hist: list[tuple[float, float, float]] = [
            (0.0, 0.0, 0.0) for _ in range(ch)
        ]

    def clone(self) -> LoudnessMeter:
        """Return an independent copy of this loudness meter."""
        copy_m = LoudnessMeter.__new__(LoudnessMeter)
        copy_m._sample_rate_hz = self._sample_rate_hz
        copy_m._channels = self._channels
        copy_m._channel_weights = self._channel_weights.copy()
        copy_m._stage1 = self._stage1
        copy_m._stage2 = self._stage2
        copy_m._stage1_state = [s.copy() for s in self._stage1_state]
        copy_m._stage2_state = [s.copy() for s in self._stage2_state]
        copy_m._hop_frames = self._hop_frames
        copy_m._hop_accum_sq = [acc.clone() for acc in self._hop_accum_sq]
        copy_m._hop_pos = self._hop_pos
        copy_m._subblocks = [sb.clone() for sb in self._subblocks]
        copy_m._subblock_head = self._subblock_head
        copy_m._subblock_count = self._subblock_count
        copy_m._hist_bins = {
            b: (c, p.clone()) for b, (c, p) in self._hist_bins.items()
        }
        copy_m._total_frames = self._total_frames
        copy_m._total_unweighted_sq = self._total_unweighted_sq.clone()
        copy_m._sample_peak = self._sample_peak
        copy_m._true_peak = self._true_peak
        copy_m._tp_hist = self._tp_hist.copy()
        return copy_m

    def _assign_from(self, other: LoudnessMeter) -> None:
        self._stage1_state = other._stage1_state
        self._stage2_state = other._stage2_state
        self._hop_accum_sq = other._hop_accum_sq
        self._hop_pos = other._hop_pos
        self._subblocks = other._subblocks
        self._subblock_head = other._subblock_head
        self._subblock_count = other._subblock_count
        self._hist_bins = other._hist_bins
        self._total_frames = other._total_frames
        self._total_unweighted_sq = other._total_unweighted_sq
        self._sample_peak = other._sample_peak
        self._true_peak = other._true_peak
        self._tp_hist = other._tp_hist

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, LoudnessMeter):
            return NotImplemented
        return (
            self._sample_rate_hz == other._sample_rate_hz
            and self._channels == other._channels
            and self._channel_weights == other._channel_weights
            and self._stage1 == other._stage1
            and self._stage2 == other._stage2
            and self._stage1_state == other._stage1_state
            and self._stage2_state == other._stage2_state
            and self._hop_frames == other._hop_frames
            and self._hop_accum_sq == other._hop_accum_sq
            and self._hop_pos == other._hop_pos
            and self._subblocks == other._subblocks
            and self._subblock_head == other._subblock_head
            and self._subblock_count == other._subblock_count
            and self._hist_bins == other._hist_bins
            and self._total_frames == other._total_frames
            and self._total_unweighted_sq == other._total_unweighted_sq
            and self._sample_peak == other._sample_peak
            and self._true_peak == other._true_peak
            and self._tp_hist == other._tp_hist
        )

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._sample_rate_hz

    def channels(self) -> int:
        """Configured channel count."""
        return self._channels

    def channel_weights(self) -> tuple[float, ...]:
        """Configured ITU-R BS.1770 channel weights."""
        return tuple(self._channel_weights)

    def hop_frames(self) -> int:
        """Discrete ``100 ms`` gating hop size in frames."""
        return self._hop_frames

    def reset(self) -> None:
        """Reset all filters, sub-blocks, gating histogram, and peak meters."""
        for s in self._stage1_state:
            s[0] = 0.0
            s[1] = 0.0
        for s in self._stage2_state:
            s[0] = 0.0
            s[1] = 0.0
        for acc in self._hop_accum_sq:
            acc.reset()
        self._hop_pos = 0
        self._subblocks = [ScaledPower() for _ in range(_SHORT_TERM_SUBBLOCKS)]
        self._subblock_head = 0
        self._subblock_count = 0
        self._hist_bins.clear()
        self._total_frames = 0
        self._total_unweighted_sq.reset()
        self._sample_peak = 0.0
        self._true_peak = 0.0
        self._tp_hist = [(0.0, 0.0, 0.0) for _ in range(self._channels)]

    def process_block(
        self, channels: Sequence[Sequence[float]]
    ) -> LoudnessSnapshot:
        """Feed a read-only multi-channel block and return ``LoudnessSnapshot``."""
        frames, clean_channels = validate_readonly_audio_block(
            self._channels, channels
        )
        trial = self.clone()
        snap = trial._process_block_staged(clean_channels, frames)
        self._assign_from(trial)
        return snap

    def _process_block_staged(
        self, channels: list[list[float]], frames: int
    ) -> LoudnessSnapshot:
        for f in range(frames):
            for ch in range(self._channels):
                s = flush_denormal_unchecked(channels[ch][f])
                abs_s = abs(s)
                if abs_s > self._sample_peak:
                    self._sample_peak = abs_s
                if abs_s > self._true_peak:
                    self._true_peak = abs_s

                h0, h1, h2 = self._tp_hist[ch]
                if self._total_frames >= 2:
                    tp = eval_polyphase_window(h0, h1, h2, s)
                    if tp > self._true_peak:
                        self._true_peak = tp
                self._tp_hist[ch] = (h1, h2, s)

                self._total_unweighted_sq.add_sample(s)

                k1 = self._stage1.step(s, self._stage1_state[ch])
                k2 = self._stage2.step(k1, self._stage2_state[ch])
                self._hop_accum_sq[ch].add_sample(k2)

            self._total_frames += 1
            self._hop_pos += 1
            if self._hop_pos == self._hop_frames:
                self._commit_hop()

        return self.snapshot()

    def snapshot(self) -> LoudnessSnapshot:
        """Compute the current ``LoudnessSnapshot`` without advancing frames."""
        momentary_power = self._window_mean_power(_MOMENTARY_SUBBLOCKS)
        short_term_power = self._window_mean_power(_SHORT_TERM_SUBBLOCKS)

        momentary_lufs = _power_to_lufs_floored(momentary_power)
        short_term_lufs = _power_to_lufs_floored(short_term_power)
        integrated_lufs = self._compute_integrated_lufs()

        total_samples = self._total_frames * self._channels
        rms_linear = self._total_unweighted_sq.mean_rms(total_samples)

        true_peak = self._true_peak
        if self._total_frames >= 2:
            for h0, h1, h2 in self._tp_hist:
                true_peak = max(true_peak, eval_polyphase_window(h0, h1, h2, 0.0))
                true_peak = max(true_peak, eval_polyphase_window(h1, h2, 0.0, 0.0))
        clean_tp = flush_denormal_unchecked(true_peak)

        return LoudnessSnapshot(
            momentary_lufs=momentary_lufs,
            short_term_lufs=short_term_lufs,
            integrated_lufs=integrated_lufs,
            rms_linear=rms_linear,
            rms_dbfs=linear_to_db_floored(rms_linear, MIN_GAIN_DB),
            sample_peak=flush_denormal_unchecked(self._sample_peak),
            true_peak=clean_tp,
            true_peak_dbfs=linear_to_db_floored(clean_tp, MIN_GAIN_DB),
        )

    def _commit_hop(self) -> None:
        weighted_power = ScaledPower()
        for ch, acc in enumerate(self._hop_accum_sq):
            ch_mean = acc.mean_power(self._hop_frames)
            weighted_power.add_weighted(ch_mean, self._channel_weights[ch])

        self._subblocks[self._subblock_head] = weighted_power
        self._subblock_head = (self._subblock_head + 1) % _SHORT_TERM_SUBBLOCKS
        self._subblock_count += 1
        for acc in self._hop_accum_sq:
            acc.reset()
        self._hop_pos = 0

        if self._subblock_count >= _MOMENTARY_SUBBLOCKS:
            block_power = self._completed_window_mean(_MOMENTARY_SUBBLOCKS)
            lufs = block_power.to_lufs()
            if lufs is not None and lufs > _ABSOLUTE_GATE_LUFS:
                b = _lufs_to_bin(lufs)
                entry = self._hist_bins.get(b)
                if entry is None:
                    bin_power = ScaledPower()
                    bin_power.add_weighted(block_power, 1.0)
                    self._hist_bins[b] = (1, bin_power)
                else:
                    c, bin_power = entry
                    bin_power.add_weighted(block_power, 1.0)
                    self._hist_bins[b] = (c + 1, bin_power)

    def _completed_window_mean(self, max_subblocks: int) -> ScaledPower:
        count = min(self._subblock_count, max_subblocks)
        if count == 0:
            return ScaledPower()
        total = ScaledPower()
        for k in range(1, count + 1):
            idx = (
                self._subblock_head + _SHORT_TERM_SUBBLOCKS - k
            ) % _SHORT_TERM_SUBBLOCKS
            total.add_weighted(self._subblocks[idx], 1.0)
        return total.div_count(count)

    def _window_mean_power(self, max_subblocks: int) -> ScaledPower:
        if self._subblock_count > 0:
            return self._completed_window_mean(max_subblocks)
        if self._hop_pos == 0:
            return ScaledPower()
        weighted = ScaledPower()
        for ch, acc in enumerate(self._hop_accum_sq):
            ch_mean = acc.mean_power(self._hop_pos)
            weighted.add_weighted(ch_mean, self._channel_weights[ch])
        return weighted

    def _compute_integrated_lufs(self) -> float:
        abs_count = 0
        abs_power_sum = ScaledPower()
        for c, bp in self._hist_bins.values():
            abs_count += c
            abs_power_sum.add_weighted(bp, 1.0)
        abs_mean = abs_power_sum.div_count(abs_count)
        abs_lufs = abs_mean.to_lufs()
        if abs_lufs is None:
            return MIN_GAIN_DB
        rel_threshold = abs_lufs + _RELATIVE_GATE_OFFSET_LU

        rel_count = 0
        rel_power_sum = ScaledPower()
        for c, bp in self._hist_bins.values():
            bin_lufs = bp.div_count(c).to_lufs()
            if bin_lufs is not None and bin_lufs > rel_threshold:
                rel_count += c
                rel_power_sum.add_weighted(bp, 1.0)
        if rel_count == 0:
            return MIN_GAIN_DB
        return _power_to_lufs_floored(rel_power_sum.div_count(rel_count))


def _lufs_to_bin(lufs: float) -> int:
    if lufs <= _HIST_MIN_LUFS:
        return 0
    if lufs >= _HIST_MAX_LUFS:
        return _HIST_NUM_BINS - 1
    idx = int(math.floor((lufs - _HIST_MIN_LUFS) / _HIST_BIN_WIDTH_LU))
    return min(idx, _HIST_NUM_BINS - 1)


def _power_to_lufs_floored(power: ScaledPower) -> float:
    lufs = power.to_lufs()
    if lufs is None:
        return MIN_GAIN_DB
    return flush_denormal_unchecked(max(lufs, MIN_GAIN_DB))


def _default_channel_weights(channels: int) -> list[float]:
    if channels <= 3:
        return [1.0] * channels
    if channels == 4:
        return [1.0, 1.0, SURROUND_WEIGHT, SURROUND_WEIGHT]
    if channels == 5:
        return [1.0, 1.0, 1.0, SURROUND_WEIGHT, SURROUND_WEIGHT]
    w = [1.0] * channels
    w[3] = 0.0
    w[4] = SURROUND_WEIGHT
    w[5] = SURROUND_WEIGHT
    return w


def _design_k_weighting(fs: float) -> tuple[_KWeightBiquad, _KWeightBiquad]:
    if abs(fs - 48_000.0) <= 1.0e-6:
        s1 = _KWeightBiquad(
            b0=1.535_124_859_586_97,
            b1=-2.691_696_189_406_38,
            b2=1.198_392_810_852_85,
            a1=-1.690_659_293_182_41,
            a2=0.732_480_774_215_85,
        )
        s2 = _KWeightBiquad(
            b0=1.0,
            b1=-2.0,
            b2=1.0,
            a1=-1.990_047_454_833_98,
            a2=0.990_072_250_366_21,
        )
    else:
        f0_1 = 1_681.974_450_955_533
        db_gain = 3.999_843_853_973_347
        q1 = 0.707_175_236_955_419_6
        vh = math.pow(10.0, db_gain / 20.0)
        vb = math.pow(vh, 0.499_666_774_154_541_6)
        k1 = math.tan(math.pi * f0_1 / fs)
        d1 = 1.0 + k1 / q1 + k1 * k1
        s1 = _KWeightBiquad(
            b0=(vh + vb * k1 / q1 + k1 * k1) / d1,
            b1=2.0 * (k1 * k1 - vh) / d1,
            b2=(vh - vb * k1 / q1 + k1 * k1) / d1,
            a1=2.0 * (k1 * k1 - 1.0) / d1,
            a2=(1.0 - k1 / q1 + k1 * k1) / d1,
        )

        f0_2 = 38.135_470_876_024_44
        q2 = 0.500_327_037_323_877_3
        k2 = math.tan(math.pi * f0_2 / fs)
        d2 = 1.0 + k2 / q2 + k2 * k2
        s2 = _KWeightBiquad(
            b0=1.0,
            b1=-2.0,
            b2=1.0,
            a1=2.0 * (k2 * k2 - 1.0) / d2,
            a2=(1.0 - k2 / q2 + k2 * k2) / d2,
        )

    verify_biquad_poles(s1.a1, s1.a2)
    verify_biquad_poles(s2.a1, s2.a2)
    return s1, s2
