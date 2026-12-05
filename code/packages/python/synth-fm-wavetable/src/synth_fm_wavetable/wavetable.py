"""Band-Limited Mip-Mapped Wavetable Synthesis Engine.

Implements:
- Multi-frame wavetable banks (``1..=64`` frames, power-of-two ``64..=4096`` samples),
- Load-time iterative radix-2 Cooley-Tukey FFT/IFFT generating an octave-band
  harmonic-truncated mip-map pyramid with zero runtime FFT or recursion,
- C^0 octave-continuous Nyquist-safe mip selection and 2D morphing (``wt_pos`` +
  ``Linear`` or ``CubicHermite`` 4-point phase interpolation),
- Multi-voice unison (``1..=8``) with symmetric detune and constant-power stereo spread,
- Casio CZ-style phase distortion, O(1) sinusoidal wavefolder, and 1-pole spectral tilt.
"""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import dataclass, field
from enum import Enum

from synth_fm_wavetable.error import (
    DEFAULT_FRAME_LEN,
    MAX_FRAME_LEN,
    MAX_FRAMES,
    MAX_UNISON,
    MAX_UNISON_DETUNE_CENTS,
    MAX_WAVEFOLD_DRIVE,
    MAX_WAVETABLE_SAMPLE,
    MIN_FRAME_LEN,
    SynthError,
    convex_mix,
    flush_denormal,
    safe_finite_float,
    validate_bipolar,
    validate_range,
    validate_sample_rate,
    validate_strict_int,
    validate_unit,
    wrap_phase,
)

_PI: float = math.pi
_FRAC_PI_2: float = math.pi * 0.5
_TAU: float = math.tau
_SQRT_2: float = math.sqrt(2.0)
_MAX_INT_FOR_FLOAT: int = 1 << 1020


class SampleInterpolation(Enum):
    """Sample-axis wavetable interpolation mode."""

    LINEAR = "Linear"
    CUBIC_HERMITE = "CubicHermite"


def _is_power_of_two(n: int) -> bool:
    return n > 0 and (n & (n - 1)) == 0


def fft_radix2(re: list[float], im: list[float], inverse: bool) -> None:
    """Iterative in-place radix-2 Cooley-Tukey FFT (``n`` must be a power of two)."""
    if not isinstance(re, list) or not isinstance(im, list):
        raise SynthError.invalid_wavetable("re and im must be mutable lists")
    if re is im:
        raise SynthError.invalid_wavetable("re and im must not be aliased")
    if not isinstance(inverse, bool):
        raise SynthError.invalid_parameter("inverse")
    n = len(re)
    if (
        n == 0
        or n > MAX_FRAME_LEN
        or len(im) != n
        or not _is_power_of_two(n)
    ):
        raise SynthError.invalid_wavetable(
            "re and im must have equal power-of-two length in 1..=MAX_FRAME_LEN"
        )
    for idx in range(n):
        fr = safe_finite_float(re[idx])
        fi = safe_finite_float(im[idx])
        if fr is None or fi is None:
            raise SynthError.non_finite_input("fft_sample")
        re[idx] = fr
        im[idx] = fi
    j = 0
    for i in range(1, n):
        bit = n >> 1
        while (j & bit) != 0:
            j ^= bit
            bit >>= 1
        j ^= bit
        if i < j:
            re[i], re[j] = re[j], re[i]
            im[i], im[j] = im[j], im[i]

    sign = 1.0 if inverse else -1.0
    length = 2
    while length <= n:
        half = length >> 1
        angle = sign * _TAU / float(length)
        wlen_re = math.cos(angle)
        wlen_im = math.sin(angle)

        start = 0
        while start < n:
            w_re = 1.0
            w_im = 0.0
            for k in range(half):
                u_idx = start + k
                v_idx = u_idx + half
                u_re = re[u_idx]
                u_im = im[u_idx]
                vr = re[v_idx]
                vi = im[v_idx]
                v_re = vr * w_re - vi * w_im
                v_im = vr * w_im + vi * w_re

                re[u_idx] = u_re + v_re
                im[u_idx] = u_im + v_im
                re[v_idx] = u_re - v_re
                im[v_idx] = u_im - v_im

                next_w_re = w_re * wlen_re - w_im * wlen_im
                w_im = w_re * wlen_im + w_im * wlen_re
                w_re = next_w_re
            start += length
        length <<= 1

    if inverse:
        inv_n = 1.0 / float(n)
        for i in range(n):
            re[i] *= inv_n
            im[i] *= inv_n


class WavetableBank:
    """Precomputed band-limited mip-mapped wavetable bank."""

    __slots__ = (
        "_frame_len",
        "_frame_mask",
        "_mip_k_max",
        "_mip_tables",
        "_num_frames",
        "_num_levels",
    )

    def __init__(
        self,
        num_frames: int,
        frame_len: int,
        mip_k_max: Sequence[int],
        mip_tables: Sequence[float],
    ) -> None:
        nf = validate_strict_int("num_frames", num_frames)
        if nf < 1 or nf > MAX_FRAMES:
            raise SynthError.invalid_wavetable("num_frames must be in 1..=64")
        fl = validate_strict_int("frame_len", frame_len)
        if fl < MIN_FRAME_LEN or fl > MAX_FRAME_LEN or not _is_power_of_two(fl):
            raise SynthError.invalid_wavetable(
                "frame_len must be a power of two in 64..=4096"
            )
        if isinstance(
            mip_k_max, str | bytes | bytearray | memoryview
        ) or not isinstance(mip_k_max, Sequence):
            raise SynthError.invalid_wavetable("mip_k_max must be a sequence")
        if len(mip_k_max) < 1 or len(mip_k_max) > 16:
            raise SynthError.invalid_wavetable("mip_k_max length must be in 1..=16")
        clean_k_max = [validate_strict_int("mip_k_max", k) for k in mip_k_max]
        for k in clean_k_max:
            if k < 1 or k > fl:
                raise SynthError.invalid_wavetable("mip_k_max entry out of range")
        expected_len = len(clean_k_max) * nf * fl
        if isinstance(
            mip_tables, str | bytes | bytearray | memoryview
        ) or not isinstance(mip_tables, Sequence):
            raise SynthError.invalid_wavetable("mip_tables must be a sequence")
        if len(mip_tables) != expected_len:
            raise SynthError.invalid_wavetable(
                f"mip_tables length must equal {expected_len}"
            )
        clean_tables: list[float] = []
        for val in mip_tables:
            fv = safe_finite_float(val)
            if fv is None:
                raise SynthError.non_finite_input("mip_tables")
            clean_tables.append(flush_denormal(fv))

        self._num_frames: int = nf
        self._frame_len: int = fl
        self._frame_mask: int = fl - 1
        self._num_levels: int = len(clean_k_max)
        self._mip_k_max: list[int] = clean_k_max
        self._mip_tables: list[float] = clean_tables

    @classmethod
    def from_frames(cls, frames: Sequence[Sequence[float]]) -> WavetableBank:
        """Build a mip-mapped wavetable bank from raw time-domain frames."""
        if isinstance(frames, str | bytes | bytearray | memoryview) or not isinstance(
            frames, Sequence
        ):
            raise SynthError.invalid_wavetable("frames must be a sequence of frames")
        num_frames = len(frames)
        if num_frames == 0 or num_frames > MAX_FRAMES:
            raise SynthError.invalid_wavetable("frame count must be in 1..=64")

        first = frames[0]
        if isinstance(first, str | bytes | bytearray | memoryview) or not isinstance(
            first, Sequence
        ):
            raise SynthError.invalid_wavetable(
                "each wavetable frame must be a sequence"
            )
        frame_len = len(first)
        if (
            frame_len < MIN_FRAME_LEN
            or frame_len > MAX_FRAME_LEN
            or not _is_power_of_two(frame_len)
        ):
            raise SynthError.invalid_wavetable(
                "frame_len must be a power of two in 64..=4096"
            )

        clean_frames: list[list[float]] = []
        for frame in frames:
            if isinstance(
                frame, str | bytes | bytearray | memoryview
            ) or not isinstance(frame, Sequence):
                raise SynthError.invalid_wavetable(
                    "each wavetable frame must be a sequence"
                )
            if len(frame) != frame_len:
                raise SynthError.invalid_wavetable(
                    "all wavetable frames must have identical length"
                )
            clean_frame: list[float] = []
            for s in frame:
                if isinstance(s, bool) or not isinstance(s, int | float):
                    raise SynthError.non_finite_input("wavetable_sample")
                if isinstance(s, int) and abs(s) > _MAX_INT_FOR_FLOAT:
                    raise SynthError.invalid_wavetable(
                        "wavetable sample magnitude exceeds MAX_WAVETABLE_SAMPLE"
                    )
                fs = float(s)
                if not math.isfinite(fs):
                    raise SynthError.non_finite_input("wavetable_sample")
                if abs(fs) > MAX_WAVETABLE_SAMPLE:
                    raise SynthError.invalid_wavetable(
                        "wavetable sample magnitude exceeds MAX_WAVETABLE_SAMPLE"
                    )
                clean_frame.append(flush_denormal(fs))
            clean_frames.append(clean_frame)

        mip_k_max: list[int] = []
        k = frame_len // 2
        while k >= 1:
            mip_k_max.append(k)
            if k == 1:
                break
            k >>= 1

        num_levels = len(mip_k_max)
        total_samples = num_levels * num_frames * frame_len
        mip_tables = [0.0] * total_samples
        half_len = frame_len // 2

        for frame_idx, frame in enumerate(clean_frames):
            base_re = list(frame)
            base_im = [0.0] * frame_len
            fft_radix2(base_re, base_im, False)

            for lvl_idx, k_max in enumerate(mip_k_max):
                work_re = [0.0] * frame_len
                work_im = [0.0] * frame_len

                work_re[0] = base_re[0]
                work_im[0] = base_im[0]

                taper_start = (k_max * 7) // 8 if k_max >= 8 else (k_max + 1)
                for b in range(1, k_max + 1):
                    if b >= half_len:
                        gain = 1.0 if lvl_idx == 0 else 0.0
                    elif b >= taper_start:
                        span = float(k_max - taper_start + 1)
                        pos = float(b - taper_start) / span
                        gain = 0.5 * (1.0 + math.cos(_PI * pos))
                    else:
                        gain = 1.0

                    work_re[b] = base_re[b] * gain
                    work_im[b] = base_im[b] * gain
                    mirror = frame_len - b
                    if mirror != b:
                        work_re[mirror] = base_re[mirror] * gain
                        work_im[mirror] = base_im[mirror] * gain

                fft_radix2(work_re, work_im, True)

                offset = (lvl_idx * num_frames + frame_idx) * frame_len
                for i in range(frame_len):
                    if not math.isfinite(work_re[i]) or not math.isfinite(work_im[i]):
                        raise SynthError.non_finite_output()
                    mip_tables[offset + i] = flush_denormal(work_re[i])

        return cls(num_frames, frame_len, mip_k_max, mip_tables)

    @classmethod
    def basic_shapes(cls, frame_len: int = DEFAULT_FRAME_LEN) -> WavetableBank:
        """Construct the default 4-frame bank: Sine -> Triangle -> Saw -> Square."""
        if (
            isinstance(frame_len, bool)
            or not isinstance(frame_len, int)
            or frame_len < MIN_FRAME_LEN
            or frame_len > MAX_FRAME_LEN
            or not _is_power_of_two(frame_len)
        ):
            raise SynthError.invalid_wavetable(
                "frame_len must be a power of two in 64..=4096"
            )
        n = float(frame_len)
        sine: list[float] = []
        tri: list[float] = []
        saw: list[float] = []
        square: list[float] = []
        for i in range(frame_len):
            p = float(i) / n
            sine.append(math.sin(p * _TAU))
            if p < 0.25:
                tri.append(4.0 * p)
            elif p < 0.75:
                tri.append(2.0 - 4.0 * p)
            else:
                tri.append(4.0 * p - 4.0)
            saw.append(2.0 * p - 1.0)
            square.append(1.0 if p < 0.5 else -1.0)
        return cls.from_frames([sine, tri, saw, square])

    @classmethod
    def pwm_sweep(
        cls, num_frames: int, frame_len: int = DEFAULT_FRAME_LEN
    ) -> WavetableBank:
        """Construct a multi-frame PWM duty-cycle sweep bank (``1..=64`` frames)."""
        if (
            isinstance(num_frames, bool)
            or not isinstance(num_frames, int)
            or num_frames <= 0
            or num_frames > MAX_FRAMES
        ):
            raise SynthError.invalid_wavetable("frame count must be in 1..=64")
        if (
            isinstance(frame_len, bool)
            or not isinstance(frame_len, int)
            or frame_len < MIN_FRAME_LEN
            or frame_len > MAX_FRAME_LEN
            or not _is_power_of_two(frame_len)
        ):
            raise SynthError.invalid_wavetable(
                "frame_len must be a power of two in 64..=4096"
            )
        frames: list[list[float]] = []
        n = float(frame_len)
        for f in range(num_frames):
            t = 0.0 if num_frames == 1 else float(f) / float(num_frames - 1)
            duty = 0.5 - 0.45 * t
            frames.append(
                [1.0 if (float(i) / n) < duty else -1.0 for i in range(frame_len)]
            )
        return cls.from_frames(frames)

    @classmethod
    def harmonic_morph(
        cls, num_frames: int, frame_len: int = DEFAULT_FRAME_LEN
    ) -> WavetableBank:
        """Construct an evolving harmonic additive morph bank (``1..=64`` frames)."""
        if (
            isinstance(num_frames, bool)
            or not isinstance(num_frames, int)
            or num_frames <= 0
            or num_frames > MAX_FRAMES
        ):
            raise SynthError.invalid_wavetable("frame count must be in 1..=64")
        if (
            isinstance(frame_len, bool)
            or not isinstance(frame_len, int)
            or frame_len < MIN_FRAME_LEN
            or frame_len > MAX_FRAME_LEN
            or not _is_power_of_two(frame_len)
        ):
            raise SynthError.invalid_wavetable(
                "frame_len must be a power of two in 64..=4096"
            )
        max_h = min(frame_len // 4, 32)
        frames: list[list[float]] = []
        n = float(frame_len)
        for f in range(num_frames):
            morph = 0.0 if num_frames == 1 else float(f) / float(num_frames - 1)
            active_h = 1.0 + morph * float(max_h - 1)
            frame = [0.0] * frame_len
            norm = 0.0
            for h in range(1, max_h + 1):
                weight = max(0.0, min(1.0, active_h + 1.0 - float(h))) / float(h)
                if weight > 0.0:
                    norm += weight
                    for i in range(frame_len):
                        p = float(i) / n
                        frame[i] += weight * math.sin(_TAU * float(h) * p)
            if norm > 0.0:
                inv_norm = 1.0 / norm
                for i in range(frame_len):
                    frame[i] *= inv_norm
            frames.append(frame)
        return cls.from_frames(frames)

    def num_frames(self) -> int:
        """Number of wavetable frames (``1..=64``)."""
        return self._num_frames

    def frame_len(self) -> int:
        """Length of each wavetable frame (``64..=4096``, power of two)."""
        return self._frame_len

    def num_levels(self) -> int:
        """Number of precomputed mip levels."""
        return self._num_levels

    def level_max_harmonic(self, level: int) -> int | None:
        """Maximum harmonic retained in mip level ``level``."""
        if isinstance(level, bool) or not isinstance(level, int):
            return None
        if 0 <= level < self._num_levels:
            return self._mip_k_max[level]
        return None

    def read_mip_sample(self, level: int, frame_idx: int, sample_idx: int) -> float:
        """Read raw sample from precomputed mip level ``level`` and ``frame_idx``."""
        lvl_i = validate_strict_int("level", level)
        frm_i = validate_strict_int("frame_idx", frame_idx)
        idx_i = validate_strict_int("sample_idx", sample_idx)
        lvl = max(0, min(self._num_levels - 1, lvl_i))
        frm = max(0, min(self._num_frames - 1, frm_i))
        idx = idx_i & self._frame_mask
        return self._mip_tables[(lvl * self._num_frames + frm) * self._frame_len + idx]

    def _sample_frame_phase(
        self,
        level: int,
        frame_idx: int,
        phase: float,
        interp: SampleInterpolation,
    ) -> float:
        pos = wrap_phase(phase, 1.0) * float(self._frame_len)
        fl = math.floor(pos)
        i0 = int(fl) & self._frame_mask
        t = pos - fl
        base = (level * self._num_frames + frame_idx) * self._frame_len
        tables = self._mip_tables
        mask = self._frame_mask

        if interp == SampleInterpolation.LINEAR:
            i1 = (i0 + 1) & mask
            return convex_mix(tables[base + i0], tables[base + i1], t)

        im1 = (i0 + self._frame_len - 1) & mask
        i1 = (i0 + 1) & mask
        i2 = (i0 + 2) & mask
        ym1 = tables[base + im1]
        y0 = tables[base + i0]
        y1 = tables[base + i1]
        y2 = tables[base + i2]

        c0 = y0
        c1 = 0.5 * (y1 - ym1)
        c2 = ym1 - 2.5 * y0 + 2.0 * y1 - 0.5 * y2
        c3 = 0.5 * (y2 - ym1) + 1.5 * (y0 - y1)
        return flush_denormal(((c3 * t + c2) * t + c1) * t + c0)

    def _eval_level(
        self,
        lvl: int,
        f0: int,
        f1: int,
        f_frac: float,
        phase: float,
        interp: SampleInterpolation,
    ) -> float:
        s0 = self._sample_frame_phase(lvl, f0, phase, interp)
        if f1 == f0 or f_frac == 0.0:
            return s0
        s1 = self._sample_frame_phase(lvl, f1, phase, interp)
        return convex_mix(s0, s1, f_frac)

    def sample_bandlimited(
        self,
        wt_pos: float,
        phase: float,
        freq_hz: float,
        sample_rate_hz: float,
        interp: SampleInterpolation,
    ) -> float:
        """Evaluate the band-limited mip-mapped wavetable at ``(wt_pos, phase)``."""
        if not isinstance(interp, SampleInterpolation):
            raise SynthError.invalid_parameter("interpolation")
        f_wt = safe_finite_float(wt_pos)
        f_ph = safe_finite_float(phase)
        f_hz = safe_finite_float(freq_hz)
        f_sr = safe_finite_float(sample_rate_hz)
        if (
            f_hz is None
            or f_sr is None
            or f_hz <= 0.0
            or f_sr <= 0.0
            or f_hz >= 0.495 * f_sr
        ):
            return 0.0
        ph_clean = 0.0 if f_ph is None else f_ph

        nyquist_k = max(1.0, 0.49 * f_sr / f_hz)
        chosen_lvl = self._num_levels - 1
        for lvl_idx, k_max in enumerate(self._mip_k_max):
            if float(k_max) <= nyquist_k:
                chosen_lvl = lvl_idx
                break

        wt_clamped = 0.0 if f_wt is None else max(0.0, min(1.0, f_wt))
        f_pos = wt_clamped * float(self._num_frames - 1)
        f0 = int(math.floor(f_pos))
        f1 = min(self._num_frames - 1, f0 + 1)
        f_frac = f_pos - float(f0)

        s_fine = self._eval_level(chosen_lvl, f0, f1, f_frac, ph_clean, interp)
        if chosen_lvl + 1 < self._num_levels:
            k_lvl = float(self._mip_k_max[chosen_lvl])
            alpha = max(0.0, min(1.0, nyquist_k / k_lvl - 1.0))
            s_coarse = self._eval_level(
                chosen_lvl + 1, f0, f1, f_frac, ph_clean, interp
            )
            return convex_mix(s_coarse, s_fine, alpha)
        return s_fine


@dataclass(slots=True)
class WavetableConfig:
    """Configuration for the wavetable oscillator + unison + shapers."""

    wt_pos: float = 0.35
    interpolation: SampleInterpolation = SampleInterpolation.CUBIC_HERMITE
    unison_voices: int = 1
    unison_detune_cents: float = 12.0
    stereo_spread: float = 0.5
    phase_distortion: float = 0.0
    wavefold_drive: float = 1.0
    wavefold_mix: float = 0.0
    spectral_tilt: float = 0.0
    _validated: bool = field(default=False, init=False, repr=False, compare=False)

    def validate(self) -> WavetableConfig:
        """Validate all wavetable oscillator and shaper parameters."""
        if not isinstance(self.interpolation, SampleInterpolation):
            raise SynthError.invalid_parameter("interpolation")
        if (
            isinstance(self.unison_voices, bool)
            or not isinstance(self.unison_voices, int)
            or self.unison_voices <= 0
            or self.unison_voices > MAX_UNISON
        ):
            raise SynthError.invalid_parameter("unison_voices")
        clean = WavetableConfig(
            wt_pos=validate_unit("wt_pos", self.wt_pos),
            interpolation=self.interpolation,
            unison_voices=self.unison_voices,
            unison_detune_cents=validate_range(
                "unison_detune_cents",
                self.unison_detune_cents,
                0.0,
                MAX_UNISON_DETUNE_CENTS,
            ),
            stereo_spread=validate_unit("stereo_spread", self.stereo_spread),
            phase_distortion=validate_unit("phase_distortion", self.phase_distortion),
            wavefold_drive=validate_range(
                "wavefold_drive", self.wavefold_drive, 1.0, MAX_WAVEFOLD_DRIVE
            ),
            wavefold_mix=validate_unit("wavefold_mix", self.wavefold_mix),
            spectral_tilt=validate_bipolar("spectral_tilt", self.spectral_tilt),
        )
        clean._validated = True
        return clean


def warp_phase_distortion(phase: float, pd_amount: float) -> float:
    """Apply Casio CZ-style continuous phase distortion in ``[0.0, 1.0)``."""
    fp = safe_finite_float(phase)
    fpd = safe_finite_float(pd_amount)
    p = wrap_phase(fp, 1.0) if fp is not None else 0.0
    pd = max(0.0, min(1.0, fpd)) if fpd is not None else 0.0
    if pd == 0.0:
        return p
    pivot = 0.5 - 0.45 * pd
    out = (
        0.5 * (p / pivot)
        if p < pivot
        else 0.5 + 0.5 * ((p - pivot) / (1.0 - pivot))
    )
    return 0.0 if out == 0.0 else out


def apply_wavefolder(x: float, drive: float, mix: float) -> float:
    """Apply O(1) bounded sinusoidal wavefolder."""
    fx = safe_finite_float(x)
    fm = safe_finite_float(mix)
    fd = safe_finite_float(drive)
    xc = max(-4.0, min(4.0, fx)) if fx is not None else 0.0
    m = max(0.0, min(1.0, fm)) if fm is not None else 0.0
    if m == 0.0:
        return flush_denormal(xc)
    d = max(1.0, min(MAX_WAVEFOLD_DRIVE, fd)) if fd is not None else 1.0
    folded = math.sin(xc * d * _FRAC_PI_2)
    return convex_mix(xc, folded, m)


class WavetableVoiceState:
    """Per-voice wavetable oscillator state."""

    __slots__ = (
        "_phases",
        "_sample_rate_hz",
        "_tilt_alpha",
        "_tilt_lp_l",
        "_tilt_lp_r",
    )

    def __init__(self, sample_rate_hz: float) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        self._sample_rate_hz: float = sr
        self._phases: list[float] = [0.0] * MAX_UNISON
        self._tilt_lp_l: float = 0.0
        self._tilt_lp_r: float = 0.0
        self._tilt_alpha: float = self._compute_tilt_alpha(sr)

    @staticmethod
    def _compute_tilt_alpha(sr: float) -> float:
        w = max(1.0e-4, min(1.5, _TAU * 1_000.0 / sr))
        return max(1.0e-6, min(0.999, 1.0 - math.exp(-w)))

    def clone(self) -> WavetableVoiceState:
        """Create an independent copy for transactional staging."""
        copy = WavetableVoiceState.__new__(WavetableVoiceState)
        copy._sample_rate_hz = self._sample_rate_hz
        copy._phases = list(self._phases)
        copy._tilt_lp_l = self._tilt_lp_l
        copy._tilt_lp_r = self._tilt_lp_r
        copy._tilt_alpha = self._tilt_alpha
        return copy

    def copy_from(self, other: WavetableVoiceState) -> None:
        """Copy state from ``other`` into ``self``."""
        if not isinstance(other, WavetableVoiceState):
            raise SynthError.invalid_parameter("wavetable_voice_state")
        self._sample_rate_hz = other._sample_rate_hz
        self._phases[:] = other._phases
        self._tilt_lp_l = other._tilt_lp_l
        self._tilt_lp_r = other._tilt_lp_r
        self._tilt_alpha = other._tilt_alpha

    def set_sample_rate(self, sample_rate_hz: float) -> None:
        """Update sample rate and recompute crossover coefficient."""
        sr = validate_sample_rate(sample_rate_hz)
        self._sample_rate_hz = sr
        self._tilt_alpha = self._compute_tilt_alpha(sr)

    def note_on(self, unison_voices: int) -> None:
        """Trigger note-on with deterministic spread initial phases across unison."""
        uni = validate_strict_int("unison_voices", unison_voices)
        n = max(1, min(MAX_UNISON, uni))
        for i in range(MAX_UNISON):
            self._phases[i] = 0.0 if n == 1 else float(i) / float(n)
        self._tilt_lp_l = 0.0
        self._tilt_lp_r = 0.0

    def reset(self) -> None:
        """Reset all unison phases and filter states."""
        for i in range(MAX_UNISON):
            self._phases[i] = 0.0
        self._tilt_lp_l = 0.0
        self._tilt_lp_r = 0.0

    def process_sample(
        self,
        bank: WavetableBank,
        cfg: WavetableConfig,
        note_hz: float,
        wt_pos_offset: float,
    ) -> tuple[float, float]:
        """Render one stereo ``(left, right)`` wavetable sample."""
        if not isinstance(bank, WavetableBank):
            raise SynthError.invalid_wavetable("expected WavetableBank")
        if not isinstance(cfg, WavetableConfig):
            raise SynthError.invalid_parameter("wavetable_config")
        if not cfg._validated:
            cfg = cfg.validate()
        sr = self._sample_rate_hz
        f_note = safe_finite_float(note_hz)
        base_hz = f_note if (f_note is not None and f_note > 0.0) else 0.0
        n_uni = max(1, min(MAX_UNISON, cfg.unison_voices))
        f_off = safe_finite_float(wt_pos_offset)
        offset_clean = f_off if f_off is not None else 0.0
        wt_pos = max(0.0, min(1.0, cfg.wt_pos + offset_clean))
        spread = max(0.0, min(1.0, cfg.stereo_spread))
        detune_cents = max(
            0.0, min(MAX_UNISON_DETUNE_CENTS, cfg.unison_detune_cents)
        )

        sum_l = 0.0
        sum_r = 0.0

        for u in range(n_uni):
            norm_offset = 0.0 if n_uni == 1 else (float(u) / float(n_uni - 1) - 0.5)
            cents = norm_offset * detune_cents
            freq_u = base_hz * (2.0 ** (cents / 1200.0))

            phase_u = self._phases[u]
            warped_phase = warp_phase_distortion(phase_u, cfg.phase_distortion)
            raw = bank.sample_bandlimited(
                wt_pos, warped_phase, freq_u, sr, cfg.interpolation
            )
            shaped = apply_wavefolder(raw, cfg.wavefold_drive, cfg.wavefold_mix)

            if math.isfinite(freq_u) and 0.0 < freq_u < 0.495 * sr:
                phase_inc = freq_u / sr
            else:
                phase_inc = 0.0
            self._phases[u] = wrap_phase(phase_u + phase_inc, 1.0)

            pan = max(-1.0, min(1.0, norm_offset * 2.0 * spread))
            theta = (pan + 1.0) * 0.25 * _PI
            sum_l += shaped * math.cos(theta)
            sum_r += shaped * math.sin(theta)

        norm_uni = 1.0 / float(n_uni)
        mono_norm = _SQRT_2 if n_uni == 1 else 1.0
        pre_l = flush_denormal(sum_l * norm_uni * mono_norm)
        pre_r = flush_denormal(sum_r * norm_uni * mono_norm)

        tilt = max(-1.0, min(1.0, cfg.spectral_tilt))
        if tilt == 0.0:
            return (pre_l, pre_r)

        a = self._tilt_alpha
        self._tilt_lp_l = flush_denormal(
            self._tilt_lp_l + a * (pre_l - self._tilt_lp_l)
        )
        self._tilt_lp_r = flush_denormal(
            self._tilt_lp_r + a * (pre_r - self._tilt_lp_r)
        )

        hp_l = pre_l - self._tilt_lp_l
        hp_r = pre_r - self._tilt_lp_r

        out_l = flush_denormal(pre_l + tilt * (hp_l - self._tilt_lp_l) * 0.5)
        out_r = flush_denormal(pre_r + tilt * (hp_r - self._tilt_lp_r) * 0.5)
        return (out_l, out_r)


def default_frame_len() -> int:
    """Default wavetable frame length re-export."""
    return DEFAULT_FRAME_LEN
