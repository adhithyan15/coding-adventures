"""Error taxonomy, resource bounds, IEEE-754 safety helpers, and Warrant primitives.

Every numerical boundary in ``synth_fm_wavetable`` is enforced at configuration
and entry-point boundaries so the audio rendering loop remains strictly finite,
deterministic, and immune to ``NaN``, ``+/-Inf``, huge integers, booleans,
hardware subnormals, and unbounded resource allocation.
"""

from __future__ import annotations

import math

MIN_SAMPLE_RATE_HZ: float = 8_000.0
"""Minimum supported sample rate in Hz (SYN02 §2)."""

MAX_SAMPLE_RATE_HZ: float = 384_000.0
"""Maximum supported sample rate in Hz (SYN02 §2)."""

MAX_VOICES: int = 64
"""Maximum polyphonic voices (CWE-400)."""

NUM_OPERATORS: int = 6
"""Fixed number of FM operators per voice (``OP1..OP6``)."""

MAX_DX7_ALGORITHMS: int = 32
"""Number of classic DX7 routing algorithms (``1..=32``)."""

MAX_MOD_INDEX: float = 16.0
"""Maximum FM modulation index / custom matrix entry in radians."""

MAX_FEEDBACK: float = 1.0
"""Maximum operator self-feedback coefficient magnitude (``|fb| <= 1.0``)."""

MAX_OP_RATIO: float = 64.0
"""Maximum FM operator frequency ratio."""

MAX_OP_FIXED_HZ: float = 190_000.0
"""Maximum FM operator fixed frequency in Hz."""

MAX_DETUNE_CENTS: float = 1_200.0
"""Maximum operator detune magnitude in cents."""

MAX_FRAMES: int = 64
"""Maximum number of frames in a wavetable bank (CWE-400)."""

MIN_FRAME_LEN: int = 64
"""Minimum power-of-two wavetable frame length."""

DEFAULT_FRAME_LEN: int = 2048
"""Default power-of-two wavetable frame length."""

MAX_FRAME_LEN: int = 4096
"""Maximum power-of-two wavetable frame length (CWE-400)."""

MAX_WAVETABLE_SAMPLE: float = 16.0
"""Maximum allowed magnitude for finite wavetable input samples (``|s| <= 16.0``)."""

MAX_BLOCK_SAMPLES: int = 4096
"""Maximum audio block frames per ``render_block`` call (CWE-400)."""

MAX_UNISON: int = 8
"""Maximum unison voices in the wavetable engine (CWE-400)."""

MAX_UNISON_DETUNE_CENTS: float = 100.0
"""Maximum unison detune spread in cents."""

MAX_WAVEFOLD_DRIVE: float = 16.0
"""Maximum wavefolder drive."""

MAX_PITCH_BEND_SEMITONES: float = 96.0
"""Maximum pitch bend magnitude in semitones."""

MAX_ENV_SECONDS: float = 120.0
"""Maximum envelope stage duration in seconds."""

MAX_LFO_HZ: float = 200.0
"""Maximum LFO frequency in Hz."""

MAX_MASTER_GAIN: float = 2.0
"""Maximum master output gain."""

SUBNORMAL_THRESHOLD: float = 1.0e-30
"""Flush-to-zero threshold eliminating IEEE-754 subnormals (``1.0e-30``)."""

U64_MAX: int = 0xFFFF_FFFF_FFFF_FFFF
U64_MASK: int = 0xFFFF_FFFF_FFFF_FFFF
I64_MIN: int = -(1 << 63)
I64_MAX: int = (1 << 63) - 1
_MAX_INT_FOR_FLOAT: int = 1 << 1020


class SynthError(ValueError):
    """Closed error taxonomy for ``synth_fm_wavetable`` (SYN02 & Warrant contract)."""

    def __init__(
        self,
        kind: str,
        message: str,
        *,
        field: str | None = None,
        detail: str | None = None,
    ) -> None:
        super().__init__(message)
        self.kind = kind
        self.field = field
        self.detail = detail

    @classmethod
    def invalid_sample_rate(cls) -> SynthError:
        """Sample rate is non-finite or outside ``[8000.0, 384000.0]``."""
        return cls(
            "InvalidSampleRate",
            f"sample rate must be finite within [{MIN_SAMPLE_RATE_HZ}, "
            f"{MAX_SAMPLE_RATE_HZ}] Hz",
            field="sample_rate_hz",
        )

    @classmethod
    def invalid_algorithm(cls) -> SynthError:
        """DX7 algorithm ID is outside ``1..=32`` or routing topology is invalid."""
        return cls(
            "InvalidAlgorithm",
            f"DX7 algorithm ID must be in 1..={MAX_DX7_ALGORITHMS}",
            field="algorithm_id",
        )

    @classmethod
    def invalid_parameter(cls, name: str) -> SynthError:
        """A configuration or modulation parameter is out of bounds."""
        return cls(
            "InvalidParameter",
            f"invalid parameter: {name}",
            field=name,
        )

    @classmethod
    def invalid_wavetable(cls, reason: str) -> SynthError:
        """Wavetable dimensions or sample contents violate bank invariants."""
        return cls(
            "InvalidWavetable",
            f"invalid wavetable: {reason}",
            detail=reason,
        )

    @classmethod
    def invalid_block_size(cls) -> SynthError:
        """Block size is zero, aliased, mismatched across L/R, or > ``4096``."""
        return cls(
            "InvalidBlockSize",
            f"block length must be 1..={MAX_BLOCK_SAMPLES}, match across stereo "
            "channels, and use distinct list buffers",
            field="block_len",
        )

    @classmethod
    def invalid_voice_count(cls) -> SynthError:
        """Voice count is zero or exceeds ``MAX_VOICES``."""
        return cls(
            "InvalidVoiceCount",
            f"voice count must be in 1..={MAX_VOICES}",
            field="max_voices",
        )

    @classmethod
    def non_finite_input(cls, name: str) -> SynthError:
        """Caller supplied a ``NaN``, ``+/-Inf``, or invalid numeric input."""
        return cls(
            "NonFiniteInput",
            f"non-finite input: {name}",
            field=name,
        )

    @classmethod
    def non_finite_output(cls) -> SynthError:
        """Internal DSP kernel produced a non-finite output sample."""
        return cls(
            "NonFiniteOutput",
            "non-finite DSP output detected",
        )

    @classmethod
    def out_of_range(cls, name: str) -> SynthError:
        """Discrete index (MIDI channel, note, voice slot, etc.) is out of bounds."""
        return cls(
            "OutOfRange",
            f"index out of range: {name}",
            field=name,
        )


def _to_finite_float_raw(name: str, value: object) -> float:
    """Convert ``int | float`` (never ``bool`` or huge ``int``) to finite ``float``."""
    if isinstance(value, bool) or not isinstance(value, int | float):
        raise SynthError.non_finite_input(name)
    if isinstance(value, int) and abs(value) > _MAX_INT_FOR_FLOAT:
        raise SynthError.non_finite_input(name)
    fx = float(value)
    if not math.isfinite(fx):
        raise SynthError.non_finite_input(name)
    return fx


def flush_denormal(x: float) -> float:
    """Flush non-finite values, ``-0.0``, and subnormals (``< 1e-30``) to ``+0.0``."""
    if isinstance(x, bool) or not isinstance(x, int | float):
        return 0.0
    if isinstance(x, int) and abs(x) > _MAX_INT_FOR_FLOAT:
        return 0.0
    fx = float(x)
    if not math.isfinite(fx) or fx == 0.0 or abs(fx) < SUBNORMAL_THRESHOLD:
        return 0.0
    return fx


def flush_coeff(x: float) -> float:
    """Flush a non-negative DSP coefficient (``<= 0``, non-finite, or ``< 1e-30``)."""
    if isinstance(x, bool) or not isinstance(x, int | float):
        return 0.0
    if isinstance(x, int) and abs(x) > _MAX_INT_FOR_FLOAT:
        return 0.0
    fx = float(x)
    if not math.isfinite(fx) or fx <= 0.0 or fx < SUBNORMAL_THRESHOLD:
        return 0.0
    return fx


def validate_sample_rate(sample_rate_hz: object) -> float:
    """Validate that ``sample_rate_hz`` is finite and in ``[8000.0, 384000.0]``."""
    if isinstance(sample_rate_hz, bool) or not isinstance(sample_rate_hz, int | float):
        raise SynthError.invalid_sample_rate()
    if isinstance(sample_rate_hz, int) and abs(sample_rate_hz) > _MAX_INT_FOR_FLOAT:
        raise SynthError.invalid_sample_rate()
    sr = float(sample_rate_hz)
    if not math.isfinite(sr) or sr < MIN_SAMPLE_RATE_HZ or sr > MAX_SAMPLE_RATE_HZ:
        raise SynthError.invalid_sample_rate()
    return sr


def validate_finite(name: str, value: object) -> float:
    """Validate that ``value`` is finite and canonicalize subnormals/``-0.0``."""
    return flush_denormal(_to_finite_float_raw(name, value))


def validate_range(
    name: str,
    value: object,
    min_val: float,
    max_val: float,
) -> float:
    """Validate finite ``value`` inside ``[min_val, max_val]`` BEFORE FTZ flushing."""
    fx = _to_finite_float_raw(name, value)
    if fx < min_val or fx > max_val:
        raise SynthError.invalid_parameter(name)
    return flush_denormal(fx)


def validate_unit(name: str, value: object) -> float:
    """Validate a unit parameter in ``[0.0, 1.0]`` before FTZ flushing."""
    return validate_range(name, value, 0.0, 1.0)


def validate_bipolar(name: str, value: object) -> float:
    """Validate a bipolar parameter in ``[-1.0, 1.0]`` before FTZ flushing."""
    return validate_range(name, value, -1.0, 1.0)


def validate_strict_int(name: str, value: object) -> int:
    """Validate that ``value`` is a non-boolean ``int``."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise SynthError.invalid_parameter(name)
    return value


def validate_block_buffers(left: object, right: object) -> int:
    """Validate stereo list buffers before rendering (distinct, ``1..=4096``)."""
    if not isinstance(left, list) or not isinstance(right, list):
        raise SynthError.invalid_block_size()
    if len(left) == 0 or len(left) > MAX_BLOCK_SAMPLES or len(left) != len(right):
        raise SynthError.invalid_block_size()
    if left is right:
        raise SynthError.invalid_block_size()
    return len(left)


def safe_finite_float(value: object) -> float | None:
    """Convert ``int | float`` (rejecting ``bool`` and huge ints) or return ``None``."""
    if isinstance(value, bool) or not isinstance(value, int | float):
        return None
    if isinstance(value, int) and abs(value) > _MAX_INT_FOR_FLOAT:
        return None
    fx = float(value)
    return fx if math.isfinite(fx) else None


def midi_note_to_hz(note: int, bend_semitones: float) -> float:
    """Convert MIDI note ``0..=127`` plus bounded pitch bend to frequency in Hz."""
    if isinstance(note, bool) or not isinstance(note, int):
        raise SynthError.invalid_parameter("note")
    n = 0 if note < 0 else (127 if note > 127 else note)
    fb = safe_finite_float(bend_semitones)
    if fb is None:
        clamped_bend = 0.0
    elif fb < -MAX_PITCH_BEND_SEMITONES:
        clamped_bend = -MAX_PITCH_BEND_SEMITONES
    elif fb > MAX_PITCH_BEND_SEMITONES:
        clamped_bend = MAX_PITCH_BEND_SEMITONES
    else:
        clamped_bend = fb
    semitone_offset = (float(n) - 69.0) + clamped_bend
    return 440.0 * (2.0 ** (semitone_offset / 12.0))


def convex_mix(a: float, b: float, t: float) -> float:
    """Overflow-safe linear blend ``(1.0 - t) * a + t * b`` for ``t in [0, 1]``."""
    fa = safe_finite_float(a)
    fb = safe_finite_float(b)
    ft = safe_finite_float(t)
    if fa is None:
        raise SynthError.invalid_parameter("a")
    if fb is None:
        raise SynthError.invalid_parameter("b")
    if ft is None:
        if isinstance(t, bool) or not isinstance(t, int | float):
            raise SynthError.invalid_parameter("t")
        if isinstance(t, int) and abs(t) > _MAX_INT_FOR_FLOAT:
            raise SynthError.invalid_parameter("t")
        ft = 0.0 if math.isnan(float(t)) else float(t)
    tc = 0.0 if ft < 0.0 else (1.0 if ft > 1.0 else ft)
    return flush_denormal((1.0 - tc) * fa + tc * fb)


def safe_tanh(x: float) -> float:
    """Overflow-safe hyperbolic tangent saturator with subnormal flushing."""
    if isinstance(x, bool) or not isinstance(x, int | float):
        return 0.0
    if isinstance(x, int) and abs(x) > _MAX_INT_FOR_FLOAT:
        return 1.0 if x > 0 else -1.0
    fx = float(x)
    if math.isnan(fx):
        return 0.0
    if not math.isfinite(fx):
        return 1.0 if fx > 0.0 else -1.0
    if fx > 20.0:
        return 1.0
    if fx < -20.0:
        return -1.0
    return flush_denormal(math.tanh(fx))


def wrap_phase(x: float, period: float) -> float:
    """Wrap ``x`` into ``[0.0, period)`` cleanly with non-finite and ``-0.0`` guards."""
    if not math.isfinite(x) or not math.isfinite(period) or period <= 0.0:
        return 0.0
    r = x % period
    if not math.isfinite(r) or r >= period or r < 0.0 or r == 0.0:
        return 0.0
    return r


class SplitMix64:
    """Deterministic 64-bit SplitMix64 PRNG for repeatable testing."""

    __slots__ = ("_state",)

    def __init__(self, seed: int) -> None:
        if isinstance(seed, bool) or not isinstance(seed, int):
            raise SynthError.out_of_range("seed")
        if seed < 0 or seed > U64_MAX:
            raise SynthError.out_of_range("seed")
        self._state: int = seed

    def next_u64(self) -> int:
        """Generate the next uniform unsigned 64-bit integer."""
        self._state = (self._state + 0x9E37_79B9_7F4A_7C15) & U64_MASK
        z = self._state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & U64_MASK
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & U64_MASK
        return (z ^ (z >> 31)) & U64_MASK

    def next_unit_f64(self) -> float:
        """Generate a deterministic uniform float in ``[0.0, 1.0)``."""
        bits = self.next_u64() >> 11
        return float(bits) * (1.0 / float(1 << 53))

    def next_bipolar_f64(self) -> float:
        """Generate a deterministic uniform float in ``[-1.0, 1.0)``."""
        return 2.0 * self.next_unit_f64() - 1.0


# ---------------------------------------------------------------------------
# Warrant contract integer operations (SYN02 / synth-fm-wavetable.warrant)
# ---------------------------------------------------------------------------


def warrant_validate_sample_rate(rate_hz: int) -> bool:
    """Warrant contract operation ``validate_sample_rate(rate_hz: Nat)``."""
    if isinstance(rate_hz, bool) or not isinstance(rate_hz, int):
        raise SynthError.invalid_sample_rate()
    if rate_hz < 8_000 or rate_hz > 384_000:
        raise SynthError.invalid_sample_rate()
    return True


def warrant_validate_algorithm(alg: int) -> bool:
    """Warrant contract operation ``validate_algorithm(alg: Nat)``."""
    if isinstance(alg, bool) or not isinstance(alg, int):
        raise SynthError.invalid_algorithm()
    if alg < 1 or alg > MAX_DX7_ALGORITHMS:
        raise SynthError.invalid_algorithm()
    return True


def warrant_validate_voice_count(voices: int) -> bool:
    """Warrant contract operation ``validate_voice_count(voices: Nat)``."""
    if isinstance(voices, bool) or not isinstance(voices, int):
        raise SynthError.invalid_voice_count()
    if voices < 1 or voices > MAX_VOICES:
        raise SynthError.invalid_voice_count()
    return True


def warrant_validate_block_len(frames: int) -> bool:
    """Warrant contract operation ``validate_block_len(frames: Nat)``."""
    if isinstance(frames, bool) or not isinstance(frames, int):
        raise SynthError.invalid_block_size()
    if frames < 1 or frames > MAX_BLOCK_SAMPLES:
        raise SynthError.invalid_block_size()
    return True


def warrant_validate_wavetable_dims(num_frames: int, frame_len: int) -> bool:
    """Warrant contract operation ``validate_wavetable_dims(num_frames, frame_len)``."""
    if (
        isinstance(num_frames, bool)
        or not isinstance(num_frames, int)
        or isinstance(frame_len, bool)
        or not isinstance(frame_len, int)
    ):
        raise SynthError.invalid_wavetable("wavetable dimensions out of bounds")
    if (
        num_frames < 1
        or num_frames > MAX_FRAMES
        or frame_len < MIN_FRAME_LEN
        or frame_len > MAX_FRAME_LEN
    ):
        raise SynthError.invalid_wavetable("wavetable dimensions out of bounds")
    return True


def warrant_validate_midi_event(ch: int, note: int, vel_bps: int) -> bool:
    """Warrant contract operation ``validate_midi_event(ch, note, vel_bps)``."""
    if isinstance(ch, bool) or not isinstance(ch, int) or ch < 0 or ch > 15:
        raise SynthError.out_of_range("midi_channel")
    if isinstance(note, bool) or not isinstance(note, int) or note < 0 or note > 127:
        raise SynthError.out_of_range("midi_note")
    if (
        isinstance(vel_bps, bool)
        or not isinstance(vel_bps, int)
        or vel_bps < 0
        or vel_bps > 10_000
    ):
        raise SynthError.invalid_parameter("velocity")
    return True


def warrant_clamp_feedback_bps(fb_bps: int) -> int:
    """Warrant contract operation ``clamp_feedback(fb_bps: Int) -> Int``."""
    if isinstance(fb_bps, bool) or not isinstance(fb_bps, int):
        raise SynthError.out_of_range("fb_bps")
    if fb_bps < I64_MIN or fb_bps > I64_MAX:
        raise SynthError.out_of_range("fb_bps")
    if fb_bps > 10_000:
        return 10_000
    if fb_bps < -10_000:
        return -10_000
    return fb_bps


def warrant_clamp_mod_index_bps(idx_bps: int) -> int:
    """Warrant contract operation ``clamp_mod_index(idx_bps: Nat) -> Nat``."""
    if isinstance(idx_bps, bool) or not isinstance(idx_bps, int):
        raise SynthError.out_of_range("idx_bps")
    if idx_bps < 0 or idx_bps > U64_MAX:
        raise SynthError.out_of_range("idx_bps")
    if idx_bps > 160_000:
        return 160_000
    return idx_bps


def warrant_flush_denormal_scaled(scaled_e30: int) -> int:
    """Warrant contract operation ``flush_denormal_scaled(scaled_e30: Nat) -> Nat``."""
    if isinstance(scaled_e30, bool) or not isinstance(scaled_e30, int):
        raise SynthError.out_of_range("scaled_e30")
    if scaled_e30 < 0 or scaled_e30 > U64_MAX:
        raise SynthError.out_of_range("scaled_e30")
    if scaled_e30 < 1:
        return 0
    return scaled_e30
