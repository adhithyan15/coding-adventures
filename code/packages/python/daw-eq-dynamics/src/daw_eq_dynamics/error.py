"""Error taxonomy, CWE-20/190/369/400/674/681 guards, FTZ denormal flushing,
and shared true-peak / block-validation helpers for ``daw_eq_dynamics`` (``DAW05``).
"""

from __future__ import annotations

import math
from collections.abc import MutableSequence, Sequence

MIN_SAMPLE_RATE_HZ: float = 1.0
"""Minimum supported sample rate in Hertz for EQ and dynamics (**CWE-369**)."""

MIN_LOUDNESS_SAMPLE_RATE_HZ: float = 8_000.0
"""Minimum sample rate in Hertz for ITU-R BS.1770 K-weighting (**CWE-20 / CWE-369**)."""

MAX_SAMPLE_RATE_HZ: float = 384_000.0
"""Maximum supported sample rate in Hertz (**CWE-400**)."""

MAX_CHANNELS: int = 16
"""Maximum supported channels per processor (**CWE-400**)."""

MAX_BLOCK_FRAMES: int = 65_536
"""Maximum frames processed in a single ``process_block`` call (**CWE-400**)."""

MAX_EQ_BANDS: int = 8
"""Maximum bands supported by ``ParametricEq`` (**CWE-400**)."""

NYQUIST_GUARD_RATIO: float = 0.495
"""Nyquist safety ratio (``freq_hz < 0.495 * sample_rate_hz``) (**CWE-20**)."""

MIN_Q: float = 1.0e-4
"""Minimum positive Q / resonance factor (**CWE-369**)."""

MAX_Q: float = 1_000.0
"""Maximum Q / resonance factor (**CWE-20 / CWE-400**)."""

MIN_EQ_GAIN_DB: float = -36.0
"""Minimum EQ peaking/shelf gain in decibels (**CWE-20**)."""

MAX_EQ_GAIN_DB: float = 36.0
"""Maximum EQ peaking/shelf gain in decibels (**CWE-20**)."""

MIN_RATIO: float = 1.0
"""Minimum compressor / gate ratio (``1.0:1`` = unity) (**CWE-369**)."""

MAX_RATIO: float = 100.0
"""Maximum compressor / gate ratio (``100.0:1``) (**CWE-20**)."""

MIN_KNEE_DB: float = 0.0
"""Minimum soft-knee width in decibels (**CWE-20**)."""

MAX_KNEE_DB: float = 48.0
"""Maximum soft-knee width in decibels (**CWE-20**)."""

MAX_LOOKAHEAD_MS: float = 50.0
"""Maximum lookahead time in milliseconds for compressor and limiter (**CWE-400**)."""

MIN_THRESHOLD_DB: float = -120.0
"""Minimum dynamics threshold in dBFS (**CWE-20**)."""

MAX_THRESHOLD_DB: float = 24.0
"""Maximum compressor threshold in dBFS (**CWE-20**)."""

MIN_CEILING_DB: float = -60.0
"""Minimum limiter brickwall ceiling in dBFS (**CWE-20**)."""

MAX_CEILING_DB: float = 0.0
"""Maximum limiter brickwall ceiling in dBFS (**CWE-20**)."""

MIN_GATE_FLOOR_DB: float = -120.0
"""Minimum noise-gate attenuation floor in dB (**CWE-20**)."""

MAX_GATE_FLOOR_DB: float = 0.0
"""Maximum noise-gate attenuation floor in dB (**CWE-20**)."""

MIN_HYSTERESIS_DB: float = 0.0
"""Minimum noise-gate hysteresis in dB (**CWE-20**)."""

MAX_HYSTERESIS_DB: float = 24.0
"""Maximum noise-gate hysteresis in dB (**CWE-20**)."""

MAX_ATTACK_MS: float = 5_000.0
"""Maximum attack time in milliseconds (**CWE-400**)."""

MAX_HOLD_MS: float = 10_000.0
"""Maximum hold time in milliseconds (**CWE-400**)."""

MAX_RELEASE_MS: float = 10_000.0
"""Maximum release time in milliseconds (**CWE-400**)."""

MIN_MAKEUP_DB: float = -36.0
"""Minimum compressor makeup gain in dB (**CWE-20**)."""

MAX_MAKEUP_DB: float = 36.0
"""Maximum compressor makeup gain in dB (**CWE-20**)."""

MIN_RMS_WINDOW_MS: float = 0.1
"""Minimum RMS integration window in milliseconds (**CWE-20 / CWE-369**)."""

MAX_RMS_WINDOW_MS: float = 500.0
"""Maximum RMS integration window in milliseconds (**CWE-400**)."""

MIN_GAIN_DB: float = -144.0
"""Floor for dBFS / LUFS silent readings (``-144.0``)."""

SUBNORMAL_THRESHOLD: float = 1.0e-30
"""Flush-to-Zero (FTZ) threshold: subnormals and ``|x| < 1e-30`` flush to ``+0.0``."""

_USIZE_MAX: int = 0xFFFF_FFFF_FFFF_FFFF
_FLOAT_MAX: float = 1.7976931348623157e308

TRUE_PEAK_PHASES: tuple[tuple[float, float, float, float], ...] = (
    (-0.0703125, 0.8671875, 0.2265625, -0.0234375),
    (-0.0625, 0.5625, 0.5625, -0.0625),
    (-0.0234375, 0.2265625, 0.8671875, -0.0703125),
)
"""Fractional 4x polyphase FIR interpolation taps (phases 0.25, 0.50, 0.75)."""


class EqDynamicsError(ValueError):
    """Closed error taxonomy raised by all ``daw_eq_dynamics`` APIs."""

    def __init__(
        self,
        kind: str,
        message: str,
        *,
        field: str | None = None,
        detail: str | None = None,
        limit: str | None = None,
        actual: int | None = None,
        max_value: int | None = None,
    ) -> None:
        super().__init__(message)
        self.kind = kind
        self.field = field
        self.detail = detail
        self.limit = limit
        self.actual = actual
        self.max = max_value

    @classmethod
    def non_finite_input(cls, field: str) -> EqDynamicsError:
        """Create a ``NonFiniteInput`` error (**CWE-20**)."""
        return cls(
            "NonFiniteInput",
            f"non-finite input (NaN/Inf) for '{field}'",
            field=field,
        )

    @classmethod
    def out_of_range(cls, field: str, detail: str) -> EqDynamicsError:
        """Create an ``OutOfRange`` error (**CWE-20**)."""
        return cls(
            "OutOfRange",
            f"parameter '{field}' out of range: {detail}",
            field=field,
            detail=detail,
        )

    @classmethod
    def zero_division(cls, field: str) -> EqDynamicsError:
        """Create a ``ZeroDivision`` error (**CWE-369**)."""
        return cls(
            "ZeroDivision",
            f"zero divisor rejected for '{field}'",
            field=field,
        )

    @classmethod
    def zero_dimension(cls, field: str) -> EqDynamicsError:
        """Create a ``ZeroDimension`` error (**CWE-20 / CWE-369**)."""
        return cls(
            "ZeroDimension",
            f"zero dimension rejected for '{field}'",
            field=field,
        )

    @classmethod
    def limit_exceeded(
        cls, limit: str, actual: int, max_value: int
    ) -> EqDynamicsError:
        """Create a ``LimitExceeded`` error (**CWE-400**)."""
        return cls(
            "LimitExceeded",
            f"limit '{limit}' exceeded: {actual} > {max_value}",
            limit=limit,
            actual=actual,
            max_value=max_value,
        )

    @classmethod
    def checked_overflow(cls, field: str) -> EqDynamicsError:
        """Create a ``CheckedOverflow`` error (**CWE-190**)."""
        return cls(
            "CheckedOverflow",
            f"checked integer overflow computing '{field}'",
            field=field,
        )

    @classmethod
    def unstable_filter(cls, detail: str) -> EqDynamicsError:
        """Create an ``UnstableFilter`` error (**CWE-20**)."""
        return cls(
            "UnstableFilter",
            f"filter failed pole stability check: {detail}",
            detail=detail,
        )

    @classmethod
    def shape_mismatch(cls, detail: str) -> EqDynamicsError:
        """Create a ``ShapeMismatch`` error (**CWE-20**)."""
        return cls(
            "ShapeMismatch",
            f"audio buffer shape mismatch: {detail}",
            detail=detail,
        )

    @classmethod
    def non_finite_output(cls) -> EqDynamicsError:
        """Create a ``NonFiniteOutput`` error (**CWE-20**)."""
        return cls("NonFiniteOutput", "DSP output became non-finite")


def flush_denormal_unchecked(x: float) -> float:
    """Canonicalize finite subnormals (``|x| < 1e-30``) and ``-0.0`` to ``+0.0``."""
    if not math.isfinite(x) or x == 0.0 or abs(x) < SUBNORMAL_THRESHOLD:
        return 0.0
    return x


def flush_denormal(x: float) -> float:
    """Flush IEEE 754 subnormals, ``-0.0``, and ``|x| < 1e-30`` to canonical ``+0.0``.

    Raises ``EqDynamicsError`` (``NonFiniteOutput``) if ``x`` is non-finite,
    boolean, non-numeric, or overflows float conversion.
    """
    if isinstance(x, bool) or not isinstance(x, int | float):
        raise EqDynamicsError.non_finite_output()
    try:
        fx = float(x)
    except OverflowError as exc:
        raise EqDynamicsError.non_finite_output() from exc
    if not math.isfinite(fx):
        raise EqDynamicsError.non_finite_output()
    return flush_denormal_unchecked(fx)


def _parse_finite(field: str, value: float) -> float:
    """Reject ``NaN``, ``+/-Inf``, ``bool``, non-numeric values, and huge ints."""
    if isinstance(value, bool) or not isinstance(value, int | float):
        raise EqDynamicsError.non_finite_input(field)
    try:
        fx = float(value)
    except OverflowError as exc:
        raise EqDynamicsError.non_finite_input(field) from exc
    if not math.isfinite(fx):
        raise EqDynamicsError.non_finite_input(field)
    return fx


def validate_finite(field: str, value: float) -> float:
    """Validate a finite scalar, flushing ``-0.0`` and ``|x| < 1e-30`` to ``+0.0``."""
    return flush_denormal_unchecked(_parse_finite(field, value))


def validate_range(field: str, value: float, lo: float, hi: float) -> float:
    """Validate a finite scalar within ``[lo, hi]``."""
    v = _parse_finite(field, value)
    if not (lo <= v <= hi):
        raise EqDynamicsError.out_of_range(field, f"must be in [{lo}, {hi}], got {v}")
    return flush_denormal_unchecked(v)


def validate_positive_nonzero(
    field: str, value: float, lo: float, hi: float
) -> float:
    """Validate a positive divisor (``0.0`` -> ``ZeroDivision``, else ``[lo, hi]``)."""
    v = _parse_finite(field, value)
    if v == 0.0:
        raise EqDynamicsError.zero_division(field)
    if v < SUBNORMAL_THRESHOLD or not (lo <= v <= hi):
        raise EqDynamicsError.out_of_range(field, f"must be in [{lo}, {hi}], got {v}")
    return v


def validate_sample_rate(sample_rate_hz: float) -> float:
    """Validate DSP sample rate in ``[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]``."""
    rate = validate_positive_nonzero(
        "sample_rate_hz",
        sample_rate_hz,
        MIN_SAMPLE_RATE_HZ,
        MAX_SAMPLE_RATE_HZ,
    )
    if not math.isfinite(1.0 / rate):
        raise EqDynamicsError.out_of_range(
            "sample_rate_hz", "reciprocal sample rate is non-finite"
        )
    return rate


def validate_loudness_sample_rate(sample_rate_hz: float) -> float:
    """Validate loudness meter sample rate in ``[8_000.0, 384_000.0]`` Hz."""
    return validate_positive_nonzero(
        "sample_rate_hz",
        sample_rate_hz,
        MIN_LOUDNESS_SAMPLE_RATE_HZ,
        MAX_SAMPLE_RATE_HZ,
    )


def validate_channels(channels: int) -> int:
    """Validate channel count in ``1..=MAX_CHANNELS`` (rejects ``bool``)."""
    if isinstance(channels, bool) or not isinstance(channels, int):
        raise EqDynamicsError.out_of_range(
            "channels", f"must be an integer in [1, {MAX_CHANNELS}]"
        )
    if channels < 0:
        raise EqDynamicsError.out_of_range(
            "channels", f"must be in [1, {MAX_CHANNELS}], got {channels}"
        )
    if channels == 0:
        raise EqDynamicsError.zero_dimension("channels")
    if channels > MAX_CHANNELS:
        raise EqDynamicsError.limit_exceeded("MAX_CHANNELS", channels, MAX_CHANNELS)
    return channels


def round_half_away_from_zero(x: float) -> int:
    """Match Rust ``f64::round()`` (round half away from zero) for non-negative x."""
    return int(math.floor(x + 0.5))


def ms_to_samples(
    field: str, ms: float, max_ms: float, sample_rate_hz: float
) -> int:
    """Convert validated ms in ``[0.0, max_ms]`` to discrete sample frames."""
    validated_ms = validate_range(field, ms, 0.0, max_ms)
    rate = validate_sample_rate(sample_rate_hz)
    if validated_ms == 0.0:
        return 0
    raw = (validated_ms * 0.001) * rate
    if not math.isfinite(raw) or raw < 0.0:
        raise EqDynamicsError.checked_overflow(field)
    rounded = round_half_away_from_zero(raw)
    if rounded > _USIZE_MAX:
        raise EqDynamicsError.checked_overflow(field)
    return rounded


def time_constant_coeff(ms: float, sample_rate_hz: float) -> float:
    """Compute single-pole smoothing coefficient ``exp(-1 / (ms * 0.001 * fs))``."""
    if ms <= 0.0:
        return 0.0
    samples = (ms * 0.001) * sample_rate_hz
    if samples <= 0.0 or not math.isfinite(samples):
        return 0.0
    val = math.exp(-1.0 / samples)
    return min(max(val, 0.0), 1.0)


def db_to_linear(db: float) -> float:
    """Convert finite decibels to linear amplitude ``10^(db / 20)``."""
    d = validate_finite("db", db)
    try:
        lin = math.pow(10.0, d / 20.0)
    except OverflowError as exc:
        raise EqDynamicsError.out_of_range(
            "db", f"linear conversion overflowed for {d} dB"
        ) from exc
    if not math.isfinite(lin):
        raise EqDynamicsError.out_of_range(
            "db", f"linear conversion overflowed for {d} dB"
        )
    return flush_denormal_unchecked(lin)


def linear_to_db_floored(amp: float, floor_db: float) -> float:
    """Convert linear amplitude to dBFS floored at ``floor_db``."""
    if not math.isfinite(amp):
        raise EqDynamicsError.non_finite_output()
    if amp <= 0.0:
        return floor_db
    db = 20.0 * math.log10(amp)
    if not math.isfinite(db):
        raise EqDynamicsError.non_finite_output()
    return flush_denormal_unchecked(max(db, floor_db))


def _is_non_string_sequence(obj: object) -> bool:
    return isinstance(obj, Sequence) and not isinstance(obj, str | bytes | bytearray)


def _validate_audio_block(
    expected_channels: int,
    channels: Sequence[Sequence[float]],
    *,
    require_mutable: bool,
) -> tuple[int, list[list[float]]]:
    if not _is_non_string_sequence(channels):
        raise EqDynamicsError.shape_mismatch("channels must be a sequence of buffers")
    if len(channels) != expected_channels:
        raise EqDynamicsError.shape_mismatch(
            f"expected {expected_channels} channels, got {len(channels)}"
        )
    if expected_channels == 0:
        return 0, []

    first = channels[0]
    if (require_mutable and not isinstance(first, list)) or (
        not require_mutable and not _is_non_string_sequence(first)
    ):
        raise EqDynamicsError.shape_mismatch("channel 0 must be a valid sample buffer")
    frames = len(first)
    if frames > MAX_BLOCK_FRAMES:
        raise EqDynamicsError.limit_exceeded(
            "MAX_BLOCK_FRAMES", frames, MAX_BLOCK_FRAMES
        )

    staged: list[list[float]] = []
    seen_ids: set[int] = set()
    for idx, ch in enumerate(channels):
        if (require_mutable and not isinstance(ch, list)) or (
            not require_mutable and not _is_non_string_sequence(ch)
        ):
            raise EqDynamicsError.shape_mismatch(
                f"channel {idx} must be a valid sample buffer"
            )
        if len(ch) != frames:
            raise EqDynamicsError.shape_mismatch(
                f"channel {idx} length {len(ch)} != channel 0 length {frames}"
            )
        if require_mutable and frames > 0:
            ch_id = id(ch)
            if ch_id in seen_ids:
                raise EqDynamicsError.shape_mismatch(
                    f"channel {idx} aliases another mutable channel buffer"
                )
            seen_ids.add(ch_id)
        buf: list[float] = []
        for sample in ch:
            buf.append(validate_finite("sample", sample))
        staged.append(buf)
    return frames, staged


def validate_mutable_audio_block(
    expected_channels: int,
    channels: Sequence[MutableSequence[float]],
) -> tuple[int, list[list[float]]]:
    """Validate mutable multi-channel buffers and return staged float copies."""
    return _validate_audio_block(expected_channels, channels, require_mutable=True)


def validate_readonly_audio_block(
    expected_channels: int,
    channels: Sequence[Sequence[float]],
) -> tuple[int, list[list[float]]]:
    """Validate read-only multi-channel buffers and return validated float copies."""
    return _validate_audio_block(expected_channels, channels, require_mutable=False)


def validate_sidechain_block(
    main_channels: int,
    expected_frames: int,
    sidechain: Sequence[Sequence[float]],
) -> list[list[float]]:
    """Validate optional external sidechain (mono or channel-matched)."""
    if not _is_non_string_sequence(sidechain):
        raise EqDynamicsError.shape_mismatch("sidechain must be a sequence of buffers")
    if len(sidechain) == 0 or (
        len(sidechain) != 1 and len(sidechain) != main_channels
    ):
        raise EqDynamicsError.shape_mismatch(
            f"sidechain channels {len(sidechain)} must be 1 or match {main_channels}"
        )
    staged: list[list[float]] = []
    for idx, ch in enumerate(sidechain):
        if not _is_non_string_sequence(ch):
            raise EqDynamicsError.shape_mismatch(
                f"sidechain channel {idx} must be a sample buffer"
            )
        if len(ch) != expected_frames:
            raise EqDynamicsError.shape_mismatch(
                f"sidechain channel {idx} length {len(ch)} "
                f"does not match expected {expected_frames}"
            )
        buf: list[float] = []
        for sample in ch:
            buf.append(validate_finite("sidechain_sample", sample))
        staged.append(buf)
    return staged


class ScaledPower:
    """Overflow-safe scaled power value representing ``scale^2 * scaled_val``."""

    __slots__ = ("scale", "scaled_val")

    def __init__(self, scale: float = 0.0, scaled_val: float = 0.0) -> None:
        self.scale: float = scale
        self.scaled_val: float = scaled_val

    def clone(self) -> ScaledPower:
        return ScaledPower(self.scale, self.scaled_val)

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, ScaledPower):
            return NotImplemented
        return self.scale == other.scale and self.scaled_val == other.scaled_val

    def add_weighted(self, other: ScaledPower, weight: float) -> None:
        if weight <= 0.0 or other.scale <= 0.0 or other.scaled_val <= 0.0:
            return
        if self.scale == 0.0:
            self.scale = other.scale
            self.scaled_val = weight * other.scaled_val
        elif other.scale > self.scale:
            r = self.scale / other.scale
            self.scaled_val = self.scaled_val * (r * r) + weight * other.scaled_val
            self.scale = other.scale
        else:
            r = other.scale / self.scale
            self.scaled_val += weight * other.scaled_val * (r * r)

    def div_count(self, count: int) -> ScaledPower:
        if count == 0 or self.scale <= 0.0 or self.scaled_val <= 0.0:
            return ScaledPower()
        return ScaledPower(self.scale, self.scaled_val / float(count))

    def ema_step(self, coeff: float, sample: ScaledPower) -> float:
        new_scale = max(self.scale, sample.scale)
        if new_scale <= 0.0:
            self.scale = 0.0
            self.scaled_val = 0.0
            return 0.0
        r_prev = self.scale / new_scale
        r_in = sample.scale / new_scale
        next_scaled = coeff * self.scaled_val * (r_prev * r_prev) + (
            1.0 - coeff
        ) * sample.scaled_val * (r_in * r_in)
        if not math.isfinite(next_scaled):
            raise EqDynamicsError.non_finite_output()
        level = new_scale * math.sqrt(max(next_scaled, 0.0))
        if not math.isfinite(level):
            raise EqDynamicsError.non_finite_output()
        if level == 0.0 or level < SUBNORMAL_THRESHOLD:
            self.scale = 0.0
            self.scaled_val = 0.0
            return 0.0
        self.scale = level
        self.scaled_val = 1.0
        return level

    def to_lufs(self) -> float | None:
        if self.scale <= 0.0 or self.scaled_val <= 0.0:
            return None
        log10_power = 2.0 * math.log10(self.scale) + math.log10(self.scaled_val)
        lufs = -0.691 + 10.0 * log10_power
        if not math.isfinite(lufs):
            raise EqDynamicsError.non_finite_output()
        return lufs


class ScaledSqAccum:
    """Overflow-safe scaled squared-sample accumulator (``scale^2 * scaled_sum_sq``)."""

    __slots__ = ("scale", "scaled_sum_sq")

    def __init__(self, scale: float = 0.0, scaled_sum_sq: float = 0.0) -> None:
        self.scale: float = scale
        self.scaled_sum_sq: float = scaled_sum_sq

    def clone(self) -> ScaledSqAccum:
        return ScaledSqAccum(self.scale, self.scaled_sum_sq)

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, ScaledSqAccum):
            return NotImplemented
        return self.scale == other.scale and self.scaled_sum_sq == other.scaled_sum_sq

    def reset(self) -> None:
        self.scale = 0.0
        self.scaled_sum_sq = 0.0

    def add_sample(self, x: float) -> None:
        a = abs(x)
        if a == 0.0:
            return
        if self.scale == 0.0:
            self.scale = a
            self.scaled_sum_sq = 1.0
        elif a > self.scale:
            ratio = self.scale / a
            self.scaled_sum_sq = self.scaled_sum_sq * (ratio * ratio) + 1.0
            self.scale = a
        else:
            ratio = a / self.scale
            self.scaled_sum_sq += ratio * ratio

    def mean_rms(self, count: int) -> float:
        if count == 0 or self.scale <= 0.0 or self.scaled_sum_sq <= 0.0:
            return 0.0
        val = self.scale * math.sqrt(self.scaled_sum_sq / float(count))
        if not math.isfinite(val):
            raise EqDynamicsError.non_finite_output()
        return flush_denormal_unchecked(val)

    def mean_power(self, count: int) -> ScaledPower:
        if count == 0 or self.scale <= 0.0 or self.scaled_sum_sq <= 0.0:
            return ScaledPower()
        return ScaledPower(self.scale, self.scaled_sum_sq / float(count))


def eval_polyphase_window(w0: float, w1: float, w2: float, w3: float) -> float:
    """Evaluate max magnitude of the 3 fractional 4x polyphase FIR phases."""
    scale = max(abs(w0), abs(w1), abs(w2), abs(w3))
    if scale == 0.0:
        return 0.0
    denom = scale if scale > 1.0e150 else 1.0
    x0 = w0 / denom
    x1 = w1 / denom
    x2 = w2 / denom
    x3 = w3 / denom
    peak = 0.0
    for c0, c1, c2, c3 in TRUE_PEAK_PHASES:
        interp = (c0 * x0 + c1 * x1 + c2 * x2 + c3 * x3) * denom
        if not math.isfinite(interp):
            raise EqDynamicsError.non_finite_output()
        ia = abs(interp)
        if ia > peak:
            peak = ia
    return peak


def eval_polyphase_window_saturating(
    w0: float, w1: float, w2: float, w3: float
) -> float:
    """Evaluate 4x polyphase FIR magnitude, saturating to ``_FLOAT_MAX`` on overflow."""
    scale = max(abs(w0), abs(w1), abs(w2), abs(w3))
    if scale == 0.0:
        return 0.0
    denom = scale if scale > 1.0e150 else 1.0
    x0 = w0 / denom
    x1 = w1 / denom
    x2 = w2 / denom
    x3 = w3 / denom
    peak = 0.0
    for c0, c1, c2, c3 in TRUE_PEAK_PHASES:
        interp = (c0 * x0 + c1 * x1 + c2 * x2 + c3 * x3) * denom
        ia = abs(interp) if math.isfinite(interp) else _FLOAT_MAX
        if ia > peak:
            peak = ia
    return peak


def measure_true_peak(channels: Sequence[Sequence[float]]) -> float:
    """Measure the exact 4x polyphase true-peak across a multi-channel block."""
    if not _is_non_string_sequence(channels):
        raise EqDynamicsError.shape_mismatch("channels must be a sequence of buffers")
    if len(channels) == 0:
        raise EqDynamicsError.zero_dimension("channels")
    frames, clean_channels = validate_readonly_audio_block(len(channels), channels)
    peak = 0.0
    for ch in clean_channels:
        for s in ch:
            a = abs(s)
            if a > peak:
                peak = a
        if frames >= 2:
            for i in range(frames):
                s0 = 0.0 if i == 0 else ch[i - 1]
                s1 = ch[i]
                s2 = ch[i + 1] if i + 1 < frames else 0.0
                s3 = ch[i + 2] if i + 2 < frames else 0.0
                tp = eval_polyphase_window(s0, s1, s2, s3)
                if tp > peak:
                    peak = tp
    return flush_denormal_unchecked(peak)
