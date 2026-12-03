"""Validation bounds, error taxonomy, FTZ flushing, and narrowing (`DAW02`).

Every public constructor, setter, and audio processing entrypoint in ``daw_mixer``
routes through these validators so hostile inputs (``NaN``, ``+/-Inf``, huge integers,
booleans, subnormals, zero sample rates/dimensions, oversized capacities, and integer
overflows) fail closed before any allocation or buffer mutation occurs.
"""

from __future__ import annotations

import math
import struct
import sys

MAX_CHANNELS: int = 16
"""Maximum channels permitted in a single ``AudioBlock`` (**CWE-400**)."""

MAX_BLOCK_FRAMES: int = 65_536
"""Maximum frames permitted in a single ``AudioBlock`` or render call (**CWE-400**)."""

MAX_SAMPLE_RATE_HZ: float = 384_000.0
"""Maximum supported sample rate in Hertz (**CWE-400**)."""

MIN_SAMPLE_RATE_HZ: float = 1.0
"""Minimum supported sample rate in Hertz (**CWE-369**)."""

MAX_BUSES: int = 32
"""Maximum number of buses in a ``StudioMixer`` (**CWE-400**)."""

MAX_STRIPS: int = 128
"""Maximum number of channel strips in a ``StudioMixer`` (**CWE-400**)."""

MAX_SENDS: int = 256
"""Maximum total aux sends across all strips and buses (**CWE-400**)."""

MAX_AUTOMATION_POINTS: int = 65_536
"""Maximum breakpoints in an ``AutomationLane`` (**CWE-400**)."""

MAX_AUTOMATION_SECONDS: float = 86_400.0
"""Maximum automation timestamp in seconds (24 hours, **CWE-190 / CWE-400**)."""

MIN_GAIN_DB: float = -144.0
"""Minimum gain in dBFS accepted by dB setters (**CWE-20**)."""

MAX_GAIN_DB: float = 24.0
"""Maximum gain in dBFS accepted by dB setters (**CWE-20**)."""

MIN_GAIN_LINEAR: float = 0.0
"""Minimum linear gain (``0.0`` = digital silence, **CWE-20**)."""

MAX_GAIN_LINEAR: float = 16.0
"""Maximum linear gain (``16.0`` ≈ ``+24.08 dB``, **CWE-20**)."""

MAX_LOOKAHEAD_SECONDS: float = 0.02
"""Maximum lookahead window in seconds for ``SafetyLimiter`` (**CWE-400**)."""

MIN_RELEASE_SECONDS: float = 0.001
"""Minimum release time in seconds for ``SafetyLimiter`` (**CWE-369**)."""

MAX_RELEASE_SECONDS: float = 5.0
"""Maximum release time in seconds for ``SafetyLimiter`` (**CWE-400**)."""

SUBNORMAL_THRESHOLD: float = 1.0e-30
"""Flush-to-zero (FTZ) threshold for ``f64`` samples (**CWE-20**)."""

SUBNORMAL_THRESHOLD_F32: float = 1.0e-20
"""Flush-to-zero (FTZ) threshold for narrowed ``f32`` samples (**CWE-20 / CWE-681**)."""

_SUBNORMAL_THRESHOLD_F32_IEEE: float = struct.unpack(
    "!f", struct.pack("!f", SUBNORMAL_THRESHOLD_F32)
)[0]

I16_MIN: int = -32_768
I16_MAX: int = 32_767
U32_MAX: int = 0xFFFF_FFFF
I64_MIN: int = -(1 << 63)
I64_MAX: int = (1 << 63) - 1
U64_MAX: int = 0xFFFF_FFFF_FFFF_FFFF
USIZE_MAX: int = U64_MAX

F32_MAX: float = (2.0 - 2.0**-23) * (2.0**127)
F64_MAX: float = sys.float_info.max


class MixerError(ValueError):
    """Error raised by ``daw_mixer`` on invalid inputs, limits, or routing cycles."""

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
        context: str | None = None,
        expected: str | None = None,
        index: int | None = None,
        source: int | None = None,
        target: int | None = None,
    ) -> None:
        super().__init__(message)
        self.kind = kind
        self.field = field
        self.detail = detail
        self.limit = limit
        self.actual = actual
        self.max = max_value
        self.context = context
        self.expected = expected
        self.index = index
        self.source = source
        self.target = target

    @classmethod
    def non_finite_input(cls, field: str) -> MixerError:
        """Create a ``NonFiniteInput`` error (**CWE-20**)."""
        return cls(
            "NonFiniteInput",
            f"non-finite floating-point input for '{field}'",
            field=field,
        )

    @classmethod
    def out_of_range(cls, field: str, detail: str) -> MixerError:
        """Create an ``OutOfRange`` error (**CWE-20**)."""
        return cls(
            "OutOfRange",
            f"parameter '{field}' out of range: {detail}",
            field=field,
            detail=detail,
        )

    @classmethod
    def zero_division(cls, field: str) -> MixerError:
        """Create a ``ZeroDivision`` error (**CWE-369**)."""
        return cls(
            "ZeroDivision",
            f"divisor '{field}' must be non-zero",
            field=field,
        )

    @classmethod
    def zero_dimension(cls, field: str) -> MixerError:
        """Create a ``ZeroDimension`` error (**CWE-369 / CWE-20**)."""
        return cls(
            "ZeroDimension",
            f"dimension '{field}' must be greater than zero",
            field=field,
        )

    @classmethod
    def limit_exceeded(cls, limit: str, actual: int, max_value: int) -> MixerError:
        """Create a ``LimitExceeded`` error (**CWE-400**)."""
        return cls(
            "LimitExceeded",
            f"limit '{limit}' exceeded: {actual} > {max_value}",
            limit=limit,
            actual=actual,
            max_value=max_value,
        )

    @classmethod
    def checked_overflow(cls, context: str) -> MixerError:
        """Create a ``CheckedOverflow`` error (**CWE-190**)."""
        return cls(
            "CheckedOverflow",
            f"integer arithmetic overflow in '{context}'",
            context=context,
        )

    @classmethod
    def dimension_mismatch(cls, expected: str, actual: str) -> MixerError:
        """Create a ``DimensionMismatch`` error."""
        return cls(
            "DimensionMismatch",
            f"dimension mismatch: expected {expected}, got {actual}",
            expected=expected,
            detail=actual,
        )

    @classmethod
    def non_monotonic_time(cls, index: int) -> MixerError:
        """Create a ``NonMonotonicTime`` error (**CWE-20**)."""
        return cls(
            "NonMonotonicTime",
            f"automation breakpoint timestamp at index {index} is non-monotonic",
            index=index,
        )

    @classmethod
    def cycle_detected(cls, source: int, target: int) -> MixerError:
        """Create a ``CycleDetected`` error (**CWE-674 / CWE-835**)."""
        return cls(
            "CycleDetected",
            f"bus routing edge {source} -> {target} introduces a feedback cycle",
            source=source,
            target=target,
        )

    @classmethod
    def invalid_routing(cls, detail: str) -> MixerError:
        """Create an ``InvalidRouting`` error."""
        return cls(
            "InvalidRouting",
            f"invalid mixer routing: {detail}",
            detail=detail,
        )

    @classmethod
    def non_finite_output(cls) -> MixerError:
        """Create a ``NonFiniteOutput`` error (**CWE-20**)."""
        return cls(
            "NonFiniteOutput",
            "mixer computation produced non-finite output",
        )


def _to_finite_float_or_raise(x: object, *, as_output: bool, field: str) -> float:
    """Convert numeric input to finite float, guarding bools and huge ints."""
    if isinstance(x, bool) or not isinstance(x, int | float):
        if as_output:
            raise MixerError.non_finite_output()
        raise MixerError.non_finite_input(field)
    try:
        fx = float(x)
    except OverflowError as exc:
        if as_output:
            raise MixerError.non_finite_output() from exc
        raise MixerError.non_finite_input(field) from exc
    if not math.isfinite(fx):
        if as_output:
            raise MixerError.non_finite_output()
        raise MixerError.non_finite_input(field)
    return fx


def flush_denormal_unchecked(x: float) -> float:
    """Canonicalize a finite float by flushing subnormals and ``-0.0`` to ``+0.0``."""
    if not math.isfinite(x) or x == 0.0 or abs(x) < SUBNORMAL_THRESHOLD:
        return 0.0
    return x


def flush_denormal_f32_unchecked(x: float) -> float:
    """Flush ``f32`` subnormals and ``-0.0`` to canonical ``+0.0``."""
    if not math.isfinite(x) or x == 0.0 or abs(x) < _SUBNORMAL_THRESHOLD_F32_IEEE:
        return 0.0
    return x


def flush_denormal(x: float) -> float:
    """Flush IEEE 754 subnormals, ``-0.0``, and denormal tails to canonical ``+0.0``.

    Raises ``MixerError(NonFiniteOutput)`` if ``x`` is non-finite or non-numeric.
    """
    fx = _to_finite_float_or_raise(x, as_output=True, field="value")
    return flush_denormal_unchecked(fx)


def validate_finite(field: str, x: float) -> float:
    """Validate that ``x`` is finite and flush subnormals / ``-0.0`` to ``+0.0``."""
    fx = _to_finite_float_or_raise(x, as_output=False, field=field)
    return flush_denormal_unchecked(fx)


def validate_int_range(field: str, value: object, min_val: int, max_val: int) -> int:
    """Validate that ``value`` is a non-bool integer in ``[min_val, max_val]``."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise MixerError.out_of_range(
            field, f"must be an integer in [{min_val}, {max_val}]"
        )
    if value < min_val or value > max_val:
        raise MixerError.out_of_range(
            field, f"{value} not in [{min_val}, {max_val}]"
        )
    return value


def validate_u64(field: str, value: object) -> int:
    """Validate an unsigned 64-bit integer in ``[0, U64_MAX]``."""
    return validate_int_range(field, value, 0, U64_MAX)


def validate_i64(field: str, value: object) -> int:
    """Validate a signed 64-bit integer in ``[I64_MIN, I64_MAX]``."""
    return validate_int_range(field, value, I64_MIN, I64_MAX)


def validate_u32(field: str, value: object) -> int:
    """Validate an unsigned 32-bit integer in ``[0, U32_MAX]``."""
    return validate_int_range(field, value, 0, U32_MAX)


def validate_i16(field: str, value: object) -> int:
    """Validate a signed 16-bit integer in ``[I16_MIN, I16_MAX]``."""
    return validate_int_range(field, value, I16_MIN, I16_MAX)


def validate_sample_rate(rate_hz: float) -> float:
    """Validate sample rate in ``[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]``."""
    rate = _to_finite_float_or_raise(rate_hz, as_output=False, field="sample_rate_hz")
    if rate == 0.0:
        raise MixerError.zero_division("sample_rate_hz")
    if not (MIN_SAMPLE_RATE_HZ <= rate <= MAX_SAMPLE_RATE_HZ):
        raise MixerError.out_of_range(
            "sample_rate_hz",
            f"{rate} not in [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]",
        )
    return rate


def validate_channels(channels: int) -> int:
    """Validate channel count in ``1..=MAX_CHANNELS``."""
    if isinstance(channels, bool) or not isinstance(channels, int):
        raise MixerError.out_of_range("channels", "channels must be an integer")
    if channels < 0:
        raise MixerError.out_of_range("channels", f"{channels} must be >= 0")
    if channels == 0:
        raise MixerError.zero_dimension("channels")
    if channels > USIZE_MAX:
        raise MixerError.checked_overflow("channels")
    if channels > MAX_CHANNELS:
        raise MixerError.limit_exceeded("MAX_CHANNELS", channels, MAX_CHANNELS)
    return channels


def validate_frames(frames: int) -> int:
    """Validate frame count in ``1..=MAX_BLOCK_FRAMES``."""
    if isinstance(frames, bool) or not isinstance(frames, int):
        raise MixerError.out_of_range("frames", "frames must be an integer")
    if frames < 0:
        raise MixerError.out_of_range("frames", f"{frames} must be >= 0")
    if frames == 0:
        raise MixerError.zero_dimension("frames")
    if frames > USIZE_MAX:
        raise MixerError.checked_overflow("frames")
    if frames > MAX_BLOCK_FRAMES:
        raise MixerError.limit_exceeded("MAX_BLOCK_FRAMES", frames, MAX_BLOCK_FRAMES)
    return frames


def checked_sample_count(channels: int, frames: int) -> int:
    """Checked ``channels * frames`` sample count calculation."""
    ch = validate_channels(channels)
    fr = validate_frames(frames)
    total = ch * fr
    if total > USIZE_MAX:
        raise MixerError.checked_overflow("channels * frames")
    return total


def validate_gain_linear(gain: float) -> float:
    """Validate linear gain in ``[MIN_GAIN_LINEAR, MAX_GAIN_LINEAR]`` (**CWE-20**)."""
    g = _to_finite_float_or_raise(gain, as_output=False, field="gain_linear")
    if not (MIN_GAIN_LINEAR <= g <= MAX_GAIN_LINEAR):
        raise MixerError.out_of_range(
            "gain_linear", f"{g} not in [{MIN_GAIN_LINEAR}, {MAX_GAIN_LINEAR}]"
        )
    return flush_denormal_unchecked(g)


def validate_gain_db(db: float) -> float:
    """Validate gain in dBFS within ``[MIN_GAIN_DB, MAX_GAIN_DB]`` (**CWE-20**)."""
    d = _to_finite_float_or_raise(db, as_output=False, field="gain_db")
    if not (MIN_GAIN_DB <= d <= MAX_GAIN_DB):
        raise MixerError.out_of_range(
            "gain_db", f"{d} not in [{MIN_GAIN_DB}, {MAX_GAIN_DB}]"
        )
    return flush_denormal_unchecked(d)


def db_to_linear(db: float) -> float:
    """Convert dBFS in ``[MIN_GAIN_DB, MAX_GAIN_DB]`` to linear amplitude."""
    d = validate_gain_db(db)
    try:
        lin = math.pow(10.0, d / 20.0)
    except OverflowError as exc:
        raise MixerError.non_finite_output() from exc
    if not math.isfinite(lin):
        raise MixerError.non_finite_output()
    return flush_denormal_unchecked(lin)


def linear_to_db(gain: float) -> float:
    """Convert linear amplitude in ``(0.0, MAX_GAIN_LINEAR]`` to dBFS."""
    g = validate_gain_linear(gain)
    if g == 0.0:
        raise MixerError.zero_division("gain_linear")
    db = 20.0 * math.log10(g)
    if not math.isfinite(db):
        raise MixerError.non_finite_output()
    return flush_denormal_unchecked(db)


def validate_pan(pan: float) -> float:
    """Validate stereo/multichannel pan in ``[-1.0, 1.0]`` (**CWE-20**)."""
    p = validate_finite("pan", pan)
    if not (-1.0 <= p <= 1.0):
        raise MixerError.out_of_range("pan", f"{p} not in [-1.0, 1.0]")
    return p


def _round_to_f32(x: float) -> float:
    """Round a finite float clamped to ``[-F32_MAX, F32_MAX]`` to IEEE-754 float32."""
    return float(struct.unpack("!f", struct.pack("!f", x))[0])


def f64_to_f32_audio(sample: float) -> float:
    """Safely narrow an ``f64`` normalized sample to ``f32`` in ``[-1.0, 1.0]``."""
    fx = _to_finite_float_or_raise(sample, as_output=False, field="sample")
    clamped = min(max(flush_denormal_unchecked(fx), -1.0), 1.0)
    return flush_denormal_f32_unchecked(_round_to_f32(clamped))


def f64_to_f32_finite(sample: float) -> float:
    """Safely narrow a finite ``f64`` to finite ``f32`` in ``[-F32_MAX, F32_MAX]``."""
    fx = _to_finite_float_or_raise(sample, as_output=False, field="sample")
    clamped = min(max(flush_denormal_unchecked(fx), -F32_MAX), F32_MAX)
    return flush_denormal_f32_unchecked(_round_to_f32(clamped))


def f64_to_i16_pcm(sample: float) -> int:
    """Safely narrow a normalized ``f64`` sample in ``[-1.0, 1.0]`` to ``i16`` PCM."""
    fx = _to_finite_float_or_raise(sample, as_output=False, field="sample")
    clamped = min(max(flush_denormal_unchecked(fx), -1.0), 1.0)
    if clamped >= 0.0:
        scaled = int(min(max(math.floor(clamped * 32_767.0 + 0.5), 0.0), 32_767.0))
    else:
        scaled = int(min(max(math.ceil(clamped * 32_768.0 - 0.5), -32_768.0), 0.0))
    return validate_i16("pcm_i16", scaled)
