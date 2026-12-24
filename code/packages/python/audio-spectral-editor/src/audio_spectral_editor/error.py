"""Security bounds, numeric hygiene, shared ``WorkBudget``, Jury pole
verification, atomic rollback helpers, and fail-closed error taxonomy for
``audio_spectral_editor`` (``AUD04``).

Every public constructor, spectral editor, finder, and loudness routine
enforces upfront caps and checked domain validation against:

- **CWE-20**: Non-finite floats (``NaN``, ``+/-Inf``), booleans passed where
  numbers are expected, out-of-range parameters, excessive sample magnitudes
  (``|x| > MAX_SAMPLE_AMPLITUDE``), ``-0.0``, and subnormals
  (``|x| < SUBNORMAL_THRESHOLD``).
- **CWE-369**: Zero sample rate, zero dimensions, zero divisors, tiny OLA
  weights (``ola_norm <= COLA_NORM_FLOOR``), and zero-energy correlation
  denominators (``denom <= SUBNORMAL_THRESHOLD``).
- **CWE-400 / CWE-407**: Strict caps on channels (``16``), input frames
  (``1_048_576``), output frames (``4_194_304``), spectral masks (``256``),
  feather radii (``64`` bins / ``32`` frames), spot-heal radius (``16``),
  FFT size (``8_192``), finder regions (``65_536``), and per-call
  ``WorkBudget`` (``268_435_456``).
- **CWE-674 / CWE-835**: Zero recursion and strictly bounded loops.
"""

from __future__ import annotations

import math
from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass

MIN_CHANNELS: int = 1
MAX_CHANNELS: int = 16
MIN_SAMPLE_RATE_HZ: float = 8_000.0
MAX_SAMPLE_RATE_HZ: float = 384_000.0
MAX_INPUT_FRAMES: int = 1_048_576
MAX_OUTPUT_FRAMES: int = 4_194_304
MAX_MASKS: int = 256
MAX_FEATHER_BINS: int = 64
MAX_FEATHER_FRAMES: int = 32
MAX_SPOT_RADIUS: int = 16
MIN_GAIN_DB: float = -96.0
MAX_GAIN_DB: float = 24.0
MIN_CLIP_THRESHOLD: float = 0.1
MAX_CLIP_THRESHOLD: float = 1.0
MIN_FFT_SIZE: int = 64
MAX_FFT_SIZE: int = 8_192
COLA_NORM_FLOOR: float = 1.0e-3
MAX_SAMPLE_AMPLITUDE: float = 1.0e6
SUBNORMAL_THRESHOLD: float = 1.0e-30
MAX_WORK_BUDGET: int = 268_435_456
MIN_DB_THRESHOLD: float = -120.0
MAX_DB_THRESHOLD: float = 24.0
MAX_MIN_DURATION_MS: float = 600_000.0
MAX_CROSSFADE_MS: float = 5_000.0
MIN_LUFS: float = -70.0
MAX_LUFS: float = 0.0
MIN_TRUE_PEAK_DBTP: float = -48.0
MAX_TRUE_PEAK_DBTP: float = 0.0
MAX_FINDER_REGIONS: int = 65_536


class SpectralEditorError(ValueError):
    """Fail-closed error taxonomy for ``audio_spectral_editor`` (``AUD04``)."""

    def __init__(
        self,
        kind: str,
        message: str,
        *,
        field: str | None = None,
        reason: str | None = None,
        detail: str | None = None,
        limit: str | None = None,
        actual: int | None = None,
        max_value: int | None = None,
        context: str | None = None,
    ) -> None:
        super().__init__(message)
        self.kind = kind
        self.field = field
        self.reason = reason
        self.detail = detail
        self.limit = limit
        self.actual = actual
        self.max = max_value
        self.context = context

    @classmethod
    def non_finite_input(cls, field: str) -> SpectralEditorError:
        """Create a ``NonFiniteInput`` error (**CWE-20**)."""
        return cls(
            "NonFiniteInput",
            f"non-finite input in field '{field}'",
            field=field,
        )

    @classmethod
    def invalid_parameter(cls, field: str, reason: str) -> SpectralEditorError:
        """Create an ``InvalidParameter`` error (**CWE-20**)."""
        return cls(
            "InvalidParameter",
            f"invalid parameter '{field}': {reason}",
            field=field,
            reason=reason,
        )

    @classmethod
    def zero_division(cls, field: str) -> SpectralEditorError:
        """Create a ``ZeroDivision`` error (**CWE-369**)."""
        return cls(
            "ZeroDivision",
            f"zero divisor in field '{field}'",
            field=field,
        )

    @classmethod
    def zero_dimension(cls, field: str) -> SpectralEditorError:
        """Create a ``ZeroDimension`` error (**CWE-20 / CWE-369**)."""
        return cls(
            "ZeroDimension",
            f"zero dimension in field '{field}'",
            field=field,
        )

    @classmethod
    def limit_exceeded(
        cls, limit: str, actual: int, max_value: int
    ) -> SpectralEditorError:
        """Create a ``LimitExceeded`` error (**CWE-400 / CWE-407**)."""
        return cls(
            "LimitExceeded",
            f"limit '{limit}' exceeded: {actual} > {max_value}",
            limit=limit,
            actual=actual,
            max_value=max_value,
        )

    @classmethod
    def arithmetic_overflow(cls, context: str) -> SpectralEditorError:
        """Create an ``ArithmeticOverflow`` error (**CWE-190 / CWE-191**)."""
        return cls(
            "ArithmeticOverflow",
            f"arithmetic overflow during {context}",
            context=context,
        )

    @classmethod
    def shape_mismatch(cls, detail: str) -> SpectralEditorError:
        """Create a ``ShapeMismatch`` error (**CWE-20**)."""
        return cls(
            "ShapeMismatch",
            f"audio buffer shape mismatch: {detail}",
            detail=detail,
        )

    @classmethod
    def unstable_filter(cls, detail: str) -> SpectralEditorError:
        """Create an ``UnstableFilter`` error (**CWE-20**)."""
        return cls(
            "UnstableFilter",
            f"filter failed pole stability check: {detail}",
            detail=detail,
        )

    @classmethod
    def insufficient_signal(cls, detail: str) -> SpectralEditorError:
        """Create an ``InsufficientSignal`` error."""
        return cls(
            "InsufficientSignal",
            f"insufficient signal for operation: {detail}",
            detail=detail,
        )

    @classmethod
    def non_finite_output(cls) -> SpectralEditorError:
        """Create a ``NonFiniteOutput`` error (**CWE-20**)."""
        return cls("NonFiniteOutput", "DSP computation produced non-finite output")


class WorkBudget:
    """Shared per-call computational work budget (**CWE-400 / CWE-407**).

    Charged **upfront** on ``channels * frames`` and on every outer and inner
    loop so adversarial inputs fail closed deterministically. Exhaustion
    zeroes ``remaining`` before raising ``LimitExceeded`` and never rolls back
    spent work.
    """

    __slots__ = ("_remaining", "_limit")

    def __init__(self, limit: int = MAX_WORK_BUDGET) -> None:
        if isinstance(limit, bool) or not isinstance(limit, int) or limit < 0:
            raise SpectralEditorError.invalid_parameter(
                "limit", "work budget limit must be a non-negative integer"
            )
        self._remaining = limit
        self._limit = limit

    def remaining(self) -> int:
        """Remaining work units before hitting ``limit``."""
        return self._remaining

    def limit(self) -> int:
        """Configured maximum work budget."""
        return self._limit

    def charge(self, units: int) -> None:
        """Charge ``units`` directly; zero remaining and raise on exhaustion."""
        u = validate_int_no_bool("units", units)
        if u < 0:
            raise SpectralEditorError.invalid_parameter(
                "units", "work budget units must be >= 0"
            )
        if u > self._remaining:
            used = max(0, self._limit - self._remaining)
            self._remaining = 0
            raise SpectralEditorError.limit_exceeded(
                "MAX_WORK_BUDGET", used + u, self._limit
            )
        self._remaining -= u


def _to_float_reject_bool(field: str, value: object) -> float:
    if isinstance(value, bool) or not isinstance(value, int | float):
        raise SpectralEditorError.non_finite_input(field)
    try:
        fx = float(value)
    except OverflowError as exc:
        raise SpectralEditorError.non_finite_input(field) from exc
    if not math.isfinite(fx):
        raise SpectralEditorError.non_finite_input(field)
    return fx


def validate_int_no_bool(field: str, value: object) -> int:
    """Validate an integer while rejecting ``bool``."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise SpectralEditorError.invalid_parameter(
            field, f"must be an integer, got {type(value).__name__}"
        )
    return value


def flush_denormal_unchecked(x: object) -> float:
    """Flush ``-0.0`` and magnitudes ``< SUBNORMAL_THRESHOLD`` to ``+0.0``."""
    if isinstance(x, bool) or not isinstance(x, int | float):
        raise SpectralEditorError.non_finite_input("x")
    try:
        fx = float(x)
    except OverflowError:
        return 0.0
    if not math.isfinite(fx) or fx == 0.0 or abs(fx) < SUBNORMAL_THRESHOLD:
        return 0.0
    return fx


def canonicalize_scalar(field: str, value: object) -> float:
    """Validate a finite scalar and canonicalize ``-0.0`` / subnormals to ``+0.0``."""
    fx = _to_float_reject_bool(field, value)
    return flush_denormal_unchecked(fx)


def canonicalize_sample(field: str, value: object) -> float:
    """Validate finite sample within ``MAX_SAMPLE_AMPLITUDE`` and FTZ-flush."""
    fx = _to_float_reject_bool(field, value)
    if abs(fx) > MAX_SAMPLE_AMPLITUDE:
        raise SpectralEditorError.invalid_parameter(
            field,
            f"sample magnitude {abs(fx)} exceeds MAX_SAMPLE_AMPLITUDE "
            f"({MAX_SAMPLE_AMPLITUDE})",
        )
    return flush_denormal_unchecked(fx)


def validate_finite_range(
    field: str, value: object, lo: float, hi: float
) -> float:
    """Validate a finite scalar within inclusive ``[lo, hi]``."""
    clean = canonicalize_scalar(field, value)
    if clean < lo or clean > hi:
        raise SpectralEditorError.invalid_parameter(
            field, f"{field} ({clean}) must be in [{lo}, {hi}]"
        )
    return clean


def validate_positive_nonzero(
    field: str, value: object, lo: float, hi: float
) -> float:
    """Validate finite scalar in ``[lo, hi]``, rejecting ``0.0`` as ``ZeroDivision``."""
    clean = canonicalize_scalar(field, value)
    if clean == 0.0:
        raise SpectralEditorError.zero_division(field)
    if clean < lo or clean > hi:
        raise SpectralEditorError.invalid_parameter(
            field, f"{field} ({clean}) must be in [{lo}, {hi}]"
        )
    return clean


def validate_sample_rate(sample_rate_hz: object) -> float:
    """Validate sample rate in ``[8_000.0, 384_000.0]`` Hz."""
    return validate_positive_nonzero(
        "sample_rate_hz",
        sample_rate_hz,
        MIN_SAMPLE_RATE_HZ,
        MAX_SAMPLE_RATE_HZ,
    )


def validate_channels(channels: object) -> int:
    """Validate channel count in ``1..=MAX_CHANNELS`` (``16``)."""
    ch = validate_int_no_bool("channels", channels)
    if ch < 0:
        raise SpectralEditorError.invalid_parameter("channels", "must be >= 1")
    if ch == 0:
        raise SpectralEditorError.zero_dimension("channels")
    if ch > MAX_CHANNELS:
        raise SpectralEditorError.limit_exceeded("MAX_CHANNELS", ch, MAX_CHANNELS)
    return ch


def validate_sequence_bounds(
    samples: object,
    field: str,
    *,
    max_len: int = MAX_INPUT_FRAMES,
    limit_name: str = "MAX_INPUT_FRAMES",
) -> Sequence[object]:
    """Validate sequence type (rejecting strings/bytes/views) and length upfront."""
    if isinstance(samples, (str, bytes, bytearray, memoryview)) or not isinstance(
        samples, Sequence
    ):
        raise SpectralEditorError.shape_mismatch(
            f"{field} must be a sequence"
        )
    if len(samples) > max_len:
        raise SpectralEditorError.limit_exceeded(limit_name, len(samples), max_len)
    return samples


def validate_mutable_sequence_bounds(
    samples: object, field: str
) -> MutableSequence[float]:
    """Validate ``MutableSequence`` type and ``len <= MAX_INPUT_FRAMES`` upfront."""
    if isinstance(samples, (str, bytes, bytearray, memoryview)) or not isinstance(
        samples, MutableSequence
    ):
        raise SpectralEditorError.shape_mismatch(
            f"{field} must be a mutable sequence of floats"
        )
    if len(samples) > MAX_INPUT_FRAMES:
        raise SpectralEditorError.limit_exceeded(
            "MAX_INPUT_FRAMES", len(samples), MAX_INPUT_FRAMES
        )
    return samples


def write_back_inplace(
    samples: MutableSequence[float], staged: Sequence[float]
) -> None:
    """Atomically write ``staged`` into ``samples``, restoring on assignment error."""
    n = len(staged)
    backup = [samples[i] for i in range(n)]
    written = 0
    try:
        for i in range(n):
            samples[i] = staged[i]
            written = i + 1
    except (TypeError, ValueError) as exc:
        for j in range(written):
            samples[j] = backup[j]
        raise SpectralEditorError.shape_mismatch(
            "target sequence does not support float item assignment"
        ) from exc


def write_back_block_inplace(
    channels: Sequence[MutableSequence[float]], staged: Sequence[Sequence[float]]
) -> None:
    """Atomically write multi-channel ``staged``, restoring all channels on error."""
    backups = [
        [ch[i] for i in range(len(staged[idx]))]
        for idx, ch in enumerate(channels)
    ]
    completed_channels = 0
    current_written = 0
    try:
        for idx, (dst, src) in enumerate(zip(channels, staged, strict=True)):
            current_written = 0
            for i, val in enumerate(src):
                dst[i] = val
                current_written = i + 1
            completed_channels = idx + 1
    except (TypeError, ValueError) as exc:
        for j in range(current_written):
            channels[completed_channels][j] = backups[completed_channels][j]
        for prev_idx in range(completed_channels):
            dst = channels[prev_idx]
            prev_backup = backups[prev_idx]
            for j, val in enumerate(prev_backup):
                dst[j] = val
        raise SpectralEditorError.shape_mismatch(
            "target sequence does not support float item assignment"
        ) from exc


def validate_budget_arg(budget: object) -> WorkBudget:
    """Validate that an explicit ``budget`` argument is a ``WorkBudget`` instance."""
    if not isinstance(budget, WorkBudget):
        raise SpectralEditorError.invalid_parameter(
            "budget", "must be a WorkBudget instance"
        )
    return budget


def validate_mono_samples_with_budget(
    samples: object, field: str, budget: WorkBudget
) -> list[float]:
    """Validate mono sequence bounds, finiteness, amplitude, and charge budget."""
    validate_budget_arg(budget)
    seq = validate_sequence_bounds(samples, field)
    frames = len(seq)
    if frames == 0:
        raise SpectralEditorError.zero_dimension(field)
    budget.charge(frames)
    clean: list[float] = [0.0] * frames
    for i, s in enumerate(seq):
        clean[i] = canonicalize_sample(field, s)
    return clean


def validate_audio_block_with_budget(
    channels: object,
    min_channels: int,
    max_channels: int,
    budget: WorkBudget,
) -> tuple[list[list[float]], int]:
    """Validate multi-channel sequence block and charge ``channels * frames``."""
    validate_budget_arg(budget)
    if isinstance(channels, (str, bytes, bytearray, memoryview)) or not isinstance(
        channels, Sequence
    ):
        raise SpectralEditorError.shape_mismatch("channels must be a sequence")
    n_ch = len(channels)
    if n_ch == 0:
        raise SpectralEditorError.zero_dimension("channels")
    if n_ch < min_channels:
        raise SpectralEditorError.invalid_parameter(
            "channels", f"expected at least {min_channels} channel(s), got {n_ch}"
        )
    if n_ch > max_channels:
        raise SpectralEditorError.limit_exceeded("MAX_CHANNELS", n_ch, max_channels)

    validated_seqs: list[Sequence[object]] = []
    for idx, ch in enumerate(channels):
        validated_seqs.append(validate_sequence_bounds(ch, f"channels[{idx}]"))

    frames = len(validated_seqs[0])
    if frames == 0:
        raise SpectralEditorError.zero_dimension("frames")
    for idx, ch_seq in enumerate(validated_seqs[1:], start=1):
        if len(ch_seq) != frames:
            raise SpectralEditorError.shape_mismatch(
                f"channel {idx} length {len(ch_seq)} != channel 0 length {frames}"
            )

    budget.charge(n_ch * frames)
    clean_block: list[list[float]] = []
    for ch_seq in validated_seqs:
        clean_ch = [canonicalize_sample("sample", s) for s in ch_seq]
        clean_block.append(clean_ch)
    return clean_block, frames


def validate_mutable_audio_block_with_budget(
    channels: object,
    min_channels: int,
    max_channels: int,
    budget: WorkBudget,
) -> tuple[list[list[float]], int]:
    """Validate mutable multi-channel block upfront and charge ``channels * frames``."""
    validate_budget_arg(budget)
    if isinstance(channels, (str, bytes, bytearray, memoryview)) or not isinstance(
        channels, Sequence
    ):
        raise SpectralEditorError.shape_mismatch("channels must be a sequence")
    n_ch = len(channels)
    if n_ch == 0:
        raise SpectralEditorError.zero_dimension("channels")
    if n_ch < min_channels:
        raise SpectralEditorError.invalid_parameter(
            "channels", f"expected at least {min_channels} channel(s), got {n_ch}"
        )
    if n_ch > max_channels:
        raise SpectralEditorError.limit_exceeded("MAX_CHANNELS", n_ch, max_channels)

    validated_seqs: list[MutableSequence[float]] = []
    for idx, ch in enumerate(channels):
        validated_seqs.append(validate_mutable_sequence_bounds(ch, f"channels[{idx}]"))

    frames = len(validated_seqs[0])
    if frames == 0:
        raise SpectralEditorError.zero_dimension("frames")
    for idx, ch_seq in enumerate(validated_seqs[1:], start=1):
        if len(ch_seq) != frames:
            raise SpectralEditorError.shape_mismatch(
                f"channel {idx} length {len(ch_seq)} != channel 0 length {frames}"
            )

    budget.charge(n_ch * frames)
    clean_block: list[list[float]] = []
    for ch_seq in validated_seqs:
        clean_ch = [canonicalize_sample("sample", s) for s in ch_seq]
        clean_block.append(clean_ch)
    return clean_block, frames


def finish_output_sample(x: float) -> float:
    """Verify finiteness, clamp within ``+/-MAX_SAMPLE_AMPLITUDE``, and FTZ-flush."""
    if not math.isfinite(x):
        raise SpectralEditorError.non_finite_output()
    clamped = max(-MAX_SAMPLE_AMPLITUDE, min(MAX_SAMPLE_AMPLITUDE, x))
    return flush_denormal_unchecked(clamped)


def db_to_linear(db: float) -> float:
    """Convert decibels to linear amplitude (``10 ** (db / 20)``)."""
    return 10.0 ** (db / 20.0)


def neumaier_add(total: float, comp: float, x: float) -> tuple[float, float]:
    """Perform one Neumaier compensated summation step."""
    t = total + x
    if abs(total) >= abs(x):
        comp += (total - t) + x
    else:
        comp += (x - t) + total
    return t, comp


@dataclass(frozen=True, slots=True)
class BiquadCoeffs:
    """Normalized DFII-T 2nd-order biquad coefficients (``a0 = 1.0``)."""

    b0: float
    b1: float
    b2: float
    a1: float
    a2: float
    max_pole_radius: float

    def __post_init__(self) -> None:
        b0 = canonicalize_scalar("b0", self.b0)
        b1 = canonicalize_scalar("b1", self.b1)
        b2 = canonicalize_scalar("b2", self.b2)
        a1 = canonicalize_scalar("a1", self.a1)
        a2 = canonicalize_scalar("a2", self.a2)
        mpr = _to_float_reject_bool("max_pole_radius", self.max_pole_radius)
        actual_r = verify_biquad_poles(a1, a2)
        if mpr < 0.0 or mpr >= 1.0:
            raise SpectralEditorError.unstable_filter(
                f"pole radius {mpr} out of [0.0, 1.0)"
            )
        object.__setattr__(self, "b0", b0)
        object.__setattr__(self, "b1", b1)
        object.__setattr__(self, "b2", b2)
        object.__setattr__(self, "a1", a1)
        object.__setattr__(self, "a2", a2)
        object.__setattr__(self, "max_pole_radius", max(actual_r, mpr))


class BiquadState:
    """Per-channel DFII-T biquad delay memory."""

    __slots__ = ("z1", "z2")

    def __init__(self) -> None:
        self.z1: float = 0.0
        self.z2: float = 0.0

    def reset(self) -> None:
        """Reset delay memory to zero."""
        self.z1 = 0.0
        self.z2 = 0.0

    def clone(self) -> BiquadState:
        """Return a copy of the delay state."""
        st = BiquadState()
        st.z1 = self.z1
        st.z2 = self.z2
        return st

    def process_sample(self, c: BiquadCoeffs, x: float) -> float:
        """Process one sample through DFII-T and verify finiteness."""
        out = c.b0 * x + self.z1
        next_z1 = c.b1 * x - c.a1 * out + self.z2
        next_z2 = c.b2 * x - c.a2 * out
        if (
            not math.isfinite(out)
            or not math.isfinite(next_z1)
            or not math.isfinite(next_z2)
        ):
            raise SpectralEditorError.non_finite_output()
        self.z1 = flush_denormal_unchecked(next_z1)
        self.z2 = flush_denormal_unchecked(next_z2)
        return flush_denormal_unchecked(out)


def _to_float_reject_bool_allow_nonfinite(field: str, value: object) -> float:
    if isinstance(value, bool) or not isinstance(value, int | float):
        raise SpectralEditorError.non_finite_input(field)
    try:
        return float(value)
    except OverflowError as exc:
        raise SpectralEditorError.unstable_filter(
            f"coefficient '{field}' overflow"
        ) from exc


def verify_biquad_poles(a1: object, a2: object) -> float:
    """Verify the Jury stability triangle and exact pole radius ``< 1.0``."""
    a1f = _to_float_reject_bool_allow_nonfinite("a1", a1)
    a2f = _to_float_reject_bool_allow_nonfinite("a2", a2)
    if not math.isfinite(a1f) or not math.isfinite(a2f):
        raise SpectralEditorError.unstable_filter(
            "non-finite biquad denominator coefficients"
        )
    if abs(a2f) >= 1.0 or (1.0 + a1f + a2f) <= 0.0 or (1.0 - a1f + a2f) <= 0.0:
        raise SpectralEditorError.unstable_filter(
            f"Jury stability triangle violated (a1={a1f}, a2={a2f})"
        )
    disc = a1f * a1f - 4.0 * a2f
    max_radius = (
        math.sqrt(a2f) if disc < 0.0 else (abs(a1f) + math.sqrt(disc)) * 0.5
    )
    if not math.isfinite(max_radius) or max_radius >= 1.0:
        raise SpectralEditorError.unstable_filter(f"pole radius {max_radius} >= 1.0")
    return max_radius


def finalize_biquad(
    b0: object,
    b1: object,
    b2: object,
    a0: object,
    a1: object,
    a2: object,
) -> BiquadCoeffs:
    """Normalize raw biquad coefficients and prove ``|p| < 1.0``."""
    b0f = _to_float_reject_bool_allow_nonfinite("b0", b0)
    b1f = _to_float_reject_bool_allow_nonfinite("b1", b1)
    b2f = _to_float_reject_bool_allow_nonfinite("b2", b2)
    a0f = _to_float_reject_bool_allow_nonfinite("a0", a0)
    a1f = _to_float_reject_bool_allow_nonfinite("a1", a1)
    a2f = _to_float_reject_bool_allow_nonfinite("a2", a2)
    if a0f == 0.0:
        raise SpectralEditorError.zero_division("a0")
    if not math.isfinite(a0f):
        raise SpectralEditorError.unstable_filter("non-finite biquad a0")
    inv_a0 = 1.0 / a0f
    b0n = b0f * inv_a0
    b1n = b1f * inv_a0
    b2n = b2f * inv_a0
    a1n = a1f * inv_a0
    a2n = a2f * inv_a0
    if not (math.isfinite(b0n) and math.isfinite(b1n) and math.isfinite(b2n)):
        raise SpectralEditorError.unstable_filter(
            "non-finite biquad numerator coefficients"
        )
    max_pole_radius = verify_biquad_poles(a1n, a2n)
    return BiquadCoeffs(b0n, b1n, b2n, a1n, a2n, max_pole_radius)


# ---- Warrant exact-domain helpers matching audio-spectral-editor.warrant ----


def validate_sample_rate_int(rate_hz: object) -> int:
    """Warrant ``validate_sample_rate(rate_hz)`` integer domain check."""
    r = validate_int_no_bool("rate_hz", rate_hz)
    if r == 0:
        raise SpectralEditorError.zero_division("sample_rate_hz")
    if r < 8_000 or r > 384_000:
        raise SpectralEditorError.invalid_parameter(
            "sample_rate_hz", f"{r} out of [8000, 384000]"
        )
    return r


def validate_input_frames(frames: object) -> int:
    """Warrant ``validate_input_frames(frames)`` domain check."""
    f = validate_int_no_bool("frames", frames)
    if f < 0:
        raise SpectralEditorError.invalid_parameter("frames", "must be >= 0")
    if f > MAX_INPUT_FRAMES:
        raise SpectralEditorError.limit_exceeded(
            "MAX_INPUT_FRAMES", f, MAX_INPUT_FRAMES
        )
    return f


def validate_output_frames(frames: object) -> int:
    """Warrant ``validate_output_frames(frames)`` domain check."""
    f = validate_int_no_bool("frames", frames)
    if f < 0:
        raise SpectralEditorError.invalid_parameter("frames", "must be >= 0")
    if f > MAX_OUTPUT_FRAMES:
        raise SpectralEditorError.limit_exceeded(
            "MAX_OUTPUT_FRAMES", f, MAX_OUTPUT_FRAMES
        )
    return f


def validate_mask_count(masks: object) -> int:
    """Warrant ``validate_mask_count(masks)`` domain check."""
    m = validate_int_no_bool("masks", masks)
    if m < 0:
        raise SpectralEditorError.invalid_parameter("masks", "must be >= 0")
    if m > MAX_MASKS:
        raise SpectralEditorError.limit_exceeded("MAX_MASKS", m, MAX_MASKS)
    return m


def validate_feather_bins(bins: object) -> int:
    """Warrant ``validate_feather_bins(bins)`` domain check."""
    b = validate_int_no_bool("bins", bins)
    if b < 0:
        raise SpectralEditorError.invalid_parameter("bins", "must be >= 0")
    if b > MAX_FEATHER_BINS:
        raise SpectralEditorError.limit_exceeded(
            "MAX_FEATHER_BINS", b, MAX_FEATHER_BINS
        )
    return b


def validate_feather_frames(frames: object) -> int:
    """Warrant ``validate_feather_frames(frames)`` domain check."""
    f = validate_int_no_bool("frames", frames)
    if f < 0:
        raise SpectralEditorError.invalid_parameter("frames", "must be >= 0")
    if f > MAX_FEATHER_FRAMES:
        raise SpectralEditorError.limit_exceeded(
            "MAX_FEATHER_FRAMES", f, MAX_FEATHER_FRAMES
        )
    return f


def validate_spot_radius(radius: object) -> int:
    """Warrant ``validate_spot_radius(radius)`` domain check."""
    r = validate_int_no_bool("radius", radius)
    if r < 0:
        raise SpectralEditorError.invalid_parameter("radius", "must be >= 1")
    if r == 0:
        raise SpectralEditorError.zero_dimension("radius")
    if r > MAX_SPOT_RADIUS:
        raise SpectralEditorError.limit_exceeded("MAX_SPOT_RADIUS", r, MAX_SPOT_RADIUS)
    return r


def validate_mask_gain_cdb(cdb: object) -> int:
    """Warrant ``validate_mask_gain_cdb(cdb)`` domain check (``[-9600, 2400]``)."""
    c = validate_int_no_bool("cdb", cdb)
    if c < -9_600 or c > 2_400:
        raise SpectralEditorError.invalid_parameter(
            "cdb", f"{c} out of [-9600, 2400]"
        )
    return c


def validate_clip_threshold_milli(thresh_milli: object) -> int:
    """Warrant ``validate_clip_threshold_milli`` domain check (``[100, 1000]``)."""
    tm = validate_int_no_bool("thresh_milli", thresh_milli)
    if tm < 100 or tm > 1_000:
        raise SpectralEditorError.invalid_parameter(
            "thresh_milli", f"{tm} out of [100, 1000]"
        )
    return tm


def validate_min_run(run_len: object) -> int:
    """Warrant ``validate_min_run(run_len)`` domain check (``[1, 1_048_576]``)."""
    rl = validate_int_no_bool("run_len", run_len)
    if rl < 0:
        raise SpectralEditorError.invalid_parameter("run_len", "must be >= 1")
    if rl == 0:
        raise SpectralEditorError.zero_dimension("run_len")
    if rl > MAX_INPUT_FRAMES:
        raise SpectralEditorError.limit_exceeded(
            "MAX_INPUT_FRAMES", rl, MAX_INPUT_FRAMES
        )
    return rl


def validate_spectral_region_frames(
    start_frame: object, end_frame: object, total_frames: object
) -> int:
    """Warrant ``validate_spectral_region_frames`` domain check."""
    sf = validate_int_no_bool("start_frame", start_frame)
    ef = validate_int_no_bool("end_frame", end_frame)
    tf = validate_int_no_bool("total_frames", total_frames)
    if tf < 0:
        raise SpectralEditorError.invalid_parameter("total_frames", "must be >= 0")
    if tf > MAX_INPUT_FRAMES:
        raise SpectralEditorError.limit_exceeded(
            "MAX_INPUT_FRAMES", tf, MAX_INPUT_FRAMES
        )
    if sf < 0 or ef < 0 or sf >= ef or ef > tf:
        raise SpectralEditorError.invalid_parameter(
            "end_frame",
            f"invalid region [{sf}, {ef}) for total_frames={tf}",
        )
    return ef - sf


def charge_work_budget(remaining: object, units: object) -> int:
    """Warrant pure ``charge_work_budget(remaining, units)`` helper."""
    rem = validate_int_no_bool("remaining", remaining)
    u = validate_int_no_bool("units", units)
    if rem < 0 or u < 0:
        raise SpectralEditorError.invalid_parameter(
            "work_budget", "must be non-negative"
        )
    if u > rem:
        raise SpectralEditorError.limit_exceeded("MAX_WORK_BUDGET", u, rem)
    return rem - u


def flush_subnormal_abs(abs_scaled: object, threshold: object) -> int:
    """Warrant pure ``flush_subnormal_abs(abs_scaled, threshold)`` helper."""
    a = validate_int_no_bool("abs_scaled", abs_scaled)
    t = validate_int_no_bool("threshold", threshold)
    if a < 0 or t < 0:
        raise SpectralEditorError.invalid_parameter(
            "abs_scaled", "must be non-negative"
        )
    return 0 if a < t else a
