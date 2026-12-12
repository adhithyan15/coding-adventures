"""Error taxonomy, CWE guards, FTZ flushing, interpolation, SplitMix64, and delay lines.

Every public constructor, setter, and block processor in ``synth_physical_granular``
routes inputs through these validators so hostile values (``NaN``, ``+/-Inf``,
booleans, oversized integers, negative/zero divisors, Nyquist violations, and
oversized allocations) fail closed before any state mutation occurs.
"""

from __future__ import annotations

import math
import sys

MIN_SAMPLE_RATE_HZ: float = 1.0
"""Minimum supported sample rate in Hertz (**CWE-369**)."""

MAX_SAMPLE_RATE_HZ: float = 384_000.0
"""Maximum supported sample rate in Hertz (**CWE-400**)."""

MAX_BLOCK_FRAMES: int = 65_536
"""Maximum frames per ``process_block`` / ``render_block`` (**CWE-400**)."""

MAX_STRING_DELAY_SAMPLES: int = 384_000
"""Maximum delay-line allocation for string waveguides (**CWE-400**)."""

MAX_BRIDGE_GAIN: float = 0.999_999
"""Strict bridge damping magnitude bound ``|g| <= 0.999_999 < 1.0`` (**CWE-20**)."""

NYQUIST_GUARD_RATIO: float = 0.495
"""Nyquist safety ratio ``freq_hz < 0.495 * sample_rate_hz`` (**CWE-20**)."""

MAX_GLIDE_MS: float = 10_000.0
"""Maximum portamento / *meend* glide duration in ms (**CWE-20 / CWE-400**)."""

MAX_MODES: int = 64
"""Maximum resonant modes in ``ModalResonator`` (**CWE-400**)."""

MIN_DECAY_SECONDS: float = 1.0e-4
"""Minimum modal 60 dB decay time in seconds (**CWE-20 / CWE-369**)."""

MAX_DECAY_SECONDS: float = 60.0
"""Maximum modal 60 dB decay time in seconds (**CWE-20 / CWE-400**)."""

MAX_MODE_AMPLITUDE: float = 16.0
"""Maximum modal excitation amplitude magnitude (**CWE-20**)."""

MAX_GRAINS: int = 128
"""Maximum simultaneous active grains in ``GranularSynth`` (**CWE-400**)."""

MAX_SOURCE_SAMPLES: int = 16_777_216
"""Maximum mono source buffer length in ``GranularSynth`` (**CWE-400**)."""

MIN_GRAIN_DURATION_MS: float = 0.1
"""Minimum grain duration in milliseconds (**CWE-20 / CWE-369**)."""

MAX_GRAIN_DURATION_MS: float = 10_000.0
"""Maximum grain duration in milliseconds (**CWE-20 / CWE-400**)."""

MAX_GRAIN_DENSITY_HZ: float = 2_000.0
"""Maximum grain trigger density in grains per second (**CWE-400**)."""

MIN_PITCH_RATIO: float = 0.0625
"""Minimum grain playback pitch ratio (**CWE-20 / CWE-369**)."""

MAX_PITCH_RATIO: float = 16.0
"""Maximum grain playback pitch ratio (**CWE-20**)."""

MAX_PITCH_SPRAY_SEMITONES: float = 24.0
"""Maximum grain pitch spray in semitones (**CWE-20**)."""

MAX_GRAIN_GAIN: float = 4.0
"""Maximum granular output gain (**CWE-20**)."""

MAX_PLUCK_AMPLITUDE: float = 16.0
"""Maximum string pluck excitation amplitude (**CWE-20**)."""

SUBNORMAL_THRESHOLD: float = 1.0e-30
"""Flush-to-Zero (FTZ) threshold flushing subnormals and ``-0.0`` to ``+0.0``."""

U64_MAX: int = 0xFFFF_FFFF_FFFF_FFFF
"""Maximum unsigned 64-bit integer bound (**CWE-190**)."""

F64_MAX: float = sys.float_info.max
"""Maximum finite IEEE-754 binary64 value."""

_MAX_INT_FOR_FLOAT: int = 1 << 1020


class SynthError(ValueError):
    """Closed error class raised by all ``synth_physical_granular`` APIs."""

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
    def non_finite_input(cls, field: str) -> SynthError:
        """Create a ``NonFiniteInput`` error (**CWE-20**)."""
        return cls(
            "NonFiniteInput",
            f"non-finite input (NaN/Inf) for '{field}'",
            field=field,
        )

    @classmethod
    def out_of_range(cls, field: str, detail: str) -> SynthError:
        """Create an ``OutOfRange`` error (**CWE-20**)."""
        return cls(
            "OutOfRange",
            f"parameter '{field}' out of range: {detail}",
            field=field,
            detail=detail,
        )

    @classmethod
    def zero_division(cls, field: str) -> SynthError:
        """Create a ``ZeroDivision`` error (**CWE-369**)."""
        return cls(
            "ZeroDivision",
            f"division by zero: '{field}' must be non-zero",
            field=field,
        )

    @classmethod
    def zero_dimension(cls, field: str) -> SynthError:
        """Create a ``ZeroDimension`` error (**CWE-20 / CWE-369**)."""
        return cls(
            "ZeroDimension",
            f"dimension '{field}' must be >= 1",
            field=field,
        )

    @classmethod
    def limit_exceeded(cls, limit: str, actual: int, max_value: int) -> SynthError:
        """Create a ``LimitExceeded`` error (**CWE-400**)."""
        return cls(
            "LimitExceeded",
            f"limit '{limit}' exceeded: {actual} > {max_value}",
            limit=limit,
            actual=actual,
            max_value=max_value,
        )

    @classmethod
    def checked_overflow(cls, field: str) -> SynthError:
        """Create a ``CheckedOverflow`` error (**CWE-190 / CWE-681**)."""
        return cls(
            "CheckedOverflow",
            f"checked integer overflow while sizing '{field}'",
            field=field,
        )

    @classmethod
    def shape_mismatch(cls, detail: str) -> SynthError:
        """Create a ``ShapeMismatch`` error."""
        return cls(
            "ShapeMismatch",
            f"buffer or config shape mismatch: {detail}",
            detail=detail,
        )

    @classmethod
    def non_finite_output(cls) -> SynthError:
        """Create a ``NonFiniteOutput`` error (**CWE-20**)."""
        return cls(
            "NonFiniteOutput",
            "internal DSP stage produced a non-finite sample",
        )


def _to_finite_float_raw(
    field: str, value: float, *, output: bool = False
) -> float:
    """Validate that ``value`` is a finite float/int without FTZ flushing.

    Rejects ``bool`` and huge integers ``abs(value) > 1 << 1020`` without raising
    ``OverflowError``.
    """
    if isinstance(value, bool) or not isinstance(value, int | float):
        if output:
            raise SynthError.non_finite_output()
        raise SynthError.non_finite_input(field)
    if isinstance(value, int) and abs(value) > _MAX_INT_FOR_FLOAT:
        if output:
            raise SynthError.non_finite_output()
        raise SynthError.non_finite_input(field)
    fx = float(value)
    if not math.isfinite(fx):
        if output:
            raise SynthError.non_finite_output()
        raise SynthError.non_finite_input(field)
    return fx


def _flush_denormal_unchecked(x: float) -> float:
    """Canonicalize finite subnormals and ``-0.0`` to ``+0.0``."""
    if x == 0.0 or abs(x) < SUBNORMAL_THRESHOLD:
        return 0.0
    return x


def flush_denormal(x: float) -> float:
    """Flush IEEE-754 subnormals (``|x| < 1e-30``) and ``-0.0`` to ``+0.0``.

    Raises ``SynthError`` (``NonFiniteOutput``) if ``x`` is non-finite.
    """
    fx = _to_finite_float_raw("output", x, output=True)
    return _flush_denormal_unchecked(fx)


def flush_coeff(c: float) -> float:
    """Flush stored filter/decay coefficients below threshold to ``+0.0``."""
    if c == 0.0 or abs(c) < SUBNORMAL_THRESHOLD:
        return 0.0
    return c


def validate_finite(field: str, value: float) -> float:
    """Validate a finite scalar and canonicalize subnormals (**CWE-20**)."""
    fx = _to_finite_float_raw(field, value)
    return _flush_denormal_unchecked(fx)


def validate_range(
    field: str, value: float, min_val: float, max_val: float
) -> float:
    """Validate a closed finite range ``[min_val, max_val]`` (**CWE-20**).

    Bounds are checked BEFORE FTZ flushing so ``-5e-324`` fails on ``[0.0, ...]``
    while ``-0.0`` and ``5e-324`` canonicalize to ``+0.0``.
    """
    if not isinstance(field, str):
        raise SynthError.out_of_range("field", "field name must be a string")
    min_f = _to_finite_float_raw(f"{field}_min", min_val)
    max_f = _to_finite_float_raw(f"{field}_max", max_val)
    if min_f > max_f:
        raise SynthError.out_of_range(field, f"invalid range [{min_f}, {max_f}]")
    v = _to_finite_float_raw(field, value)
    if v < min_f or v > max_f:
        raise SynthError.out_of_range(field, f"{v} not in [{min_f}, {max_f}]")
    return _flush_denormal_unchecked(v)


def validate_sample_rate(sample_rate_hz: float) -> float:
    """Validate ``sample_rate_hz`` in ``[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]``."""
    rate = _to_finite_float_raw("sample_rate_hz", sample_rate_hz)
    if rate == 0.0:
        raise SynthError.zero_division("sample_rate_hz")
    if rate < MIN_SAMPLE_RATE_HZ or rate > MAX_SAMPLE_RATE_HZ:
        raise SynthError.out_of_range(
            "sample_rate_hz",
            f"{rate} not in [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]",
        )
    return rate


def validate_positive_bounded(
    field: str, value: float, min_val: float, max_val: float
) -> float:
    """Validate a positive value in ``[min_val, max_val]`` (**CWE-20 / CWE-369**)."""
    if not isinstance(field, str):
        raise SynthError.out_of_range("field", "field name must be a string")
    min_f = _to_finite_float_raw(f"{field}_min", min_val)
    max_f = _to_finite_float_raw(f"{field}_max", max_val)
    if min_f > max_f:
        raise SynthError.out_of_range(field, f"invalid range [{min_f}, {max_f}]")
    effective_min = max(min_f, SUBNORMAL_THRESHOLD)
    if effective_min > max_f:
        raise SynthError.out_of_range(
            field, f"invalid range [{effective_min}, {max_f}]"
        )
    v = _to_finite_float_raw(field, value)
    if v == 0.0:
        raise SynthError.zero_division(field)
    if v < effective_min or v > max_f:
        raise SynthError.out_of_range(field, f"{v} not in [{effective_min}, {max_f}]")
    return _flush_denormal_unchecked(v)


def validate_nyquist_freq(
    field: str, freq_hz: float, sample_rate_hz: float, min_hz: float
) -> float:
    """Validate frequency in ``[min_hz, NYQUIST_GUARD_RATIO * sample_rate_hz)``."""
    if not isinstance(field, str):
        raise SynthError.out_of_range("field", "field name must be a string")
    sr = validate_sample_rate(sample_rate_hz)
    min_f = _to_finite_float_raw(f"{field}_min", min_hz)
    effective_min = max(min_f, SUBNORMAL_THRESHOLD)
    max_hz = NYQUIST_GUARD_RATIO * sr
    if effective_min >= max_hz:
        raise SynthError.out_of_range(
            field, f"invalid range [{effective_min}, {max_hz})"
        )
    f = _to_finite_float_raw(field, freq_hz)
    if f == 0.0:
        raise SynthError.zero_division(field)
    if f < effective_min or f >= max_hz:
        raise SynthError.out_of_range(
            field, f"{f} must be in [{effective_min}, {max_hz})"
        )
    return _flush_denormal_unchecked(f)


def validate_bridge_gain(field: str, gain: float) -> float:
    """Validate bridge damping gain strictly inside ``|g| < 1.0`` (**CWE-20**)."""
    return validate_range(field, gain, -MAX_BRIDGE_GAIN, MAX_BRIDGE_GAIN)


def validate_int_range(field: str, value: int, min_val: int, max_val: int) -> int:
    """Validate an integer (not ``bool``) in ``[min_val, max_val]`` (**CWE-190**)."""
    if not isinstance(field, str):
        raise SynthError.out_of_range("field", "field name must be a string")
    if isinstance(min_val, bool) or not isinstance(min_val, int):
        raise SynthError.out_of_range(field, "min_val must be an integer")
    if isinstance(max_val, bool) or not isinstance(max_val, int):
        raise SynthError.out_of_range(field, "max_val must be an integer")
    if min_val > max_val:
        raise SynthError.out_of_range(field, f"invalid range [{min_val}, {max_val}]")
    if isinstance(value, bool) or not isinstance(value, int):
        raise SynthError.out_of_range(
            field, f"must be an integer in [{min_val}, {max_val}]"
        )
    if value < min_val or value > max_val:
        raise SynthError.out_of_range(field, f"{value} not in [{min_val}, {max_val}]")
    return value


def validate_block_frames(frames: int) -> int:
    """Validate block frame length ``0 <= frames <= MAX_BLOCK_FRAMES`` (**CWE-400**)."""
    if isinstance(frames, bool) or not isinstance(frames, int) or frames < 0:
        raise SynthError.out_of_range(
            "block_frames", "block frames must be a non-negative integer"
        )
    if frames > MAX_BLOCK_FRAMES:
        raise SynthError.limit_exceeded(
            "MAX_BLOCK_FRAMES", frames, MAX_BLOCK_FRAMES
        )
    return frames


def validate_mutable_float_list(field: str, buf: object) -> list[float]:
    """Validate an output buffer is strictly a mutable Python ``list`` (**CWE-20**)."""
    if not isinstance(buf, list):
        raise SynthError.shape_mismatch(f"{field} must be a mutable list")
    return buf


def validate_sequence_finite(field: str, seq: object) -> list[float]:
    """Validate sequence is ``list`` or ``tuple`` of finite numbers and copy it."""
    if not isinstance(seq, list | tuple):
        raise SynthError.shape_mismatch(f"{field} must be a list or tuple")
    return [_to_finite_float_raw(field, item) for item in seq]


def ms_to_samples_checked(
    field: str, ms: float, sample_rate_hz: float, max_samples: int
) -> int:
    """Convert bounded ms to integer sample count (**CWE-190 / CWE-681**)."""
    ms_val = _to_finite_float_raw(field, ms)
    sr = validate_sample_rate(sample_rate_hz)
    max_s = validate_int_range("max_samples", max_samples, 0, U64_MAX)
    if ms_val < 0.0:
        raise SynthError.out_of_range(field, f"{ms_val} must be >= 0.0")
    raw_f = (ms_val * 0.001) * sr
    if not math.isfinite(raw_f):
        raise SynthError.checked_overflow(field)
    count = round(raw_f)
    if count > U64_MAX:
        raise SynthError.checked_overflow(field)
    if count > max_s:
        raise SynthError.limit_exceeded(field, count, max_s)
    return count


def lowpass_pole_from_hz(cutoff_hz: float, sample_rate_hz: float) -> float:
    """Compute 1-pole lowpass pole clamped to ``[0.0, MAX_BRIDGE_GAIN]``."""
    raw = math.exp(-math.tau * cutoff_hz / sample_rate_hz)
    clamped = min(max(raw, 0.0), MAX_BRIDGE_GAIN)
    return flush_coeff(clamped)


def convex_mix(a: float, b: float, t: float) -> float:
    """Overflow-safe linear interpolation ``(1 - t)*a + t*b`` for ``t in [0, 1]``."""
    if not (math.isfinite(a) and math.isfinite(b) and math.isfinite(t)):
        raise SynthError.non_finite_output()
    if t <= 0.0:
        return flush_denormal(a)
    if t >= 1.0:
        return flush_denormal(b)
    max_abs = max(abs(a), abs(b))
    if max_abs > 1.0e300:
        half = (1.0 - t) * (a * 0.5) + t * (b * 0.5)
        if not math.isfinite(half):
            raise SynthError.non_finite_output()
        limit = F64_MAX * 0.5
        if half >= limit:
            mixed = F64_MAX
        elif half <= -limit:
            mixed = -F64_MAX
        else:
            mixed = half * 2.0
    else:
        mixed = (1.0 - t) * a + t * b
    return flush_denormal(mixed)


def _eval_4tap_scaled(
    ym1: float,
    y0: float,
    y1: float,
    y2: float,
    w_m1: float,
    w_0: float,
    w_1: float,
    w_2: float,
) -> float:
    max_abs = max(abs(ym1), abs(y0), abs(y1), abs(y2))
    if max_abs > 1.0e290:
        scaled = (
            w_m1 * (ym1 * 0.25)
            + w_0 * (y0 * 0.25)
            + w_1 * (y1 * 0.25)
            + w_2 * (y2 * 0.25)
        )
        if not math.isfinite(scaled):
            raise SynthError.non_finite_output()
        limit = F64_MAX * 0.25
        if scaled >= limit:
            val = F64_MAX
        elif scaled <= -limit:
            val = -F64_MAX
        else:
            val = scaled * 4.0
    else:
        val = w_m1 * ym1 + w_0 * y0 + w_1 * y1 + w_2 * y2
    return flush_denormal(val)


def hermite_interp(
    ym1: float, y0: float, y1: float, y2: float, t: float
) -> float:
    """Overflow-safe 4-point cubic Hermite interpolation over ``[ym1, y0, y1, y2]``."""
    if not (
        math.isfinite(ym1)
        and math.isfinite(y0)
        and math.isfinite(y1)
        and math.isfinite(y2)
        and math.isfinite(t)
    ):
        raise SynthError.non_finite_output()
    one_m_t = 1.0 - t
    t2 = t * t
    t3 = t2 * t
    w_m1 = -0.5 * t * one_m_t * one_m_t
    w_0 = 1.0 - 2.5 * t2 + 1.5 * t3
    w_1 = 0.5 * t + 2.0 * t2 - 1.5 * t3
    w_2 = -0.5 * t2 * one_m_t
    return _eval_4tap_scaled(ym1, y0, y1, y2, w_m1, w_0, w_1, w_2)


def lagrange_cubic_interp(
    ym1: float, y0: float, y1: float, y2: float, mu: float
) -> float:
    """Overflow-safe 4-point centered cubic Lagrange interpolation."""
    if not (
        math.isfinite(ym1)
        and math.isfinite(y0)
        and math.isfinite(y1)
        and math.isfinite(y2)
        and math.isfinite(mu)
    ):
        raise SynthError.non_finite_output()
    m_m1 = mu - 1.0
    m_m2 = mu - 2.0
    m_p1 = mu + 1.0
    w_m1 = (-mu * m_m1 * m_m2) / 6.0
    w_0 = (m_p1 * m_m1 * m_m2) * 0.5
    w_1 = (-m_p1 * mu * m_m2) * 0.5
    w_2 = (m_p1 * mu * m_m1) / 6.0
    return _eval_4tap_scaled(ym1, y0, y1, y2, w_m1, w_0, w_1, w_2)


class ScaledSqAccum:
    """Overflow-safe scaled accumulator for weighted squares ``sum w_i * x_i^2``.

    Scales by the running maximum ``|x_i|`` so intermediate ``x_i^2`` never
    overflows to ``+Inf`` on extreme finite samples.
    """

    __slots__ = ("_scale", "_scaled_sum")

    def __init__(self) -> None:
        self._scale: float = 0.0
        self._scaled_sum: float = 0.0

    def add_weighted_sq(self, weight: float, val: float) -> None:
        """Accumulate ``weight * val^2`` safely."""
        if weight <= 0.0 or not math.isfinite(val):
            return
        abs_val = abs(val)
        if abs_val == 0.0:
            return
        if self._scale == 0.0:
            self._scale = abs_val
            self._scaled_sum = weight
        elif abs_val <= self._scale:
            ratio = abs_val / self._scale
            self._scaled_sum += weight * ratio * ratio
        else:
            ratio = self._scale / abs_val
            self._scaled_sum = self._scaled_sum * ratio * ratio + weight
            self._scale = abs_val

    def finish(self) -> float:
        """Finalize and return the saturated, FTZ-flushed energy sum."""
        if self._scale == 0.0 or self._scaled_sum <= 0.0:
            return 0.0
        half_prod = self._scale * self._scaled_sum
        if math.isfinite(half_prod):
            prod = self._scale * half_prod
            total = prod if math.isfinite(prod) else F64_MAX
        else:
            total = F64_MAX
        if total < SUBNORMAL_THRESHOLD:
            return 0.0
        return total


class SplitMix64:
    """Deterministic 64-bit SplitMix64 PRNG (bit-exact across platforms)."""

    __slots__ = ("state",)

    def __init__(self, seed: int) -> None:
        self.state: int = validate_int_range("seed", seed, 0, U64_MAX)

    def clone(self) -> SplitMix64:
        """Return an independent copy of this generator."""
        copy_rng = SplitMix64.__new__(SplitMix64)
        copy_rng.state = self.state
        return copy_rng

    def next_u64(self) -> int:
        """Advance state and return next 64-bit unsigned integer."""
        self.state = (self.state + 0x9E37_79B9_7F4A_7C15) & U64_MAX
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & U64_MAX
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & U64_MAX
        return z ^ (z >> 31)

    def next_unit(self) -> float:
        """Return uniform float in ``[0.0, 1.0)``."""
        return (self.next_u64() >> 11) / float(1 << 53)

    def next_bipolar(self) -> float:
        """Return uniform float in ``[-1.0, 1.0)``."""
        return self.next_unit() * 2.0 - 1.0


class RingDelayLine:
    """Bounded ring delay line with checked sizing and transactional staging."""

    __slots__ = ("_buf", "_write_idx", "_max_delay_samples")

    def __init__(self, max_delay_samples: int) -> None:
        max_d = validate_int_range("max_delay_samples", max_delay_samples, 0, U64_MAX)
        if max_d > MAX_STRING_DELAY_SAMPLES:
            raise SynthError.limit_exceeded(
                "MAX_STRING_DELAY_SAMPLES", max_d, MAX_STRING_DELAY_SAMPLES
            )
        alloc_len = max_d + 8
        if alloc_len > U64_MAX:
            raise SynthError.checked_overflow("delay_line_len")
        self._buf: list[float] = [0.0] * alloc_len
        self._write_idx: int = 0
        self._max_delay_samples: int = max_d

    @property
    def max_delay_samples(self) -> int:
        """Maximum integer delay supported by this ring buffer."""
        return self._max_delay_samples

    def clone(self) -> RingDelayLine:
        """Return an independent deep copy of this delay line."""
        copy_line = RingDelayLine.__new__(RingDelayLine)
        copy_line._buf = self._buf.copy()
        copy_line._write_idx = self._write_idx
        copy_line._max_delay_samples = self._max_delay_samples
        return copy_line

    def reset(self) -> None:
        """Zero all delay memory and reset write index."""
        self._buf[:] = [0.0] * len(self._buf)
        self._write_idx = 0

    def push(self, sample: float) -> None:
        """Push one FTZ-flushed sample into the ring buffer."""
        buf_len = len(self._buf)
        self._buf[self._write_idx] = flush_coeff(sample)
        self._write_idx = (self._write_idx + 1) % buf_len

    def read_int(self, delay_samples: int) -> float:
        """Read sample delayed by ``delay_samples`` (0 returns ``0.0``)."""
        if delay_samples == 0:
            return 0.0
        buf_len = len(self._buf)
        d = min(delay_samples, self._max_delay_samples + 4)
        idx = (self._write_idx + buf_len - (d % buf_len)) % buf_len
        return self._buf[idx]

    def accumulate_energy(self, active_window: int, accum: ScaledSqAccum) -> None:
        """Accumulate squared samples across ``1..=active_window``."""
        count = min(active_window, self._max_delay_samples)
        for d in range(1, count + 1):
            accum.add_weighted_sq(1.0, self.read_int(d))

    def commit(self, staged: list[float]) -> None:
        """Append all staged samples after transactional block completion."""
        for s in staged:
            self.push(s)


class StagedDelayView:
    """Staged write view over ``RingDelayLine`` for transactional rollback."""

    __slots__ = ("_base", "_staged")

    def __init__(self, base: RingDelayLine) -> None:
        self._base: RingDelayLine = base
        self._staged: list[float] = []

    def read_int(self, delay_samples: int) -> float:
        """Read integer-delayed sample across staged and committed samples."""
        if delay_samples == 0:
            return 0.0
        n = len(self._staged)
        if delay_samples <= n:
            return self._staged[n - delay_samples]
        return self._base.read_int(delay_samples - n)

    def read_lagrange_cubic(self, delay_samples: float) -> float:
        """Read fractional delay via 4-point centered cubic Lagrange interpolation."""
        max_d = float(self._base.max_delay_samples)
        d = min(max(delay_samples, 1.0), max_d)
        if d < 2.0:
            y0 = self.read_int(1)
            y1 = self.read_int(2)
            return convex_mix(y0, y1, d - 1.0)
        int_d = int(math.floor(d))
        mu = d - float(int_d)
        if mu == 0.0:
            return flush_denormal(self.read_int(int_d))
        ym1 = self.read_int(int_d - 1)
        y0 = self.read_int(int_d)
        y1 = self.read_int(int_d + 1)
        y2 = self.read_int(int_d + 2)
        return lagrange_cubic_interp(ym1, y0, y1, y2, mu)

    def push(self, sample: float) -> None:
        """Validate and append one staged sample."""
        self._staged.append(flush_denormal(sample))

    def into_staged(self) -> list[float]:
        """Return staged sample list for commit."""
        return self._staged
