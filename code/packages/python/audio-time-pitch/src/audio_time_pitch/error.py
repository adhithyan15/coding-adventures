"""Security bounds, checked arithmetic, FTZ canonicalization, work budget,
and fail-closed error taxonomy for ``audio_time_pitch`` (``AUD02``).

Hardened against:
- **CWE-20**: Booleans masquerading as numbers, ``NaN``, ``+/-Inf``, subnormals,
  ``-0.0``, out-of-range ratios/semitones/rates, and excessive amplitudes.
- **CWE-190 / CWE-789**: Checked output-frame and interleaved-length arithmetic
  before any buffer allocation.
- **CWE-369**: Zero ``sample_rate_hz``, ``time_ratio``, ``frame_size``, or
  ``channels`` fail closed with ``ZeroDivision`` / ``ZeroDimension``.
- **CWE-400 / CWE-407**: Bounded ``MAX_INPUT_FRAMES``, ``MAX_OUTPUT_FRAMES``,
  ``MAX_FRAME_SIZE``, ``MAX_SEARCH_WINDOW``, ``MAX_CHANNELS``,
  ``MAX_BUFFERED_INPUT_FRAMES``, and shared per-call ``WorkBudget``.
- **CWE-674**: Zero recursion across all modules.
"""

from __future__ import annotations

import math
import sys
from collections.abc import Sequence

MIN_CHANNELS: int = 1
MAX_CHANNELS: int = 16
MIN_SAMPLE_RATE_HZ: float = 8_000.0
MAX_SAMPLE_RATE_HZ: float = 384_000.0
MIN_TIME_RATIO: float = 0.25
MAX_TIME_RATIO: float = 4.0
MIN_PITCH_SEMITONES: float = -24.0
MAX_PITCH_SEMITONES: float = 24.0
MIN_FRAME_SIZE: int = 64
MAX_FRAME_SIZE: int = 8_192
MAX_SEARCH_WINDOW: int = 1_024
MAX_BEAT_ANCHORS: int = 4_096
MAX_INPUT_FRAMES: int = 1_048_576
MAX_OUTPUT_FRAMES: int = 4_194_304
MAX_BUFFERED_INPUT_FRAMES: int = (
    MAX_INPUT_FRAMES + MAX_FRAME_SIZE + MAX_SEARCH_WINDOW
)
MAX_WORK_BUDGET: int = 268_435_456
MAX_SAMPLE_AMPLITUDE: float = 1.0e6
SUBNORMAL_THRESHOLD: float = 1.0e-30
COLA_NORM_FLOOR: float = 1.0e-3
MIN_TRANSIENT_THRESHOLD: float = 1.0
MAX_TRANSIENT_THRESHOLD: float = 20.0
MAX_PV_STRETCH: float = 16.0
U64_MAX: int = 0xFFFF_FFFF_FFFF_FFFF

_IEEE_SUBNORMAL_MIN: float = sys.float_info.min


class TimePitchError(ValueError):
    """Fail-closed error taxonomy for ``audio_time_pitch`` (``AUD02``)."""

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
    def non_finite_input(cls, field: str) -> TimePitchError:
        """Create a ``NonFiniteInput`` error (**CWE-20**)."""
        return cls(
            "NonFiniteInput",
            f"non-finite input (NaN/Inf) for '{field}'",
            field=field,
        )

    @classmethod
    def subnormal_input(cls, field: str) -> TimePitchError:
        """Create a ``SubnormalInput`` error (**CWE-20**)."""
        return cls(
            "SubnormalInput",
            f"subnormal input rejected for '{field}'",
            field=field,
        )

    @classmethod
    def out_of_range(cls, field: str, detail: str) -> TimePitchError:
        """Create an ``OutOfRange`` error (**CWE-20**)."""
        return cls(
            "OutOfRange",
            f"parameter '{field}' out of range: {detail}",
            field=field,
            detail=detail,
        )

    @classmethod
    def zero_division(cls, field: str) -> TimePitchError:
        """Create a ``ZeroDivision`` error (**CWE-369**)."""
        return cls(
            "ZeroDivision",
            f"zero divisor rejected for '{field}'",
            field=field,
        )

    @classmethod
    def zero_dimension(cls, field: str) -> TimePitchError:
        """Create a ``ZeroDimension`` error (**CWE-20 / CWE-369**)."""
        return cls(
            "ZeroDimension",
            f"zero dimension rejected for '{field}'",
            field=field,
        )

    @classmethod
    def invalid_parameter(cls, field: str, detail: str) -> TimePitchError:
        """Create an ``InvalidParameter`` error."""
        return cls(
            "InvalidParameter",
            f"invalid parameter '{field}': {detail}",
            field=field,
            detail=detail,
        )

    @classmethod
    def limit_exceeded(
        cls, limit: str, actual: int, max_value: int
    ) -> TimePitchError:
        """Create a ``LimitExceeded`` error (**CWE-400 / CWE-407**)."""
        return cls(
            "LimitExceeded",
            f"limit '{limit}' exceeded: {actual} > {max_value}",
            limit=limit,
            actual=actual,
            max_value=max_value,
        )

    @classmethod
    def checked_overflow(cls, field: str) -> TimePitchError:
        """Create a ``CheckedOverflow`` error (**CWE-190 / CWE-681**)."""
        return cls(
            "CheckedOverflow",
            f"checked arithmetic overflow computing '{field}'",
            field=field,
        )

    @classmethod
    def shape_mismatch(cls, detail: str) -> TimePitchError:
        """Create a ``ShapeMismatch`` error."""
        return cls(
            "ShapeMismatch",
            f"audio buffer shape mismatch: {detail}",
            detail=detail,
        )

    @classmethod
    def non_finite_output(cls) -> TimePitchError:
        """Create a ``NonFiniteOutput`` error."""
        return cls("NonFiniteOutput", "DSP output became non-finite")

    @classmethod
    def dsp_backend_error(cls, msg: str) -> TimePitchError:
        """Create a ``DspBackendError`` error."""
        return cls("DspBackendError", f"DSP backend error: {msg}", detail=msg)

    @classmethod
    def pcm_export_error(cls, msg: str) -> TimePitchError:
        """Create a ``PcmExportError`` error."""
        return cls("PcmExportError", f"PCM WAV export failed: {msg}", detail=msg)


class WorkBudget:
    """Single shared per-call work budget charged at every loop level."""

    __slots__ = ("_remaining", "_limit")

    def __init__(self, limit: int = MAX_WORK_BUDGET) -> None:
        if isinstance(limit, bool) or not isinstance(limit, int) or limit < 0:
            raise TimePitchError.invalid_parameter(
                "limit", "work budget limit must be a non-negative integer"
            )
        self._remaining = limit
        self._limit = limit

    def remaining(self) -> int:
        """Remaining work units before exhaustion."""
        return self._remaining

    def limit(self) -> int:
        """Configured maximum work units."""
        return self._limit

    def charge(self, cost: int) -> None:
        """Charge ``cost`` work units directly; never roll back on error."""
        c = validate_int_no_bool("cost", cost)
        if c < 0:
            raise TimePitchError.out_of_range(
                "cost", "work budget cost must be >= 0"
            )
        if c > self._remaining:
            used = max(0, self._limit - self._remaining)
            self._remaining = 0
            raise TimePitchError.limit_exceeded(
                "MAX_WORK_BUDGET", used + c, self._limit
            )
        self._remaining -= c


def _to_float_reject_bool(field: str, value: object) -> float:
    if isinstance(value, bool) or not isinstance(value, int | float):
        raise TimePitchError.non_finite_input(field)
    try:
        fx = float(value)
    except OverflowError as exc:
        raise TimePitchError.non_finite_input(field) from exc
    if not math.isfinite(fx):
        raise TimePitchError.non_finite_input(field)
    return fx


def validate_int_no_bool(field: str, value: object) -> int:
    """Validate an exact integer rejecting ``bool``."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise TimePitchError.invalid_parameter(
            field, f"must be an integer, got {type(value).__name__}"
        )
    return value


def validate_finite_non_subnormal(field: str, value: object) -> float:
    """Reject ``bool``, ``NaN``, ``+/-Inf``, and IEEE 754 subnormals."""
    fx = _to_float_reject_bool(field, value)
    if fx != 0.0 and abs(fx) < _IEEE_SUBNORMAL_MIN:
        raise TimePitchError.subnormal_input(field)
    return 0.0 if fx == 0.0 else fx


def flush_denormal(x: float) -> float:
    """Flush ``-0.0`` and magnitudes ``< SUBNORMAL_THRESHOLD`` to ``+0.0``."""
    if not math.isfinite(x) or x == 0.0 or abs(x) < SUBNORMAL_THRESHOLD:
        return 0.0
    return x


def canonicalize_input_sample(x: object) -> float:
    """Validate finite audio sample <= ``MAX_SAMPLE_AMPLITUDE`` and FTZ-flush."""
    fx = _to_float_reject_bool("sample", x)
    if abs(fx) > MAX_SAMPLE_AMPLITUDE:
        raise TimePitchError.out_of_range(
            "sample", f"|{fx}| exceeds MAX_SAMPLE_AMPLITUDE ({MAX_SAMPLE_AMPLITUDE})"
        )
    return flush_denormal(fx)


def canonicalize_output_sample(x: float) -> float:
    """Validate finite output sample, clamp to ``MAX_SAMPLE_AMPLITUDE``, FTZ-flush."""
    if not math.isfinite(x):
        raise TimePitchError.non_finite_output()
    clamped = max(-MAX_SAMPLE_AMPLITUDE, min(MAX_SAMPLE_AMPLITUDE, x))
    return flush_denormal(clamped)


def validate_sample_rate(sample_rate_hz: object) -> float:
    """Validate sample rate in ``[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]``."""
    sr = validate_finite_non_subnormal("sample_rate_hz", sample_rate_hz)
    if sr == 0.0:
        raise TimePitchError.zero_division("sample_rate_hz")
    if sr < MIN_SAMPLE_RATE_HZ or sr > MAX_SAMPLE_RATE_HZ:
        raise TimePitchError.out_of_range(
            "sample_rate_hz",
            f"{sr} Hz out of [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]",
        )
    return sr


def validate_channels(channels: object) -> int:
    """Validate channel count in ``[MIN_CHANNELS, MAX_CHANNELS]``."""
    ch = validate_int_no_bool("channels", channels)
    if ch < 0:
        raise TimePitchError.out_of_range("channels", f"{ch} must be >= 1")
    if ch == 0:
        raise TimePitchError.zero_dimension("channels")
    if ch > MAX_CHANNELS:
        raise TimePitchError.limit_exceeded("MAX_CHANNELS", ch, MAX_CHANNELS)
    return ch


def validate_time_ratio(time_ratio: object) -> float:
    """Validate time-stretch ratio in ``[MIN_TIME_RATIO, MAX_TIME_RATIO]``."""
    r = validate_finite_non_subnormal("time_ratio", time_ratio)
    if r == 0.0:
        raise TimePitchError.zero_division("time_ratio")
    if r < MIN_TIME_RATIO or r > MAX_TIME_RATIO:
        raise TimePitchError.out_of_range(
            "time_ratio", f"{r} out of [{MIN_TIME_RATIO}, {MAX_TIME_RATIO}]"
        )
    return r


def validate_pitch_semitones(semitones: object) -> float:
    """Validate pitch shift in ``[MIN_PITCH_SEMITONES, MAX_PITCH_SEMITONES]``."""
    p = validate_finite_non_subnormal("pitch_semitones", semitones)
    if p < MIN_PITCH_SEMITONES or p > MAX_PITCH_SEMITONES:
        raise TimePitchError.out_of_range(
            "pitch_semitones",
            f"{p} out of [{MIN_PITCH_SEMITONES}, {MAX_PITCH_SEMITONES}]",
        )
    return p


def validate_frame_size(frame_size: object) -> int:
    """Validate power-of-two frame size in ``[MIN_FRAME_SIZE, MAX_FRAME_SIZE]``."""
    fs = validate_int_no_bool("frame_size", frame_size)
    if fs < 0:
        raise TimePitchError.out_of_range("frame_size", f"{fs} must be >= 64")
    if fs == 0:
        raise TimePitchError.zero_dimension("frame_size")
    if fs > MAX_FRAME_SIZE:
        raise TimePitchError.limit_exceeded("MAX_FRAME_SIZE", fs, MAX_FRAME_SIZE)
    if fs < MIN_FRAME_SIZE or (fs & (fs - 1)) != 0:
        raise TimePitchError.invalid_parameter(
            "frame_size", f"{fs} must be a power of two in [64, {MAX_FRAME_SIZE}]"
        )
    return fs


def validate_search_window(search_window: object) -> int:
    """Validate WSOLA half-search radius in ``0..=MAX_SEARCH_WINDOW``."""
    sw = validate_int_no_bool("search_window", search_window)
    if sw < 0:
        raise TimePitchError.out_of_range("search_window", f"{sw} must be >= 0")
    if sw > MAX_SEARCH_WINDOW:
        raise TimePitchError.limit_exceeded(
            "MAX_SEARCH_WINDOW", sw, MAX_SEARCH_WINDOW
        )
    return sw


def validate_transient_threshold(threshold: object) -> float:
    """Validate spectral-flux threshold multiplier in ``[1.0, 20.0]``."""
    t = validate_finite_non_subnormal("transient_threshold", threshold)
    if t < MIN_TRANSIENT_THRESHOLD or t > MAX_TRANSIENT_THRESHOLD:
        raise TimePitchError.out_of_range(
            "transient_threshold",
            f"{t} out of [{MIN_TRANSIENT_THRESHOLD}, {MAX_TRANSIENT_THRESHOLD}]",
        )
    return t


def validate_input_frames(frames: int) -> int:
    """Validate input frame count <= ``MAX_INPUT_FRAMES``."""
    f = validate_int_no_bool("input_frames", frames)
    if f < 0:
        raise TimePitchError.out_of_range("input_frames", f"{f} must be >= 0")
    if f > MAX_INPUT_FRAMES:
        raise TimePitchError.limit_exceeded(
            "MAX_INPUT_FRAMES", f, MAX_INPUT_FRAMES
        )
    return f


def checked_output_frames_u64(input_frames: int, ratio_milli: int) -> int:
    """Warrant exact-domain ``checked_output_frames(input_frames, ratio_milli)``."""
    f = validate_int_no_bool("input_frames", input_frames)
    rm = validate_int_no_bool("time_ratio", ratio_milli)
    if rm == 0:
        raise TimePitchError.zero_division("time_ratio")
    if rm < 250 or rm > 4_000:
        raise TimePitchError.out_of_range(
            "time_ratio", "ratio_milli out of [250, 4000]"
        )
    if f < 0:
        raise TimePitchError.out_of_range("input_frames", "must be >= 0")
    if f > MAX_INPUT_FRAMES:
        raise TimePitchError.limit_exceeded(
            "MAX_INPUT_FRAMES", f, MAX_INPUT_FRAMES
        )
    out = (f * rm + 500) // 1_000
    if out > MAX_OUTPUT_FRAMES:
        raise TimePitchError.limit_exceeded(
            "MAX_OUTPUT_FRAMES", out, MAX_OUTPUT_FRAMES
        )
    return out


def checked_scaled_frames(
    input_frames: int, ratio: float, max_ratio: float
) -> int:
    """Checked scaled output frame bound before allocation."""
    if input_frames > MAX_INPUT_FRAMES:
        raise TimePitchError.limit_exceeded(
            "MAX_INPUT_FRAMES", input_frames, MAX_INPUT_FRAMES
        )
    if not math.isfinite(ratio) or ratio <= 0.0 or ratio > max_ratio:
        raise TimePitchError.out_of_range(
            "time_ratio", f"ratio {ratio} out of (0, {max_ratio}]"
        )
    est = math.ceil(float(input_frames) * ratio) + 4
    if est > MAX_OUTPUT_FRAMES:
        raise TimePitchError.limit_exceeded(
            "MAX_OUTPUT_FRAMES", est, MAX_OUTPUT_FRAMES
        )
    return est


def checked_output_frames(input_frames: int, time_ratio: float) -> int:
    """Validate ``input_frames`` and projected output frames against limits."""
    r = validate_time_ratio(time_ratio)
    return checked_scaled_frames(input_frames, r, MAX_TIME_RATIO)


def checked_projected_output_frames(
    projected_frames: int, ratio: float, max_ratio: float
) -> int:
    """Validate projected buffered frames against ``MAX_BUFFERED_INPUT_FRAMES``."""
    if projected_frames > MAX_BUFFERED_INPUT_FRAMES:
        raise TimePitchError.limit_exceeded(
            "MAX_BUFFERED_INPUT_FRAMES",
            projected_frames,
            MAX_BUFFERED_INPUT_FRAMES,
        )
    est = math.ceil(float(projected_frames) * ratio) + 4
    if est > MAX_OUTPUT_FRAMES + MAX_FRAME_SIZE * 4:
        raise TimePitchError.limit_exceeded(
            "MAX_OUTPUT_FRAMES", est, MAX_OUTPUT_FRAMES
        )
    return est


def checked_interleaved_len(frames: int, channels: int) -> int:
    """Checked ``frames * channels`` bounded by ``U64_MAX``."""
    total = frames * channels
    if total > U64_MAX:
        raise TimePitchError.checked_overflow("interleaved_len")
    return total


def deinterleave_and_validate(
    interleaved: Sequence[float],
    channels: int,
    budget: WorkBudget,
) -> list[list[float]]:
    """Validate shape and samples, returning planar ``[ch][frame]`` lists."""
    if isinstance(interleaved, (str, bytes, bytearray)) or not isinstance(
        interleaved, Sequence
    ):
        raise TimePitchError.shape_mismatch("input must be a sequence of floats")
    total = len(interleaved)
    if total % channels != 0:
        raise TimePitchError.shape_mismatch(
            f"input length {total} is not divisible by channels ({channels})"
        )
    frames = total // channels
    if frames > MAX_INPUT_FRAMES:
        raise TimePitchError.limit_exceeded(
            "MAX_INPUT_FRAMES", frames, MAX_INPUT_FRAMES
        )
    budget.charge(total)
    planar: list[list[float]] = [[] for _ in range(channels)]
    idx = 0
    for _ in range(frames):
        for ch in range(channels):
            planar[ch].append(canonicalize_input_sample(interleaved[idx]))
            idx += 1
    return planar


def interleave_canonical_output(
    planar: Sequence[Sequence[float]],
    frames: int,
    channels: int,
    budget: WorkBudget,
) -> list[float]:
    """Interleave planar ``[ch][frame]`` buffers with canonical output check."""
    total = checked_interleaved_len(frames, channels)
    budget.charge(total)
    out: list[float] = [0.0] * total
    idx = 0
    for f in range(frames):
        for ch in range(channels):
            out[idx] = canonicalize_output_sample(planar[ch][f])
            idx += 1
    return out


# ---- Warrant integer-domain wrappers matching audio-time-pitch.warrant ------


def validate_sample_rate_int(rate_hz: int) -> int:
    """Warrant exact-domain integer sample rate validator."""
    r = validate_int_no_bool("rate_hz", rate_hz)
    if r == 0:
        raise TimePitchError.zero_division("sample_rate_hz")
    if r < 8_000 or r > 384_000:
        raise TimePitchError.out_of_range(
            "sample_rate_hz", f"{r} out of [8000, 384000]"
        )
    return r


def validate_time_ratio_milli(ratio_milli: int) -> int:
    """Warrant exact-domain milli-ratio validator (``[250, 4000]``)."""
    rm = validate_int_no_bool("ratio_milli", ratio_milli)
    if rm == 0:
        raise TimePitchError.zero_division("time_ratio")
    if rm < 250 or rm > 4_000:
        raise TimePitchError.out_of_range("time_ratio", f"{rm} out of [250, 4000]")
    return rm


def validate_pitch_milli(semitones_milli: int) -> int:
    """Warrant exact-domain milli-semitone validator (``[-24000, 24000]``)."""
    pm = validate_int_no_bool("semitones_milli", semitones_milli)
    if pm < -24_000 or pm > 24_000:
        raise TimePitchError.out_of_range(
            "pitch_semitones", f"{pm} out of [-24000, 24000]"
        )
    return pm


def charge_work_budget(remaining: int, cost: int) -> int:
    """Warrant pure ``charge_work_budget(remaining, cost)`` helper."""
    rem = validate_int_no_bool("remaining", remaining)
    c = validate_int_no_bool("cost", cost)
    if rem < 0 or c < 0:
        raise TimePitchError.out_of_range("work_budget", "must be non-negative")
    if c > rem:
        raise TimePitchError.limit_exceeded("MAX_WORK_BUDGET", c, rem)
    return rem - c


def clamp_sample_micro(sample_micro: int) -> int:
    """Warrant pure ``clamp_sample_micro`` in ``[-1_000_000, 1_000_000]``."""
    s = validate_int_no_bool("sample_micro", sample_micro)
    if s > 1_000_000:
        return 1_000_000
    if s < -1_000_000:
        return -1_000_000
    return s


def flush_subnormal_abs(abs_scaled: int, threshold: int) -> int:
    """Warrant pure ``flush_subnormal_abs(abs_scaled, threshold)`` helper."""
    a = validate_int_no_bool("abs_scaled", abs_scaled)
    t = validate_int_no_bool("threshold", threshold)
    if a < 0 or t < 0:
        raise TimePitchError.out_of_range("abs_scaled", "must be non-negative")
    return 0 if a < t else a
