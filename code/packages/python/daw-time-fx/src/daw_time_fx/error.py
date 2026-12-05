"""Error taxonomy, CWE guards, FTZ flushing, overflow-safe helpers, and delay line.

Mirrors ``daw-time-fx/src/error.rs`` (DAW06) in pure Python with zero third-party
runtime dependencies, zero regular expressions (CWE-1333), zero recursion
(CWE-674), strict boolean rejection, ``OverflowError`` guards for huge
integers, and transactional ring-buffer staging.
"""

from __future__ import annotations

import math
import sys
from collections.abc import Sequence
from numbers import Integral, Real

# ---------------------------------------------------------------------------
# Security & DSP Domain Constants
# ---------------------------------------------------------------------------

MIN_SAMPLE_RATE_HZ: float = 1.0
MAX_SAMPLE_RATE_HZ: float = 384_000.0
MAX_CHANNELS: int = 16
MAX_BLOCK_FRAMES: int = 65_536
MAX_DELAY_SECONDS: float = 10.0
MAX_FEEDBACK: float = 0.995
MAX_VOICES: int = 8
MAX_STAGES: int = 16
FDN_CHANNELS: int = 8
NYQUIST_GUARD_RATIO: float = 0.495
MAX_LFO_RATE_HZ: float = 20.0
MAX_MOD_DEPTH_MS: float = 50.0
MAX_CHORUS_BASE_DELAY_MS: float = 50.0
MAX_FLANGER_DELAY_MS: float = 50.0
MIN_RT60_SECONDS: float = 0.05
MAX_RT60_SECONDS: float = 30.0
MIN_ROOM_SIZE: float = 0.1
MAX_ROOM_SIZE: float = 2.0
MAX_PRE_DELAY_MS: float = 250.0
MAX_DRIVE: float = 10.0
SUBNORMAL_THRESHOLD: float = 1.0e-30

_F64_MAX: float = sys.float_info.max
_USIZE_MAX: int = (1 << 64) - 1
_ERROR_INT_PREVIEW_LIMIT: int = 1_000_000_000


def _format_bounded_int(value: int) -> str:
    """Format an integer safely in O(1) without triggering int_max_str_digits."""
    if -_ERROR_INT_PREVIEW_LIMIT <= value <= _ERROR_INT_PREVIEW_LIMIT:
        return str(value)
    return "<out-of-range int>"


def _safe_repr(value: object) -> str:
    """Return a bounded O(1) string representation for error diagnostics."""
    if isinstance(value, bool):
        return repr(value)
    if isinstance(value, int):
        return _format_bounded_int(value)
    if isinstance(value, float):
        return repr(value)
    return f"<{type(value).__name__}>"


class TimeFxError(ValueError):
    """Closed error type raised by all ``daw_time_fx`` APIs."""

    def __init__(
        self,
        kind: str,
        message: str,
        *,
        field: str | None = None,
        detail: str | None = None,
        limit: str | None = None,
        actual: int | None = None,
        max_val: int | None = None,
    ) -> None:
        super().__init__(message)
        self.kind = kind
        self.field = field
        self.detail = detail
        self.limit = limit
        self.actual = actual
        self.max = max_val

    @classmethod
    def non_finite_input(cls, field: str) -> TimeFxError:
        return cls(
            "NonFiniteInput",
            f"non-finite input (NaN/Inf) for '{field}'",
            field=field,
        )

    @classmethod
    def out_of_range(cls, field: str, detail: str) -> TimeFxError:
        return cls(
            "OutOfRange",
            f"parameter '{field}' out of range: {detail}",
            field=field,
            detail=detail,
        )

    @classmethod
    def zero_division(cls, field: str) -> TimeFxError:
        return cls(
            "ZeroDivision",
            f"division by zero: '{field}' must be non-zero",
            field=field,
        )

    @classmethod
    def zero_dimension(cls, field: str) -> TimeFxError:
        return cls(
            "ZeroDimension",
            f"dimension '{field}' must be >= 1",
            field=field,
        )

    @classmethod
    def limit_exceeded(cls, limit: str, actual: int, max_val: int) -> TimeFxError:
        actual_str = _format_bounded_int(actual)
        max_str = _format_bounded_int(max_val)
        return cls(
            "LimitExceeded",
            f"limit '{limit}' exceeded: {actual_str} > {max_str}",
            limit=limit,
            actual=actual,
            max_val=max_val,
        )

    @classmethod
    def checked_overflow(cls, field: str) -> TimeFxError:
        return cls(
            "CheckedOverflow",
            f"checked integer overflow while sizing '{field}'",
            field=field,
        )

    @classmethod
    def shape_mismatch(cls, detail: str) -> TimeFxError:
        return cls(
            "ShapeMismatch",
            f"buffer or config shape mismatch: {detail}",
            detail=detail,
        )

    @classmethod
    def non_finite_output(cls) -> TimeFxError:
        return cls(
            "NonFiniteOutput",
            "internal DSP stage produced a non-finite sample",
        )

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, TimeFxError):
            return NotImplemented
        return (
            self.kind == other.kind
            and self.field == other.field
            and self.detail == other.detail
            and self.limit == other.limit
            and self.actual == other.actual
            and self.max == other.max
        )


def _to_finite_float(
    field: str,
    value: object,
    *,
    output_error: bool = False,
) -> float:
    """Convert numeric input to a finite binary64 float, rejecting bool & huge ints."""
    if isinstance(value, bool) or not isinstance(value, Real):
        if output_error:
            raise TimeFxError.non_finite_output()
        raise TimeFxError.non_finite_input(field)
    try:
        converted = float(value)
    except OverflowError as exc:
        if output_error:
            raise TimeFxError.non_finite_output() from exc
        raise TimeFxError.non_finite_input(field) from exc
    if not math.isfinite(converted):
        if output_error:
            raise TimeFxError.non_finite_output()
        raise TimeFxError.non_finite_input(field)
    return converted


def _to_exact_int(field: str, value: object) -> int:
    """Convert an exact integer (never bool) to ``int``."""
    if isinstance(value, bool) or not isinstance(value, Integral):
        raise TimeFxError.out_of_range(
            field, f"expected integer for '{field}', got {_safe_repr(value)}"
        )
    return int(value)


def _canonicalize_finite(val: float) -> float:
    """Flush IEEE-754 subnormals (|x| < SUBNORMAL_THRESHOLD) and -0.0 to +0.0."""
    if abs(val) < SUBNORMAL_THRESHOLD:
        return 0.0
    return val


def flush_denormal(x: object) -> float:
    """Flush IEEE-754 subnormals (|x| < SUBNORMAL_THRESHOLD) and -0.0 to +0.0.

    Rejects NaN, ±Inf, booleans, and non-finite inputs with
    ``TimeFxError(kind="NonFiniteOutput")``.
    """
    return _canonicalize_finite(_to_finite_float("output", x, output_error=True))


def validate_finite(field: str, value: object) -> float:
    """Validate a finite floating-point scalar and FTZ-canonicalize (CWE-20)."""
    return _canonicalize_finite(_to_finite_float(field, value, output_error=False))


def validate_range(
    field: str,
    value: object,
    min_val: float,
    max_val: float,
) -> float:
    """Validate a scalar in ``[min_val, max_val]`` and FTZ-canonicalize."""
    val = _to_finite_float(field, value, output_error=False)
    if val < min_val or val > max_val:
        raise TimeFxError.out_of_range(field, f"{val} not in [{min_val}, {max_val}]")
    return _canonicalize_finite(val)


def validate_sample_rate(sample_rate_hz: object) -> float:
    """Validate ``sample_rate_hz`` in ``[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]``."""
    sr = _to_finite_float("sample_rate_hz", sample_rate_hz, output_error=False)
    if sr == 0.0:
        raise TimeFxError.zero_division("sample_rate_hz")
    if sr < MIN_SAMPLE_RATE_HZ or sr > MAX_SAMPLE_RATE_HZ:
        raise TimeFxError.out_of_range(
            "sample_rate_hz",
            f"{sr} not in [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]",
        )
    return sr


def validate_channels(channels: object) -> int:
    """Validate channel count in ``1..=MAX_CHANNELS``."""
    ch = _to_exact_int("channels", channels)
    if ch < 0:
        raise TimeFxError.out_of_range(
            "channels", f"{_format_bounded_int(ch)} must be >= 1"
        )
    if ch == 0:
        raise TimeFxError.zero_dimension("channels")
    if ch > MAX_CHANNELS:
        raise TimeFxError.limit_exceeded("MAX_CHANNELS", ch, MAX_CHANNELS)
    return ch


def validate_feedback(field: str, feedback: object) -> float:
    """Validate feedback ``g`` in ``[-MAX_FEEDBACK, MAX_FEEDBACK]``."""
    return validate_range(field, feedback, -MAX_FEEDBACK, MAX_FEEDBACK)


def validate_nyquist_freq(
    field: str,
    freq_hz: object,
    sample_rate_hz: float,
) -> float:
    """Validate frequency inside ``[max(1e-4, 1e-6 * sr), 0.495 * sr)``."""
    freq = _to_finite_float(field, freq_hz, output_error=False)
    if freq == 0.0:
        raise TimeFxError.zero_division(field)
    min_hz = max(1.0e-6 * sample_rate_hz, 1.0e-4)
    max_hz = NYQUIST_GUARD_RATIO * sample_rate_hz
    if freq < min_hz or freq >= max_hz:
        raise TimeFxError.out_of_range(field, f"{freq} must be in [{min_hz}, {max_hz})")
    return freq


def validate_positive_bounded(
    field: str,
    value: object,
    min_val: float,
    max_val: float,
) -> float:
    """Validate a positive non-subnormal value in ``[max(min_val, 1e-30), max_val]``."""
    val = _to_finite_float(field, value, output_error=False)
    if val == 0.0:
        raise TimeFxError.zero_division(field)
    effective_min = max(min_val, SUBNORMAL_THRESHOLD)
    if val < effective_min or val > max_val:
        raise TimeFxError.out_of_range(
            field, f"{val} not in [{effective_min}, {max_val}]"
        )
    return val


def seconds_to_samples_checked(
    field: str,
    seconds: object,
    sample_rate_hz: object,
) -> int:
    """Convert bounded seconds to integer sample count with overflow checks."""
    raw_sec = _to_finite_float(field, seconds, output_error=False)
    sr = validate_sample_rate(sample_rate_hz)
    if raw_sec < 0.0:
        raise TimeFxError.out_of_range(field, f"{raw_sec} must be >= 0.0")
    sec = _canonicalize_finite(raw_sec)
    product = sec * sr
    if not math.isfinite(product):
        raise TimeFxError.checked_overflow(field)
    count = math.ceil(product)
    if count > _USIZE_MAX:
        raise TimeFxError.checked_overflow(field)
    max_allowed = math.ceil(MAX_DELAY_SECONDS * MAX_SAMPLE_RATE_HZ)
    if count > max_allowed:
        raise TimeFxError.limit_exceeded("MAX_DELAY_SAMPLES", count, max_allowed)
    return count


def validate_block_mutable(
    channels: object,
    expected_channels: int,
) -> tuple[int, list[list[float]]]:
    """Validate channel lists and FTZ-canonicalize all samples upfront for atomicity."""
    if not isinstance(channels, Sequence) or isinstance(
        channels, (str, bytes, bytearray)
    ):
        raise TimeFxError.shape_mismatch("channels must be a sequence of channel lists")
    if len(channels) != expected_channels:
        raise TimeFxError.shape_mismatch(
            f"expected {expected_channels} channels, got {len(channels)}"
        )

    for idx, ch in enumerate(channels):
        if not isinstance(ch, list):
            raise TimeFxError.shape_mismatch(
                f"channel {idx} must be a list of floats"
            )

    frames = len(channels[0])
    if frames > MAX_BLOCK_FRAMES:
        raise TimeFxError.limit_exceeded("MAX_BLOCK_FRAMES", frames, MAX_BLOCK_FRAMES)

    if frames > 0 and len({id(ch) for ch in channels}) != expected_channels:
        raise TimeFxError.shape_mismatch("channel buffers must be distinct objects")

    dry_channels: list[list[float]] = []
    for idx, ch in enumerate(channels):
        if len(ch) != frames:
            raise TimeFxError.shape_mismatch(
                f"channel {idx} has {len(ch)} frames, expected {frames}"
            )
        clean_ch: list[float] = []
        for s in ch:
            clean_ch.append(validate_finite("sample", s))
        dry_channels.append(clean_ch)
    return frames, dry_channels


def convex_mix(a: float, b: float, t: float) -> float:
    """Overflow-safe convex combination ``(1 - t) * a + t * b`` for ``t in [0, 1]``."""
    if not math.isfinite(a) or not math.isfinite(b) or not math.isfinite(t):
        raise TimeFxError.non_finite_output()
    if t <= 0.0:
        return flush_denormal(a)
    if t >= 1.0:
        return flush_denormal(b)
    max_abs = max(abs(a), abs(b))
    if max_abs > 1.0e300:
        half = (1.0 - t) * (a * 0.5) + t * (b * 0.5)
        limit = _F64_MAX * 0.5
        if half >= limit:
            mixed = _F64_MAX
        elif half <= -limit:
            mixed = -_F64_MAX
        else:
            mixed = half * 2.0
    else:
        mixed = (1.0 - t) * a + t * b
    return flush_denormal(mixed)


def hermite_interp(ym1: float, y0: float, y1: float, y2: float, t: float) -> float:
    """4-point cubic Hermite interpolation with overflow-safe pre-scaling."""
    if (
        not math.isfinite(ym1)
        or not math.isfinite(y0)
        or not math.isfinite(y1)
        or not math.isfinite(y2)
        or not math.isfinite(t)
    ):
        raise TimeFxError.non_finite_output()
    one_m_t = 1.0 - t
    t2 = t * t
    t3 = t2 * t
    w_m1 = -0.5 * t * one_m_t * one_m_t
    w_0 = 1.0 - 2.5 * t2 + 1.5 * t3
    w_1 = 0.5 * t + 2.0 * t2 - 1.5 * t3
    w_2 = -0.5 * t2 * one_m_t

    max_abs = max(abs(ym1), abs(y0), abs(y1), abs(y2))
    if max_abs > 1.0e290:
        scaled = (
            w_m1 * (ym1 * 0.25)
            + w_0 * (y0 * 0.25)
            + w_1 * (y1 * 0.25)
            + w_2 * (y2 * 0.25)
        )
        max_scaled = _F64_MAX * 0.25
        if scaled >= max_scaled:
            val = _F64_MAX
        elif scaled <= -max_scaled:
            val = -_F64_MAX
        else:
            val = scaled * 4.0
    else:
        val = w_m1 * ym1 + w_0 * y0 + w_1 * y1 + w_2 * y2
    return flush_denormal(val)


def lowpass_pole(cutoff_hz: float, sample_rate_hz: float) -> float:
    """Compute 1-pole lowpass feedback pole ``exp(-2 * pi * cutoff_hz / sr)``."""
    return math.exp(-math.tau * cutoff_hz / sample_rate_hz)


def advance_phase(phase: float, rate_hz: float, sample_rate_hz: float) -> float:
    """Advance LFO phase in ``[0, tau)`` without precision drift."""
    if rate_hz <= 0.0:
        return phase
    inc = math.tau * rate_hz / sample_rate_hz
    next_phase = phase + inc
    if next_phase >= math.tau:
        wrapped = next_phase % math.tau
        return 0.0 if wrapped >= math.tau else wrapped
    return next_phase


def finalize_energy_sq(total: float) -> float:
    """Clamp non-finite energy totals to ``_F64_MAX`` and flush sub-FTZ to ``+0.0``."""
    if not math.isfinite(total):
        return _F64_MAX
    if total < SUBNORMAL_THRESHOLD:
        return 0.0
    return total


class RingDelayLine:
    """Fixed-capacity ring-buffer delay line supporting non-mutating staged reads."""

    __slots__ = ("buf", "write_idx", "max_delay_samples")

    def __init__(self, max_delay_samples: int) -> None:
        if max_delay_samples < 0 or max_delay_samples > _USIZE_MAX - 8:
            raise TimeFxError.checked_overflow("delay_buffer_capacity")
        cap = max_delay_samples + 8
        self.buf: list[float] = [0.0] * cap
        self.write_idx: int = 0
        self.max_delay_samples: int = max_delay_samples

    def clone(self) -> RingDelayLine:
        copy_line = RingDelayLine.__new__(RingDelayLine)
        copy_line.buf = self.buf.copy()
        copy_line.write_idx = self.write_idx
        copy_line.max_delay_samples = self.max_delay_samples
        return copy_line

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, RingDelayLine):
            return NotImplemented
        return (
            self.write_idx == other.write_idx
            and self.max_delay_samples == other.max_delay_samples
            and self.buf == other.buf
        )

    def reset(self) -> None:
        self.buf = [0.0] * len(self.buf)
        self.write_idx = 0

    def staged_view(self) -> StagedDelayView:
        return StagedDelayView(self)

    def commit_staged(self, staged: list[float]) -> None:
        cap = len(self.buf)
        if len(staged) >= cap:
            self.buf[:] = staged[-cap:]
            self.write_idx = 0
        else:
            w = self.write_idx
            buf = self.buf
            for s in staged:
                buf[w] = s
                w = (w + 1) % cap
            self.write_idx = w

    def active_energy_sq(self, active_len: int) -> float:
        cap = len(self.buf)
        length = min(active_len, cap)
        total = 0.0
        w = self.write_idx
        buf = self.buf
        for back in range(1, length + 1):
            idx = (w + cap - back) % cap
            s = buf[idx]
            total += s * s
        return total


class StagedDelayView:
    """Read-only view over a ``RingDelayLine`` plus a staged per-block write log."""

    __slots__ = ("_base", "staged")

    def __init__(self, base: RingDelayLine) -> None:
        self._base = base
        self.staged: list[float] = []

    def read_int(self, k: int) -> float:
        step = len(self.staged)
        if k <= step:
            return self.staged[step - k]
        buf = self._base.buf
        cap = len(buf)
        back = k - step
        idx = (self._base.write_idx + cap - (back % cap)) % cap
        return buf[idx]

    def read_fractional(
        self,
        delay_samples: float,
        current_input: float | None,
    ) -> float:
        max_d = float(self._base.max_delay_samples)
        d = max(0.0, min(delay_samples, max_d))
        if d < 1.0:
            y1 = self.read_int(1)
            if current_input is not None:
                return convex_mix(current_input, y1, d)
            return flush_denormal(y1)
        if d < 2.0:
            y0 = self.read_int(1)
            y1 = self.read_int(2)
            return convex_mix(y0, y1, d - 1.0)
        int_d = math.floor(d)
        frac = d - float(int_d)
        if frac == 0.0:
            return flush_denormal(self.read_int(int_d))
        ym1 = self.read_int(int_d - 1)
        y0 = self.read_int(int_d)
        y1 = self.read_int(int_d + 1)
        y2 = self.read_int(int_d + 2)
        return hermite_interp(ym1, y0, y1, y2, frac)

    def push(self, sample: float) -> None:
        self.staged.append(flush_denormal(sample))
