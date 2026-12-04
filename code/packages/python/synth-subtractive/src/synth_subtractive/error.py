"""Validation bounds, error taxonomy, and numeric hygiene helpers (`SYN01`).

Every public constructor, parameter setter, MIDI event handler, and block
rendering entry point routes through these validators so hostile inputs
(``NaN``, ``+/-Inf``, huge integers, booleans, invalid MIDI channels/notes,
aliased or non-``list`` output buffers, out-of-range parameters, and denormals)
fail closed before any work or state mutation occurs.
"""

from __future__ import annotations

import math
from collections.abc import Sequence

MIN_SAMPLE_RATE_HZ: float = 1.0
"""Minimum supported sample rate in Hertz (**CWE-369**)."""

MAX_SAMPLE_RATE_HZ: float = 384_000.0
"""Maximum supported sample rate in Hertz (**CWE-400**)."""

MAX_BLOCK_FRAMES: int = 65_536
"""Maximum frames per ``process_block`` / ``render_block`` (**CWE-400**)."""

MAX_UNISON: int = 8
"""Maximum unison oscillator voices (**CWE-400**)."""

MAX_VOICES: int = 64
"""Maximum polyphonic synth voices (**CWE-400**)."""

MIN_OSC_FREQ_HZ: float = 0.01
"""Minimum oscillator frequency preventing subnormal increments (**CWE-20/369**)."""

OSC_NYQUIST_RATIO: float = 0.495
"""Upper oscillator frequency guard ``freq_hz <= 0.495 * sr`` (**CWE-20**)."""

MIN_DUTY_CYCLE: float = 0.05
"""Minimum square-wave PWM duty cycle (**CWE-20**)."""

MAX_DUTY_CYCLE: float = 0.95
"""Maximum square-wave PWM duty cycle (**CWE-20**)."""

MAX_DETUNE_CENTS: float = 1_200.0
"""Maximum unison detune spread in cents (**CWE-20**)."""

MIN_CUTOFF_HZ: float = 20.0
"""Minimum filter cutoff frequency in Hertz (**CWE-20/369**)."""

FILTER_NYQUIST_RATIO: float = 0.45
"""Upper filter cutoff ratio ``cutoff_hz <= 0.45 * sr`` (**CWE-20**)."""

MAX_SVF_RESONANCE: float = 0.995
"""Maximum resonance for ``ZdfSvfFilter`` (``k = 2*(1-r) >= 0.01``) (**CWE-20**)."""

MAX_LADDER_RESONANCE: float = 0.99
"""Maximum resonance for ``LadderFilter`` (``k = 4*r <= 3.96 < 4.0``) (**CWE-20**)."""

MIN_FILTER_DRIVE: float = 0.1
"""Minimum filter saturation drive (**CWE-20/369**)."""

MAX_FILTER_DRIVE: float = 10.0
"""Maximum filter saturation drive (**CWE-20**)."""

MAX_ADSR_SECONDS: float = 60.0
"""Maximum per-stage ADSR duration in seconds (**CWE-400**)."""

MAX_LFO_RATE_HZ: float = 100.0
"""Maximum LFO rate in Hertz (**CWE-20**)."""

MAX_PITCH_BEND_SEMITONES: float = 96.0
"""Maximum MPE pitch-bend magnitude in semitones (``+/-96``) (**CWE-20**)."""

MAX_OSC_DETUNE_SEMITONES: float = 24.0
"""Maximum oscillator-2 detune offset in semitones (``+/-24``) (**CWE-20**)."""

MAX_ENV_DEPTH_OCTAVES: float = 8.0
"""Maximum modulation depth in octaves (``+/-8``) (**CWE-20**)."""

MAX_MASTER_GAIN: float = 2.0
"""Maximum master output gain (**CWE-20**)."""

MAX_MIDI_CHANNEL: int = 15
"""Maximum MIDI channel index (``0..=15``) (**CWE-20**)."""

MAX_MIDI_NOTE: int = 127
"""Maximum MIDI note number (``0..=127``) (**CWE-20**)."""

SUBNORMAL_THRESHOLD: float = 1.0e-30
"""Flush-to-Zero (FTZ) threshold canonicalizing denormals and ``-0.0`` to ``+0.0``."""

U64_MASK: int = 0xFFFF_FFFF_FFFF_FFFF
_F64_MAX: float = 1.7976931348623157e308
_MAX_INT_FOR_FLOAT: int = 1 << 1020


class SynthError(ValueError):
    """Closed error class returned/raised by all ``synth_subtractive`` APIs."""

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
        """Create a ``ZeroDimension`` error (**CWE-20/369**)."""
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
        """Create a ``CheckedOverflow`` error (**CWE-190/681**)."""
        return cls(
            "CheckedOverflow",
            f"checked integer overflow while sizing '{field}'",
            field=field,
        )

    @classmethod
    def shape_mismatch(cls, detail: str) -> SynthError:
        """Create a ``ShapeMismatch`` error (**CWE-20**)."""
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
    field: str, value: float, *, is_output: bool = False
) -> float:
    """Convert ``int | float`` (rejecting ``bool``/huge ``int``) without FTZ flush."""
    if isinstance(value, bool) or not isinstance(value, int | float):
        if is_output:
            raise SynthError.non_finite_output()
        raise SynthError.non_finite_input(field)
    if isinstance(value, int) and abs(value) > _MAX_INT_FOR_FLOAT:
        if is_output:
            raise SynthError.non_finite_output()
        raise SynthError.non_finite_input(field)
    fx = float(value)
    if not math.isfinite(fx):
        if is_output:
            raise SynthError.non_finite_output()
        raise SynthError.non_finite_input(field)
    return fx


def flush_coeff(c: float) -> float:
    """Flush stored coefficients/states below ``1.0e-30`` and ``-0.0`` to ``+0.0``."""
    if isinstance(c, bool) or not isinstance(c, int | float):
        return 0.0
    if isinstance(c, int) and abs(c) > _MAX_INT_FOR_FLOAT:
        return 0.0
    fc = float(c)
    if not math.isfinite(fc) or abs(fc) < SUBNORMAL_THRESHOLD:
        return 0.0
    return fc


def flush_denormal(x: float) -> float:
    """Flush IEEE-754 subnormals (``|x| < 1.0e-30``) and ``-0.0`` to ``+0.0``.

    Rejects ``NaN``, ``+/-Inf``, booleans, and overflowing integers with
    ``SynthError("NonFiniteOutput")``.
    """
    fx = _to_finite_float_raw("output", x, is_output=True)
    if abs(fx) < SUBNORMAL_THRESHOLD:
        return 0.0
    return fx


def safe_tanh_scaled(x: float, gain: float) -> float:
    """Overflow-safe ``tanh(x * gain)`` for arbitrary finite ``x`` and ``gain >= 0``."""
    fx = _to_finite_float_raw("sample", x)
    fg = _to_finite_float_raw("drive", gain)
    if fg < 0.0:
        raise SynthError.out_of_range("drive", f"invalid gain {fg}")
    if fg == 0.0 or fx == 0.0:
        return 0.0
    threshold = 40.0 / fg
    out = math.copysign(1.0, fx) if abs(fx) >= threshold else math.tanh(fx * fg)
    return flush_denormal(out)


def safe_tanh(x: float) -> float:
    """Overflow-safe ``tanh(x)`` strictly in ``[-1.0, 1.0]`` for any finite ``x``."""
    if isinstance(x, bool) or not isinstance(x, int | float):
        return 0.0
    if isinstance(x, int) and abs(x) > _MAX_INT_FOR_FLOAT:
        return 1.0 if x > 0 else -1.0
    fx = float(x)
    if not math.isfinite(fx):
        return 0.0
    if abs(fx) >= 40.0:
        return math.copysign(1.0, fx)
    t = math.tanh(fx)
    if abs(t) < SUBNORMAL_THRESHOLD:
        return 0.0
    return t


def finalize_energy_sq(total: float) -> float:
    """Sanitize energy accumulators: ``+Inf -> F64_MAX``, ``< 1e-30 -> +0.0``."""
    if math.isnan(total):
        return 0.0
    if not math.isfinite(total):
        return _F64_MAX
    if total < SUBNORMAL_THRESHOLD:
        return 0.0
    return total


def validate_finite(field: str, value: float) -> float:
    """Validate a finite scalar (**CWE-20**), canonicalizing subnormals."""
    if not isinstance(field, str):
        raise SynthError.out_of_range("field", "field name must be a str")
    fx = _to_finite_float_raw(field, value)
    return flush_coeff(fx)


def validate_range(field: str, value: float, min_val: float, max_val: float) -> float:
    """Validate a finite scalar lies in ``[min_val, max_val]`` BEFORE FTZ flushing."""
    if not isinstance(field, str):
        raise SynthError.out_of_range("field", "field name must be a str")
    min_f = _to_finite_float_raw(f"{field}_min", min_val)
    max_f = _to_finite_float_raw(f"{field}_max", max_val)
    if min_f > max_f:
        raise SynthError.out_of_range(field, f"invalid range [{min_f}, {max_f}]")
    fx = _to_finite_float_raw(field, value)
    if fx < min_f or fx > max_f:
        raise SynthError.out_of_range(field, f"{fx} not in [{min_f}, {max_f}]")
    return flush_coeff(fx)


def validate_sample_rate(sample_rate_hz: float) -> float:
    """Validate sample rate in ``[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]``."""
    sr = _to_finite_float_raw("sample_rate_hz", sample_rate_hz)
    if sr == 0.0:
        raise SynthError.zero_division("sample_rate_hz")
    if sr < MIN_SAMPLE_RATE_HZ or sr > MAX_SAMPLE_RATE_HZ:
        raise SynthError.out_of_range(
            "sample_rate_hz",
            f"{sr} not in [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]",
        )
    return sr


def validate_block_frames(frames: int) -> int:
    """Validate block frame count ``0 <= frames <= MAX_BLOCK_FRAMES``."""
    if isinstance(frames, bool) or not isinstance(frames, int):
        raise SynthError.out_of_range("frames", "frame count must be an integer")
    if frames < 0:
        raise SynthError.out_of_range("frames", f"frame count {frames} must be >= 0")
    if frames > MAX_BLOCK_FRAMES:
        raise SynthError.limit_exceeded("MAX_BLOCK_FRAMES", frames, MAX_BLOCK_FRAMES)
    return frames


def validate_unison(unison: int) -> int:
    """Validate unison voice count in ``1..=MAX_UNISON`` (**CWE-369/400**)."""
    if isinstance(unison, bool) or not isinstance(unison, int):
        raise SynthError.out_of_range("unison", "unison count must be an integer")
    if unison == 0:
        raise SynthError.zero_dimension("unison")
    if unison < 0:
        raise SynthError.out_of_range("unison", f"unison {unison} must be >= 1")
    if unison > MAX_UNISON:
        raise SynthError.limit_exceeded("MAX_UNISON", unison, MAX_UNISON)
    return unison


def validate_voices(voices: int) -> int:
    """Validate polyphonic voice count in ``1..=MAX_VOICES`` (**CWE-369/400**)."""
    if isinstance(voices, bool) or not isinstance(voices, int):
        raise SynthError.out_of_range("max_voices", "max_voices must be an integer")
    if voices == 0:
        raise SynthError.zero_dimension("max_voices")
    if voices < 0:
        raise SynthError.out_of_range("max_voices", f"max_voices {voices} must be >= 1")
    if voices > MAX_VOICES:
        raise SynthError.limit_exceeded("MAX_VOICES", voices, MAX_VOICES)
    return voices


def validate_osc_frequency(freq_hz: float, sample_rate_hz: float) -> float:
    """Validate frequency in ``[MIN_OSC_FREQ_HZ, OSC_NYQUIST_RATIO * sr]``."""
    sr = validate_sample_rate(sample_rate_hz)
    f = _to_finite_float_raw("freq_hz", freq_hz)
    if f == 0.0:
        raise SynthError.zero_division("freq_hz")
    max_hz = OSC_NYQUIST_RATIO * sr
    if f < MIN_OSC_FREQ_HZ or f > max_hz:
        raise SynthError.out_of_range(
            "freq_hz", f"{f} not in [{MIN_OSC_FREQ_HZ}, {max_hz}]"
        )
    return f


def validate_filter_cutoff(cutoff_hz: float, sample_rate_hz: float) -> float:
    """Validate filter cutoff in ``[MIN_CUTOFF_HZ, FILTER_NYQUIST_RATIO * sr]``."""
    sr = validate_sample_rate(sample_rate_hz)
    fc = _to_finite_float_raw("cutoff_hz", cutoff_hz)
    if fc == 0.0:
        raise SynthError.zero_division("cutoff_hz")
    max_hz = FILTER_NYQUIST_RATIO * sr
    if max_hz < MIN_CUTOFF_HZ or fc < MIN_CUTOFF_HZ or fc > max_hz:
        raise SynthError.out_of_range(
            "cutoff_hz", f"{fc} not in [{MIN_CUTOFF_HZ}, {max_hz}]"
        )
    return fc


def validate_unit(field: str, value: float) -> float:
    """Validate a unit-interval parameter in ``[0.0, 1.0]`` (**CWE-20**)."""
    return validate_range(field, value, 0.0, 1.0)


def validate_midi_channel(channel: int) -> int:
    """Validate MIDI channel index ``0..=15`` (**CWE-20**)."""
    if isinstance(channel, bool) or not isinstance(channel, int):
        raise SynthError.out_of_range("channel", "MIDI channel must be an integer")
    if channel < 0 or channel > MAX_MIDI_CHANNEL:
        raise SynthError.out_of_range(
            "channel", f"{channel} not in 0..={MAX_MIDI_CHANNEL}"
        )
    return channel


def validate_midi_note(note: int) -> int:
    """Validate MIDI note number ``0..=127`` (**CWE-20**)."""
    if isinstance(note, bool) or not isinstance(note, int):
        raise SynthError.out_of_range("note", "MIDI note must be an integer")
    if note < 0 or note > MAX_MIDI_NOTE:
        raise SynthError.out_of_range("note", f"{note} not in 0..={MAX_MIDI_NOTE}")
    return note


def validate_u64(field: str, value: int) -> int:
    """Validate an unsigned 64-bit integer seed or counter (**CWE-20/190**)."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise SynthError.out_of_range(field, f"{field} must be an integer")
    if value < 0 or value > U64_MASK:
        raise SynthError.out_of_range(field, f"{value} not in 0..={U64_MASK}")
    return value


def validate_mutable_mono_list(output: object, field: str = "output") -> int:
    """Validate ``output`` is a ``list`` within ``MAX_BLOCK_FRAMES`` (fail-closed)."""
    if not isinstance(output, list):
        raise SynthError.shape_mismatch(f"{field} must be a mutable list")
    return validate_block_frames(len(output))


def validate_mutable_stereo_lists(left: object, right: object) -> int:
    """Validate ``left`` and ``right`` are distinct, equal-length ``list`` buffers."""
    if not isinstance(left, list) or not isinstance(right, list):
        raise SynthError.shape_mismatch("left and right must be mutable lists")
    if len(left) != len(right):
        raise SynthError.shape_mismatch(
            f"left len {len(left)} != right len {len(right)}"
        )
    frames = validate_block_frames(len(left))
    if frames > 0 and left is right:
        raise SynthError.shape_mismatch("left and right buffers must not be aliased")
    return frames


def validate_readonly_sequence(seq: object, field: str = "input") -> list[float]:
    """Validate ``seq`` is a non-bytes ``Sequence`` and copy defensively."""
    if isinstance(seq, str | bytes | bytearray | memoryview) or not isinstance(
        seq, Sequence
    ):
        raise SynthError.shape_mismatch(f"{field} must be a sequence of samples")
    frames = validate_block_frames(len(seq))
    out: list[float] = []
    for x in seq:
        out.append(_to_finite_float_raw("sample", x))
    assert len(out) == frames
    return out


def midi_note_to_hz(note: int, semitone_offset: float, sample_rate_hz: float) -> float:
    """Convert MIDI note and semitone offset to Hertz, clamped safely within Nyquist."""
    semi = (float(note) - 69.0) + semitone_offset
    if not math.isfinite(semi):
        raw_hz = OSC_NYQUIST_RATIO * sample_rate_hz
    else:
        exp_val = max(-120.0, min(120.0, semi / 12.0))
        raw_hz = 440.0 * (2.0**exp_val)
    max_hz = OSC_NYQUIST_RATIO * sample_rate_hz
    if not math.isfinite(raw_hz):
        return max_hz
    return max(MIN_OSC_FREQ_HZ, min(max_hz, raw_hz))


class SplitMix64:
    """Deterministic ``SplitMix64`` PRNG with zero external dependencies."""

    __slots__ = ("_state",)

    def __init__(self, seed: int) -> None:
        self._state: int = validate_u64("seed", seed)

    def clone(self) -> SplitMix64:
        """Return an independent copy of this PRNG with identical state."""
        copy = SplitMix64.__new__(SplitMix64)
        copy._state = self._state
        return copy

    def next_u64(self) -> int:
        """Return the next pseudo-random 64-bit unsigned integer."""
        self._state = (self._state + 0x9E37_79B9_7F4A_7C15) & U64_MASK
        z = self._state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & U64_MASK
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & U64_MASK
        return (z ^ (z >> 31)) & U64_MASK

    def next_unit_f64(self) -> float:
        """Return a uniform sample in ``[0.0, 1.0)``."""
        scale = 1.0 / float(1 << 53)
        bits = self.next_u64() >> 11
        return flush_coeff(float(bits) * scale)

    def next_bipolar_f64(self) -> float:
        """Return a uniform bipolar sample in ``[-1.0, 1.0)``."""
        return flush_coeff(2.0 * self.next_unit_f64() - 1.0)
