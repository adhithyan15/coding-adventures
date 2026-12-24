"""ITU-R BS.1770-4 Loudness Metering & True-Peak Normalization (``AUD04 §3``).

Literate Design Overview
------------------------

1. **Self-Contained K-Weighting Filter (``KWeightingFilter``)**:
   Cascades BS.1770-4 Stage 1 high-shelf pre-filter (``+4 dB`` above
   ``~1681.97 Hz``) and Stage 2 RLB high-pass (``~38.14 Hz``). Uses exact
   ITU-R BS.1770-4 Table 1 coefficients at ``48,000`` Hz and
   bilinear-transformed analog prototype coefficients across
   ``[8,000, 384,000]`` Hz. Every stage is proven BIBO-stable (``|p| < 1.0``)
   via ``verify_biquad_poles``.
2. **Channel Weights**:
   ``1.0`` for ``L/R/C`` (``1..=3`` ch), ``1.41`` (``+1.5 dB``) for surround
   channels when ``channels >= 4``, plus optional ``ChannelWeights.ITU_51_WITH_LFE``
   (``0.0`` on ch 3 LFE) and ``ChannelWeights.custom(...)``.
3. **Gated Loudness & LRA**:
   Computes ``100 ms`` Neumaier-compensated sub-block sums, then evaluates:
   - **Momentary**: ``400 ms`` sliding blocks (``100 ms`` hop).
   - **Short-Term**: ``3000 ms`` sliding blocks (``100 ms`` hop).
   - **Integrated LUFS**: ``-70.0 LKFS`` absolute gate followed by ``-10.0 LU``
     relative gate per ITU-R BS.1770-4.
   - **LRA**: EBU Tech 3342 Loudness Range (``P95 - P10`` over ``-20.0 LU``-gated
     Short-Term blocks).
4. **4x Polyphase True-Peak & ``normalize_lufs``**:
   Uses a 4-phase 48-tap (12 taps/phase, ``sum == 1.0`` per phase)
   Kaiser-windowed sinc interpolator to bound inter-sample peaks under
   ``true_peak_ceiling_dbtp``.
"""

from __future__ import annotations

import math
from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass
from typing import ClassVar

from audio_spectral_editor.error import (
    MAX_CHANNELS,
    MAX_INPUT_FRAMES,
    MAX_LUFS,
    MAX_SAMPLE_AMPLITUDE,
    MAX_TRUE_PEAK_DBTP,
    MIN_CHANNELS,
    MIN_LUFS,
    MIN_TRUE_PEAK_DBTP,
    SUBNORMAL_THRESHOLD,
    BiquadCoeffs,
    BiquadState,
    SpectralEditorError,
    WorkBudget,
    canonicalize_sample,
    canonicalize_scalar,
    db_to_linear,
    finalize_biquad,
    finish_output_sample,
    flush_denormal_unchecked,
    neumaier_add,
    validate_audio_block_with_budget,
    validate_budget_arg,
    validate_channels,
    validate_finite_range,
    validate_int_no_bool,
    validate_mutable_audio_block_with_budget,
    validate_sample_rate,
    validate_sequence_bounds,
    write_back_block_inplace,
)

_LUFS_OFFSET: float = -0.691
_ABSOLUTE_GATE_LUFS: float = -70.0
_INTEGRATED_REL_GATE_LU: float = -10.0
_LRA_REL_GATE_LU: float = -20.0
_SURROUND_WEIGHT: float = 1.41

_TRUE_PEAK_4X_PHASES: tuple[tuple[float, ...], ...] = (
    (0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
    (
        -0.002_219_205_771_647,
        0.009_415_582_054_955,
        -0.026_927_822_930_988,
        0.064_784_622_145_767,
        -0.157_976_270_417_561,
        0.895_783_078_900_285,
        0.286_407_790_608_447,
        -0.099_250_996_508_165,
        0.042_266_168_565_477,
        -0.016_437_240_659_960,
        0.004_915_372_018_941,
        -0.000_761_078_005_551,
    ),
    (
        -0.001_931_505_880_082,
        0.009_756_638_454_069,
        -0.029_947_091_501_604,
        0.074_125_630_109_520,
        -0.175_592_259_458_507,
        0.623_588_588_276_605,
        0.623_588_588_276_605,
        -0.175_592_259_458_507,
        0.074_125_630_109_520,
        -0.029_947_091_501_604,
        0.009_756_638_454_069,
        -0.001_931_505_880_082,
    ),
    (
        -0.000_761_078_005_551,
        0.004_915_372_018_941,
        -0.016_437_240_659_960,
        0.042_266_168_565_477,
        -0.099_250_996_508_165,
        0.286_407_790_608_447,
        0.895_783_078_900_285,
        -0.157_976_270_417_561,
        0.064_784_622_145_767,
        -0.026_927_822_930_988,
        0.009_415_582_054_955,
        -0.002_219_205_771_647,
    ),
)


@dataclass(frozen=True, slots=True)
class ChannelWeights:
    """Channel weighting policy for ITU-R BS.1770-4 loudness measurement."""

    mode: str = "auto"
    weights: tuple[float, ...] = ()

    AUTO: ClassVar[ChannelWeights]
    ITU_51_WITH_LFE: ClassVar[ChannelWeights]

    def __post_init__(self) -> None:
        if not isinstance(self.mode, str) or self.mode not in (
            "auto",
            "itu_51_with_lfe",
            "custom",
        ):
            raise SpectralEditorError.invalid_parameter(
                "mode",
                "ChannelWeights mode must be 'auto', 'itu_51_with_lfe', or 'custom'",
            )
        seq = validate_sequence_bounds(
            self.weights, "weights", max_len=MAX_CHANNELS, limit_name="MAX_CHANNELS"
        )
        if self.mode != "custom":
            if len(seq) != 0:
                raise SpectralEditorError.invalid_parameter(
                    "weights", f"weights must be empty for mode '{self.mode}'"
                )
            object.__setattr__(self, "weights", ())
        else:
            clean = tuple(
                validate_finite_range("channel_weight", w, 0.0, 10.0)
                for w in seq
            )
            object.__setattr__(self, "weights", clean)

    @classmethod
    def auto(cls) -> ChannelWeights:
        """Automatic BS.1770-4 weighting (``1.0`` L/R/C, ``1.41`` surround)."""
        return cls("auto", ())

    @classmethod
    def itu_51_with_lfe(cls) -> ChannelWeights:
        """5.1+ weighting with LFE excluded (``ch 3 = 0.0``)."""
        return cls("itu_51_with_lfe", ())

    @classmethod
    def custom(cls, weights: Sequence[float]) -> ChannelWeights:
        """Explicit per-channel non-negative weights in ``[0.0, 10.0]``."""
        seq = validate_sequence_bounds(
            weights, "weights", max_len=MAX_CHANNELS, limit_name="MAX_CHANNELS"
        )
        clean = tuple(
            validate_finite_range("channel_weight", w, 0.0, 10.0) for w in seq
        )
        return cls("custom", clean)


ChannelWeights.AUTO = ChannelWeights("auto", ())
ChannelWeights.ITU_51_WITH_LFE = ChannelWeights("itu_51_with_lfe", ())


def resolve_channel_weights(
    channels: int, policy: ChannelWeights
) -> list[float]:
    """Resolve BS.1770-4 channel weights for ``channels`` (``1..=16``)."""
    ch = validate_channels(channels)
    if not isinstance(policy, ChannelWeights):
        raise SpectralEditorError.invalid_parameter(
            "channel_weights", "must be a ChannelWeights instance"
        )
    if policy.mode == "auto":
        if ch <= 3:
            return [1.0] * ch
        return [1.0, 1.0, _SURROUND_WEIGHT, _SURROUND_WEIGHT] if ch == 4 else [
            1.0 if c < 3 else _SURROUND_WEIGHT for c in range(ch)
        ]
    if policy.mode == "itu_51_with_lfe":
        return [
            1.0 if c < 3 else (0.0 if c == 3 else _SURROUND_WEIGHT)
            for c in range(ch)
        ]
    if policy.mode == "custom":
        if len(policy.weights) != ch:
            raise SpectralEditorError.shape_mismatch(
                f"custom channel weights length {len(policy.weights)} != channels {ch}"
            )
        return [
            validate_finite_range("channel_weight", w, 0.0, 10.0)
            for w in policy.weights
        ]
    raise SpectralEditorError.invalid_parameter(
        "channel_weights", f"unknown channel weights mode '{policy.mode}'"
    )


@dataclass(frozen=True, slots=True)
class LoudnessConfig:
    """Configuration for ITU-R BS.1770-4 loudness metering and normalization."""

    sample_rate_hz: float = 48_000.0
    channel_weights: ChannelWeights = ChannelWeights.AUTO


@dataclass(frozen=True, slots=True)
class LoudnessReport:
    """Complete ITU-R BS.1770-4 / EBU R128 loudness & 4x true-peak report."""

    integrated_lufs: float | None
    momentary_max_lufs: float | None
    short_term_max_lufs: float | None
    momentary_lufs: list[float | None]
    short_term_lufs: list[float | None]
    lra_lu: float
    true_peak_linear: float
    true_peak_dbtp: float | None

    def __post_init__(self) -> None:
        for fname in (
            "integrated_lufs",
            "momentary_max_lufs",
            "short_term_max_lufs",
            "true_peak_dbtp",
        ):
            val = getattr(self, fname)
            if val is not None:
                object.__setattr__(
                    self, fname, canonicalize_scalar(fname, val)
                )
        object.__setattr__(
            self,
            "lra_lu",
            validate_finite_range("lra_lu", self.lra_lu, 0.0, 200.0),
        )
        tp = validate_finite_range(
            "true_peak_linear", self.true_peak_linear, 0.0, MAX_SAMPLE_AMPLITUDE
        )
        object.__setattr__(self, "true_peak_linear", tp)
        for seq_name in ("momentary_lufs", "short_term_lufs"):
            seq = validate_sequence_bounds(
                getattr(self, seq_name),
                seq_name,
                max_len=MAX_INPUT_FRAMES,
            )
            cleaned: list[float | None] = []
            for item in seq:
                cleaned.append(
                    None
                    if item is None
                    else canonicalize_scalar(seq_name, item)
                )
            object.__setattr__(self, seq_name, cleaned)


class KWeightingFilter:
    """Self-contained pole-checked ITU-R BS.1770-4 K-weighting filter (``AUD04 §3``)."""

    __slots__ = (
        "_sample_rate_hz",
        "_stage1",
        "_stage2",
        "_s1_state",
        "_s2_state",
    )

    def __init__(self, sample_rate_hz: float, channels: int) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channels(channels)

        if sr == 48_000.0:
            s1 = finalize_biquad(
                1.535_124_859_586_97,
                -2.691_696_189_406_38,
                1.198_392_810_852_85,
                1.0,
                -1.690_659_293_182_41,
                0.732_480_774_215_85,
            )
            s2 = finalize_biquad(
                1.0,
                -2.0,
                1.0,
                1.0,
                -1.990_047_454_833_98,
                0.990_072_250_366_21,
            )
        else:
            db = 3.999_843_853_973_347
            f0_1 = 1_681.974_450_955_533
            q_1 = 0.707_175_236_955_419_6
            k_1 = math.tan(math.pi * f0_1 / sr)
            vh = 10.0 ** (db / 20.0)
            vb = vh ** 0.499_666_774_154_541_6
            a0_1 = 1.0 + k_1 / q_1 + k_1 * k_1
            s1 = finalize_biquad(
                vh + vb * k_1 / q_1 + k_1 * k_1,
                2.0 * (k_1 * k_1 - vh),
                vh - vb * k_1 / q_1 + k_1 * k_1,
                a0_1,
                2.0 * (k_1 * k_1 - 1.0),
                1.0 - k_1 / q_1 + k_1 * k_1,
            )

            f0_2 = 38.135_470_876_024_44
            q_2 = 0.500_327_037_323_877_3
            k_2 = math.tan(math.pi * f0_2 / sr)
            a0_2 = 1.0 + k_2 / q_2 + k_2 * k_2
            s2 = finalize_biquad(
                1.0,
                -2.0,
                1.0,
                a0_2,
                2.0 * (k_2 * k_2 - 1.0),
                1.0 - k_2 / q_2 + k_2 * k_2,
            )

        self._sample_rate_hz = sr
        self._stage1 = s1
        self._stage2 = s2
        self._s1_state = [BiquadState() for _ in range(ch)]
        self._s2_state = [BiquadState() for _ in range(ch)]

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._sample_rate_hz

    def stage1_coeffs(self) -> BiquadCoeffs:
        """Normalized Stage 1 high-shelf biquad coefficients."""
        return self._stage1

    def stage2_coeffs(self) -> BiquadCoeffs:
        """Normalized Stage 2 RLB high-pass biquad coefficients."""
        return self._stage2

    def reset(self) -> None:
        """Reset internal filter delay memory across all channels."""
        for st in self._s1_state:
            st.reset()
        for st in self._s2_state:
            st.reset()

    def process_sample(self, channel: int, x: float) -> float:
        """Filter one sample on ``channel`` (atomic on error)."""
        ch = validate_int_no_bool("channel", channel)
        if ch < 0 or ch >= len(self._s1_state):
            raise SpectralEditorError.shape_mismatch(
                f"channel index {ch} out of bounds for {len(self._s1_state)} channel(s)"
            )
        clean_x = canonicalize_sample("sample", x)
        s1 = self._s1_state[ch].clone()
        s2 = self._s2_state[ch].clone()
        mid = s1.process_sample(self._stage1, clean_x)
        raw_out = s2.process_sample(self._stage2, mid)
        out = finish_output_sample(raw_out)
        self._s1_state[ch] = s1
        self._s2_state[ch] = s2
        return out


def measure_true_peak_4x(channels: Sequence[Sequence[float]]) -> float:
    """Measure 4x oversampled polyphase True-Peak linear amplitude."""
    return measure_true_peak_4x_with_budget(channels, WorkBudget())


def measure_true_peak_4x_with_budget(
    channels: Sequence[Sequence[float]], budget: WorkBudget
) -> float:
    """``measure_true_peak_4x`` with an explicit ``WorkBudget``."""
    validate_budget_arg(budget)
    clean_block, frames = validate_audio_block_with_budget(
        channels, MIN_CHANNELS, MAX_CHANNELS, budget
    )
    return _measure_true_peak_4x_validated(clean_block, frames, budget)


def _measure_true_peak_4x_validated(
    clean_block: Sequence[Sequence[float]], frames: int, budget: WorkBudget
) -> float:
    max_tp = 0.0
    p1, p2, p3 = _TRUE_PEAK_4X_PHASES[1:]
    p1_0, p1_1, p1_2, p1_3, p1_4, p1_5, p1_6, p1_7, p1_8, p1_9, p1_10, p1_11 = p1
    p2_0, p2_1, p2_2, p2_3, p2_4, p2_5, p2_6, p2_7, p2_8, p2_9, p2_10, p2_11 = p2
    p3_0, p3_1, p3_2, p3_3, p3_4, p3_5, p3_6, p3_7, p3_8, p3_9, p3_10, p3_11 = p3
    last_idx = frames - 1
    interior_end = max(5, frames - 6)

    for ch in clean_block:
        budget.charge(frames * 4)
        for i in range(min(5, frames)):
            direct = abs(ch[i])
            if direct > max_tp:
                max_tp = direct
            for phase in (p1, p2, p3):
                acc = 0.0
                for t_idx, coef in enumerate(phase):
                    src_idx = i + t_idx - 5
                    if src_idx < 0:
                        src_idx = 0
                    elif src_idx > last_idx:
                        src_idx = last_idx
                    acc += ch[src_idx] * coef
                if not math.isfinite(acc):
                    raise SpectralEditorError.non_finite_output()
                mag = abs(acc)
                if mag > max_tp:
                    max_tp = mag

        for i in range(5, interior_end):
            x0 = ch[i - 5]
            x1 = ch[i - 4]
            x2 = ch[i - 3]
            x3 = ch[i - 2]
            x4 = ch[i - 1]
            x5 = ch[i]
            x6 = ch[i + 1]
            x7 = ch[i + 2]
            x8 = ch[i + 3]
            x9 = ch[i + 4]
            x10 = ch[i + 5]
            x11 = ch[i + 6]
            direct = abs(x5)
            if direct > max_tp:
                max_tp = direct
            a1 = (
                x0 * p1_0 + x1 * p1_1 + x2 * p1_2 + x3 * p1_3
                + x4 * p1_4 + x5 * p1_5 + x6 * p1_6 + x7 * p1_7
                + x8 * p1_8 + x9 * p1_9 + x10 * p1_10 + x11 * p1_11
            )
            a2 = (
                x0 * p2_0 + x1 * p2_1 + x2 * p2_2 + x3 * p2_3
                + x4 * p2_4 + x5 * p2_5 + x6 * p2_6 + x7 * p2_7
                + x8 * p2_8 + x9 * p2_9 + x10 * p2_10 + x11 * p2_11
            )
            a3 = (
                x0 * p3_0 + x1 * p3_1 + x2 * p3_2 + x3 * p3_3
                + x4 * p3_4 + x5 * p3_5 + x6 * p3_6 + x7 * p3_7
                + x8 * p3_8 + x9 * p3_9 + x10 * p3_10 + x11 * p3_11
            )
            if not (math.isfinite(a1) and math.isfinite(a2) and math.isfinite(a3)):
                raise SpectralEditorError.non_finite_output()
            max_tp = max(max_tp, abs(a1), abs(a2), abs(a3))

        for i in range(interior_end, frames):
            direct = abs(ch[i])
            if direct > max_tp:
                max_tp = direct
            for phase in (p1, p2, p3):
                acc = 0.0
                for t_idx, coef in enumerate(phase):
                    src_idx = i + t_idx - 5
                    if src_idx < 0:
                        src_idx = 0
                    elif src_idx > last_idx:
                        src_idx = last_idx
                    acc += ch[src_idx] * coef
                if not math.isfinite(acc):
                    raise SpectralEditorError.non_finite_output()
                mag = abs(acc)
                if mag > max_tp:
                    max_tp = mag
    return flush_denormal_unchecked(max_tp)


def _power_to_lufs(power: float) -> float | None:
    if not math.isfinite(power) or power <= SUBNORMAL_THRESHOLD:
        return None
    lufs = _LUFS_OFFSET + 10.0 * math.log10(power)
    if not math.isfinite(lufs):
        return None
    return flush_denormal_unchecked(lufs)


def _percentile_linear(sorted_vals: Sequence[float], q: float) -> float:
    n = len(sorted_vals)
    if n == 0:
        return 0.0
    if n == 1:
        return sorted_vals[0]
    pos = q * float(n - 1)
    lo = int(math.floor(pos))
    hi = min(lo + 1, n - 1)
    frac = pos - float(lo)
    return sorted_vals[lo] * (1.0 - frac) + sorted_vals[hi] * frac


def _compute_lra_lu(
    powers: Sequence[float], lufs: Sequence[float | None]
) -> float:
    abs_sum = 0.0
    abs_comp = 0.0
    abs_count = 0
    for p, l_opt in zip(powers, lufs, strict=True):
        if l_opt is not None and l_opt > _ABSOLUTE_GATE_LUFS:
            abs_sum, abs_comp = neumaier_add(abs_sum, abs_comp, p)
            abs_count += 1
    if abs_count < 2:
        return 0.0
    p_avg = (abs_sum + abs_comp) / float(abs_count)
    avg_lufs = _power_to_lufs(p_avg)
    if avg_lufs is None:
        return 0.0
    rel_gate = avg_lufs + _LRA_REL_GATE_LU
    gated = sorted(
        l_val
        for l_val in lufs
        if l_val is not None
        and l_val > _ABSOLUTE_GATE_LUFS
        and l_val >= rel_gate
    )
    if len(gated) < 2:
        return 0.0
    p10 = _percentile_linear(gated, 0.10)
    p95 = _percentile_linear(gated, 0.95)
    return flush_denormal_unchecked(max(0.0, p95 - p10))


def _validate_loudness_config(config: LoudnessConfig | None) -> LoudnessConfig:
    cfg = LoudnessConfig() if config is None else config
    if not isinstance(cfg, LoudnessConfig):
        raise SpectralEditorError.invalid_parameter(
            "config", "must be a LoudnessConfig"
        )
    return cfg


def _measure_loudness_validated(
    clean_block: Sequence[Sequence[float]],
    frames: int,
    config: LoudnessConfig,
    budget: WorkBudget,
) -> LoudnessReport:
    sr = validate_sample_rate(config.sample_rate_hz)
    n_ch = len(clean_block)
    weights = resolve_channel_weights(n_ch, config.channel_weights)
    k_filter = KWeightingFilter(sr, n_ch)

    true_peak_linear = _measure_true_peak_4x_validated(clean_block, frames, budget)
    true_peak_dbtp = (
        None
        if true_peak_linear <= SUBNORMAL_THRESHOLD
        else flush_denormal_unchecked(20.0 * math.log10(true_peak_linear))
    )

    step_frames = max(1, int(round(0.100 * sr)))
    num_subblocks = (frames + step_frames - 1) // step_frames
    subblock_weighted_sq = [0.0] * num_subblocks
    subblock_len = [0] * num_subblocks

    c1 = k_filter.stage1_coeffs()
    c2 = k_filter.stage2_coeffs()
    b0_1, b1_1, b2_1, a1_1, a2_1 = c1.b0, c1.b1, c1.b2, c1.a1, c1.a2
    b0_2, b1_2, b2_2, a1_2, a2_2 = c2.b0, c2.b1, c2.b2, c2.a1, c2.a2

    for c_idx, ch in enumerate(clean_block):
        g_c = weights[c_idx]
        budget.charge(frames)
        sb_idx = 0
        sb_count = 0
        sb_sum = 0.0
        sb_comp = 0.0
        z1_1 = 0.0
        z2_1 = 0.0
        z1_2 = 0.0
        z2_2 = 0.0

        for s in ch:
            mid = b0_1 * s + z1_1
            z1_1 = b1_1 * s - a1_1 * mid + z2_1
            z2_1 = b2_1 * s - a2_1 * mid
            if abs(z1_1) < SUBNORMAL_THRESHOLD:
                z1_1 = 0.0
            if abs(z2_1) < SUBNORMAL_THRESHOLD:
                z2_1 = 0.0
            y = b0_2 * mid + z1_2
            z1_2 = b1_2 * mid - a1_2 * y + z2_2
            z2_2 = b2_2 * mid - a2_2 * y
            if abs(z1_2) < SUBNORMAL_THRESHOLD:
                z1_2 = 0.0
            if abs(z2_2) < SUBNORMAL_THRESHOLD:
                z2_2 = 0.0
            if not math.isfinite(y):
                raise SpectralEditorError.non_finite_output()
            sb_sum, sb_comp = neumaier_add(sb_sum, sb_comp, y * y)
            sb_count += 1
            if sb_count == step_frames:
                subblock_weighted_sq[sb_idx] += g_c * max(0.0, sb_sum + sb_comp)
                if c_idx == 0:
                    subblock_len[sb_idx] = sb_count
                sb_idx += 1
                sb_count = 0
                sb_sum = 0.0
                sb_comp = 0.0
        if sb_count > 0:
            subblock_weighted_sq[sb_idx] += g_c * max(0.0, sb_sum + sb_comp)
            if c_idx == 0:
                subblock_len[sb_idx] = sb_count

    momentary_powers: list[float] = []
    momentary_lufs: list[float | None] = []
    momentary_max_lufs: float | None = None

    if frames < step_frames * 4:
        total_sq = sum(subblock_weighted_sq)
        p = total_sq / float(frames)
        l_val = _power_to_lufs(p)
        momentary_powers.append(p)
        momentary_lufs.append(l_val)
        momentary_max_lufs = l_val
    else:
        full_subblocks = frames // step_frames
        n_blocks = max(0, full_subblocks - 3)
        budget.charge(n_blocks)
        for b in range(n_blocks):
            sum_sq = (
                subblock_weighted_sq[b]
                + subblock_weighted_sq[b + 1]
                + subblock_weighted_sq[b + 2]
                + subblock_weighted_sq[b + 3]
            )
            blk_len = (
                subblock_len[b]
                + subblock_len[b + 1]
                + subblock_len[b + 2]
                + subblock_len[b + 3]
            )
            p = sum_sq / float(max(1, blk_len))
            l_val = _power_to_lufs(p)
            if l_val is not None:
                momentary_max_lufs = (
                    l_val
                    if momentary_max_lufs is None
                    else max(momentary_max_lufs, l_val)
                )
            momentary_powers.append(p)
            momentary_lufs.append(l_val)

    abs_sum = 0.0
    abs_comp = 0.0
    abs_count = 0
    for p, l_opt in zip(momentary_powers, momentary_lufs, strict=True):
        if l_opt is not None and l_opt > _ABSOLUTE_GATE_LUFS:
            abs_sum, abs_comp = neumaier_add(abs_sum, abs_comp, p)
            abs_count += 1
    if abs_count == 0:
        integrated_lufs: float | None = None
    else:
        p_abs = (abs_sum + abs_comp) / float(abs_count)
        avg_abs = _power_to_lufs(p_abs)
        if avg_abs is None:
            integrated_lufs = None
        else:
            rel_gate = avg_abs + _INTEGRATED_REL_GATE_LU
            rel_sum = 0.0
            rel_comp = 0.0
            rel_count = 0
            for p, l_opt in zip(momentary_powers, momentary_lufs, strict=True):
                if (
                    l_opt is not None
                    and l_opt > _ABSOLUTE_GATE_LUFS
                    and l_opt > rel_gate
                ):
                    rel_sum, rel_comp = neumaier_add(rel_sum, rel_comp, p)
                    rel_count += 1
            integrated_lufs = (
                None
                if rel_count == 0
                else _power_to_lufs((rel_sum + rel_comp) / float(rel_count))
            )

    full_subblocks = frames // step_frames
    short_term_powers: list[float] = []
    short_term_lufs: list[float | None] = []
    short_term_max_lufs: float | None = None

    if full_subblocks >= 30:
        n_st = full_subblocks - 29
        budget.charge(n_st)
        win_sq = sum(subblock_weighted_sq[:30])
        win_len = sum(subblock_len[:30])
        for b in range(n_st):
            p = max(0.0, win_sq) / float(max(1, win_len))
            l_val = _power_to_lufs(p)
            if l_val is not None:
                short_term_max_lufs = (
                    l_val
                    if short_term_max_lufs is None
                    else max(short_term_max_lufs, l_val)
                )
            short_term_powers.append(p)
            short_term_lufs.append(l_val)
            if b + 30 < full_subblocks:
                win_sq = max(
                    0.0,
                    win_sq
                    - subblock_weighted_sq[b]
                    + subblock_weighted_sq[b + 30],
                )
                win_len = win_len - subblock_len[b] + subblock_len[b + 30]

    lra_lu = _compute_lra_lu(short_term_powers, short_term_lufs)

    return LoudnessReport(
        integrated_lufs=integrated_lufs,
        momentary_max_lufs=momentary_max_lufs,
        short_term_max_lufs=short_term_max_lufs,
        momentary_lufs=momentary_lufs,
        short_term_lufs=short_term_lufs,
        lra_lu=lra_lu,
        true_peak_linear=true_peak_linear,
        true_peak_dbtp=true_peak_dbtp,
    )


def measure_loudness(
    channels: Sequence[Sequence[float]],
    config: LoudnessConfig | None = None,
) -> LoudnessReport:
    """Measure BS.1770-4 Momentary, Short-Term, Integrated LUFS, LRA, & True-Peak."""
    return measure_loudness_with_budget(channels, config, WorkBudget())


def measure_loudness_with_budget(
    channels: Sequence[Sequence[float]],
    config: LoudnessConfig | None,
    budget: WorkBudget,
) -> LoudnessReport:
    """``measure_loudness`` with an explicit ``WorkBudget``."""
    validate_budget_arg(budget)
    cfg = _validate_loudness_config(config)
    clean_block, frames = validate_audio_block_with_budget(
        channels, MIN_CHANNELS, MAX_CHANNELS, budget
    )
    return _measure_loudness_validated(clean_block, frames, cfg, budget)


def _normalize_lufs_validated(
    clean_block: Sequence[Sequence[float]],
    frames: int,
    config: LoudnessConfig,
    target_lufs: float,
    true_peak_ceiling_dbtp: float,
    budget: WorkBudget,
) -> list[list[float]]:
    target = validate_finite_range("target_lufs", target_lufs, MIN_LUFS, MAX_LUFS)
    ceiling_db = validate_finite_range(
        "true_peak_ceiling_dbtp",
        true_peak_ceiling_dbtp,
        MIN_TRUE_PEAK_DBTP,
        MAX_TRUE_PEAK_DBTP,
    )

    report = _measure_loudness_validated(clean_block, frames, config, budget)
    if report.integrated_lufs is None:
        raise SpectralEditorError.insufficient_signal(
            "signal is below -70.0 LKFS BS.1770-4 absolute gate"
        )

    desired_gain = db_to_linear(target - report.integrated_lufs)
    ceiling_lin = db_to_linear(ceiling_db)
    applied_gain = (
        min(desired_gain, ceiling_lin / report.true_peak_linear)
        if report.true_peak_linear > SUBNORMAL_THRESHOLD
        else desired_gain
    )

    budget.charge(len(clean_block) * frames)
    return [
        [finish_output_sample(s * applied_gain) for s in ch]
        for ch in clean_block
    ]


def normalize_lufs(
    channels: Sequence[Sequence[float]],
    config: LoudnessConfig | None = None,
    target_lufs: float = -14.0,
    true_peak_ceiling_dbtp: float = -1.0,
) -> list[list[float]]:
    """Normalize audio to ``target_lufs`` bounded by ``true_peak_ceiling_dbtp``."""
    return normalize_lufs_with_budget(
        channels, config, target_lufs, true_peak_ceiling_dbtp, WorkBudget()
    )


def normalize_lufs_with_budget(
    channels: Sequence[Sequence[float]],
    config: LoudnessConfig | None,
    target_lufs: float,
    true_peak_ceiling_dbtp: float,
    budget: WorkBudget,
) -> list[list[float]]:
    """``normalize_lufs`` with an explicit ``WorkBudget``."""
    validate_budget_arg(budget)
    cfg = _validate_loudness_config(config)
    clean_block, frames = validate_audio_block_with_budget(
        channels, MIN_CHANNELS, MAX_CHANNELS, budget
    )
    return _normalize_lufs_validated(
        clean_block, frames, cfg, target_lufs, true_peak_ceiling_dbtp, budget
    )


def normalize_lufs_inplace(
    channels: Sequence[MutableSequence[float]],
    config: LoudnessConfig | None = None,
    target_lufs: float = -14.0,
    true_peak_ceiling_dbtp: float = -1.0,
) -> LoudnessReport:
    """In-place loudness normalization to ``target_lufs`` with atomic rollback."""
    budget = WorkBudget()
    cfg = _validate_loudness_config(config)
    clean_block, frames = validate_mutable_audio_block_with_budget(
        channels, MIN_CHANNELS, MAX_CHANNELS, budget
    )
    staged = _normalize_lufs_validated(
        clean_block, frames, cfg, target_lufs, true_peak_ceiling_dbtp, budget
    )
    post_report = _measure_loudness_validated(staged, frames, cfg, budget)
    write_back_block_inplace(channels, staged)
    return post_report
