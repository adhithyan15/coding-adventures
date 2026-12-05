"""Granular cloud synthesizer (``GranularSynth``, ``GrainWindow``).

Features:
- Bounded grain pool (``MAX_GRAINS = 128``) and bounded mono source buffer
  (``MAX_SOURCE_SAMPLES = 16_777_216``) (**CWE-400**).
- Selectable ``GrainWindow`` (``Hann``, ``Tukey``, ``Gaussian``) and
  ``GrainInterpolation`` (``Linear``, overflow-safe 4-point ``CubicHermite``).
- Deterministic ``SplitMix64`` position, pitch, and stereo pan spray.
- Equal-power stereo output with overlap normalization (``max(window_sum, 1.0)``),
  FTZ denormal flushing (``1e-30``), and strict transactional ``render_block``.
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field
from enum import Enum

from synth_physical_granular.error import (
    F64_MAX,
    MAX_GRAIN_DENSITY_HZ,
    MAX_GRAIN_DURATION_MS,
    MAX_GRAIN_GAIN,
    MAX_GRAINS,
    MAX_PITCH_RATIO,
    MAX_PITCH_SPRAY_SEMITONES,
    MAX_SOURCE_SAMPLES,
    MIN_GRAIN_DURATION_MS,
    MIN_PITCH_RATIO,
    U64_MAX,
    SplitMix64,
    SynthError,
    _to_finite_float_raw,
    convex_mix,
    flush_coeff,
    flush_denormal,
    hermite_interp,
    validate_block_frames,
    validate_int_range,
    validate_mutable_float_list,
    validate_positive_bounded,
    validate_range,
    validate_sample_rate,
)

_MIN_GAUSSIAN_SIGMA: float = 0.05
_MAX_GAUSSIAN_SIGMA: float = 1.0


class GrainWindow:
    """Base type for grain envelope window shapes."""

    __slots__ = ()

    Hann: type[GrainWindowHann]
    Tukey: type[GrainWindowTukey]
    Gaussian: type[GrainWindowGaussian]
    HANN: GrainWindowHann

    def validate(self) -> None:
        """Validate window parameters."""
        raise SynthError.out_of_range(
            "window", "GrainWindow base class cannot be used directly"
        )

    def eval(self, u: float) -> float:
        """Evaluate window weight in ``[0.0, 1.0]`` at phase ``u in [0.0, 1.0]``."""
        raise SynthError.out_of_range(
            "window", "GrainWindow base class cannot be used directly"
        )


@dataclass(frozen=True, slots=True)
class GrainWindowHann(GrainWindow):
    """Raised-cosine Hann window ``0.5 * (1 - cos(2*pi*u))``."""

    def validate(self) -> None:
        """Validate Hann window (always valid)."""
        return None

    def eval(self, u: float) -> float:
        """Evaluate Hann window at phase ``u in [0.0, 1.0]``."""
        fu = _to_finite_float_raw("u", u)
        t = min(max(fu, 0.0), 1.0)
        w = 0.5 * (1.0 - math.cos(math.tau * t))
        return flush_coeff(min(max(w, 0.0), 1.0))


@dataclass(frozen=True, slots=True)
class GrainWindowTukey(GrainWindow):
    """Tapered-cosine Tukey window with taper ratio ``alpha in [0.0, 1.0]``."""

    alpha: float = 0.5

    def __post_init__(self) -> None:
        object.__setattr__(
            self, "alpha", validate_range("tukey_alpha", self.alpha, 0.0, 1.0)
        )

    def validate(self) -> None:
        """Validate Tukey taper ratio ``alpha in [0.0, 1.0]``."""
        validate_range("tukey_alpha", self.alpha, 0.0, 1.0)

    def eval(self, u: float) -> float:
        """Evaluate Tukey window at phase ``u in [0.0, 1.0]``."""
        fu = _to_finite_float_raw("u", u)
        t = min(max(fu, 0.0), 1.0)
        alpha = validate_range("tukey_alpha", self.alpha, 0.0, 1.0)
        if alpha <= 0.0:
            w = 1.0
        elif t < 0.5 * alpha:
            w = 0.5 * (1.0 - math.cos(math.tau * t / alpha))
        elif t <= 1.0 - 0.5 * alpha:
            w = 1.0
        else:
            w = 0.5 * (1.0 - math.cos(math.tau * (1.0 - t) / alpha))
        return flush_coeff(min(max(w, 0.0), 1.0))


@dataclass(frozen=True, slots=True)
class GrainWindowGaussian(GrainWindow):
    """Gaussian bell window with normalized width ``sigma in [0.05, 1.0]``."""

    sigma: float = 0.25

    def __post_init__(self) -> None:
        object.__setattr__(
            self,
            "sigma",
            validate_positive_bounded(
                "gaussian_sigma",
                self.sigma,
                _MIN_GAUSSIAN_SIGMA,
                _MAX_GAUSSIAN_SIGMA,
            ),
        )

    def validate(self) -> None:
        """Validate Gaussian ``sigma in [0.05, 1.0]``."""
        validate_positive_bounded(
            "gaussian_sigma",
            self.sigma,
            _MIN_GAUSSIAN_SIGMA,
            _MAX_GAUSSIAN_SIGMA,
        )

    def eval(self, u: float) -> float:
        """Evaluate Gaussian window at phase ``u in [0.0, 1.0]``."""
        fu = _to_finite_float_raw("u", u)
        t = min(max(fu, 0.0), 1.0)
        sigma = validate_positive_bounded(
            "gaussian_sigma",
            self.sigma,
            _MIN_GAUSSIAN_SIGMA,
            _MAX_GAUSSIAN_SIGMA,
        )
        z = (t - 0.5) / sigma
        w = math.exp(-0.5 * z * z)
        return flush_coeff(min(max(w, 0.0), 1.0))


GrainWindow.Hann = GrainWindowHann
GrainWindow.Tukey = GrainWindowTukey
GrainWindow.Gaussian = GrainWindowGaussian
GrainWindow.HANN = GrainWindowHann()


class GrainInterpolation(Enum):
    """Source waveform interpolation mode for grain playback."""

    LINEAR = "Linear"
    CUBIC_HERMITE = "CubicHermite"


@dataclass(frozen=True, slots=True)
class GranularConfig:
    """Configuration for ``GranularSynth``."""

    window: GrainWindow = field(default_factory=GrainWindowHann)
    interpolation: GrainInterpolation = GrainInterpolation.CUBIC_HERMITE
    position: float = 0.5
    grain_duration_ms: float = 40.0
    density_hz: float = 40.0
    pitch_ratio: float = 1.0
    position_spray: float = 0.05
    pitch_spray_semitones: float = 0.0
    pan: float = 0.0
    pan_spray: float = 0.1
    gain: float = 1.0
    max_grains: int = MAX_GRAINS
    seed: int = 0x5EED_C10D_0000_0001


@dataclass(slots=True)
class _ActiveGrain:
    read_pos: float
    pitch_ratio: float
    age: int
    duration_samples: int
    left_gain: float
    right_gain: float

    def clone(self) -> _ActiveGrain:
        return _ActiveGrain(
            read_pos=self.read_pos,
            pitch_ratio=self.pitch_ratio,
            age=self.age,
            duration_samples=self.duration_samples,
            left_gain=self.left_gain,
            right_gain=self.right_gain,
        )


def _validate_source(source: list[float] | tuple[float, ...]) -> list[float]:
    if not isinstance(source, list | tuple):
        raise SynthError.shape_mismatch("source must be a list or tuple")
    if len(source) == 0:
        raise SynthError.zero_dimension("source")
    if len(source) > MAX_SOURCE_SAMPLES:
        raise SynthError.limit_exceeded(
            "MAX_SOURCE_SAMPLES", len(source), MAX_SOURCE_SAMPLES
        )
    src_copy = list(source)
    return [flush_coeff(_to_finite_float_raw("source", s)) for s in src_copy]


def _validate_config(
    sample_rate_hz: float, config: GranularConfig
) -> tuple[GranularConfig, int]:
    if not isinstance(config, GranularConfig):
        raise SynthError.out_of_range("config", "expected GranularConfig")
    if not isinstance(config.window, GrainWindow):
        raise SynthError.out_of_range("window", "expected GrainWindow")
    if not isinstance(config.interpolation, GrainInterpolation):
        raise SynthError.out_of_range("interpolation", "invalid GrainInterpolation")
    config.window.validate()

    pos = validate_range("position", config.position, 0.0, 1.0)
    dur_ms = validate_positive_bounded(
        "grain_duration_ms",
        config.grain_duration_ms,
        MIN_GRAIN_DURATION_MS,
        MAX_GRAIN_DURATION_MS,
    )
    density = validate_range(
        "density_hz", config.density_hz, 0.0, MAX_GRAIN_DENSITY_HZ
    )
    pitch_ratio = validate_positive_bounded(
        "pitch_ratio", config.pitch_ratio, MIN_PITCH_RATIO, MAX_PITCH_RATIO
    )
    pos_spray = validate_range("position_spray", config.position_spray, 0.0, 1.0)
    pitch_spray = validate_range(
        "pitch_spray_semitones",
        config.pitch_spray_semitones,
        0.0,
        MAX_PITCH_SPRAY_SEMITONES,
    )
    pan = validate_range("pan", config.pan, -1.0, 1.0)
    pan_spray = validate_range("pan_spray", config.pan_spray, 0.0, 1.0)
    gain = validate_range("gain", config.gain, 0.0, MAX_GRAIN_GAIN)

    if isinstance(config.max_grains, bool) or not isinstance(config.max_grains, int):
        raise SynthError.out_of_range("max_grains", "must be an integer")
    if config.max_grains < 0:
        raise SynthError.out_of_range(
            "max_grains", f"{config.max_grains} must be >= 1"
        )
    if config.max_grains == 0:
        raise SynthError.zero_dimension("max_grains")
    if config.max_grains > MAX_GRAINS:
        raise SynthError.limit_exceeded(
            "MAX_GRAINS", config.max_grains, MAX_GRAINS
        )

    seed = validate_int_range("seed", config.seed, 0, U64_MAX)

    raw_dur = (dur_ms * 0.001) * sample_rate_hz
    if not math.isfinite(raw_dur):
        raise SynthError.checked_overflow("grain_duration_samples")
    dur_samples = round(raw_dur)
    if dur_samples > U64_MAX:
        raise SynthError.checked_overflow("grain_duration_samples")

    clean_cfg = GranularConfig(
        window=config.window,
        interpolation=config.interpolation,
        position=pos,
        grain_duration_ms=dur_ms,
        density_hz=density,
        pitch_ratio=pitch_ratio,
        position_spray=pos_spray,
        pitch_spray_semitones=pitch_spray,
        pan=pan,
        pan_spray=pan_spray,
        gain=gain,
        max_grains=config.max_grains,
        seed=seed,
    )
    return clean_cfg, max(dur_samples, 1)


def _equal_power_pan(pan: float, gain: float) -> tuple[float, float]:
    theta = (min(max(pan, -1.0), 1.0) + 1.0) * 0.25 * math.pi
    return (
        flush_coeff(gain * math.cos(theta)),
        flush_coeff(gain * math.sin(theta)),
    )


def _spawn_grain_from_rng(
    config: GranularConfig,
    source_len: int,
    duration_samples: int,
    rng: SplitMix64,
) -> _ActiveGrain:
    norm_pos = min(
        max(config.position + rng.next_bipolar() * config.position_spray, 0.0),
        1.0,
    )
    read_pos = norm_pos * float(max(source_len - 1, 0))
    pitch_st = rng.next_bipolar() * config.pitch_spray_semitones
    grain_pitch = min(
        max(config.pitch_ratio * (2.0 ** (pitch_st / 12.0)), MIN_PITCH_RATIO * 0.25),
        MAX_PITCH_RATIO * 4.0,
    )
    grain_pan = min(
        max(config.pan + rng.next_bipolar() * config.pan_spray, -1.0), 1.0
    )
    left_gain, right_gain = _equal_power_pan(grain_pan, config.gain)
    return _ActiveGrain(
        read_pos=read_pos,
        pitch_ratio=grain_pitch,
        age=0,
        duration_samples=duration_samples,
        left_gain=left_gain,
        right_gain=right_gain,
    )


def _read_source_interpolated(
    source: list[float],
    pos: float,
    interp: GrainInterpolation,
) -> float:
    last = len(source) - 1
    if last == 0:
        return flush_denormal(source[0])
    clamped = min(max(pos, 0.0), float(last))
    idx = int(math.floor(clamped))
    frac = clamped - float(idx)
    if frac == 0.0:
        return flush_denormal(source[idx])
    if interp is GrainInterpolation.LINEAR:
        y0 = source[idx]
        y1 = source[min(idx + 1, last)]
        return convex_mix(y0, y1, frac)
    ym1 = source[max(idx - 1, 0)]
    y0 = source[idx]
    y1 = source[min(idx + 1, last)]
    y2 = source[min(idx + 2, last)]
    return hermite_interp(ym1, y0, y1, y2, frac)


def _scale_back_extreme(scaled: float, abs_weight: float) -> float:
    if not math.isfinite(scaled):
        raise SynthError.non_finite_output()
    quarter_max = F64_MAX * 0.25
    if abs(scaled) > quarter_max:
        if abs_weight <= 1.0 + 1.0e-12:
            saturated = F64_MAX if math.copysign(1.0, scaled) > 0.0 else -F64_MAX
            return flush_denormal(saturated)
        raise SynthError.non_finite_output()
    return flush_denormal(scaled * 4.0)


_DEFAULT_GRANULAR_CONFIG = GranularConfig()


class GranularSynth:
    """Stereo granular cloud synthesizer (``MAX_GRAINS = 128``)."""

    __slots__ = (
        "_sample_rate_hz",
        "_source",
        "_config",
        "_grain_duration_samples",
        "_grains",
        "_rng",
        "_spawn_phase",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        source: list[float] | tuple[float, ...],
        config: GranularConfig = _DEFAULT_GRANULAR_CONFIG,
    ) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        clean_source = _validate_source(source)
        clean_cfg, grain_dur_samples = _validate_config(sr, config)
        self._sample_rate_hz: float = sr
        self._source: list[float] = clean_source
        self._config: GranularConfig = clean_cfg
        self._grain_duration_samples: int = grain_dur_samples
        self._grains: list[_ActiveGrain] = []
        self._rng: SplitMix64 = SplitMix64(clean_cfg.seed)
        self._spawn_phase: float = 1.0

    @property
    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hz."""
        return self._sample_rate_hz

    @property
    def source_len(self) -> int:
        """Number of samples in the mono source buffer."""
        return len(self._source)

    @property
    def active_grain_count(self) -> int:
        """Current number of active grains in the pool."""
        return len(self._grains)

    @property
    def config(self) -> GranularConfig:
        """Current validated granular configuration."""
        return self._config

    def clone(self) -> GranularSynth:
        """Return an independent deep copy of this granular synthesizer."""
        copy_obj = GranularSynth.__new__(GranularSynth)
        copy_obj._sample_rate_hz = self._sample_rate_hz
        copy_obj._source = self._source.copy()
        copy_obj._config = self._config
        copy_obj._grain_duration_samples = self._grain_duration_samples
        copy_obj._grains = [g.clone() for g in self._grains]
        copy_obj._rng = self._rng.clone()
        copy_obj._spawn_phase = self._spawn_phase
        return copy_obj

    def set_source(self, source: list[float] | tuple[float, ...]) -> None:
        """Replace the mono source buffer atomically, resetting active grains."""
        clean_source = _validate_source(source)
        self._source = clean_source
        self._grains.clear()

    def set_config(self, config: GranularConfig) -> None:
        """Update granular configuration atomically without losing state on error."""
        clean_cfg, dur_samples = _validate_config(self._sample_rate_hz, config)
        self._config = clean_cfg
        self._grain_duration_samples = dur_samples
        if len(self._grains) > clean_cfg.max_grains:
            del self._grains[clean_cfg.max_grains :]

    def reset(self) -> None:
        """Reset active grains and re-seed deterministic ``SplitMix64`` generator."""
        self._grains.clear()
        self._rng = SplitMix64(self._config.seed)
        self._spawn_phase = 1.0

    def trigger_grain(
        self,
        position: float,
        pitch_ratio: float,
        pan: float,
        gain: float,
    ) -> None:
        """Manually schedule a single grain into the bounded pool."""
        pos = validate_range("position", position, 0.0, 1.0)
        pitch = validate_positive_bounded(
            "pitch_ratio", pitch_ratio, MIN_PITCH_RATIO, MAX_PITCH_RATIO
        )
        pan_v = validate_range("pan", pan, -1.0, 1.0)
        gain_v = validate_range("gain", gain, 0.0, MAX_GRAIN_GAIN)
        if len(self._grains) >= self._config.max_grains:
            raise SynthError.limit_exceeded(
                "MAX_GRAINS", len(self._grains) + 1, self._config.max_grains
            )
        read_pos = pos * float(max(len(self._source) - 1, 0))
        left_gain, right_gain = _equal_power_pan(pan_v, gain_v)
        self._grains.append(
            _ActiveGrain(
                read_pos=read_pos,
                pitch_ratio=pitch,
                age=0,
                duration_samples=self._grain_duration_samples,
                left_gain=left_gain,
                right_gain=right_gain,
            )
        )

    def render_block(self, left: list[float], right: list[float]) -> None:
        """Render ``len(left)`` stereo frames with overlap normalization and FTZ."""
        l_buf = validate_mutable_float_list("left", left)
        r_buf = validate_mutable_float_list("right", right)
        if len(l_buf) != len(r_buf):
            raise SynthError.shape_mismatch(
                f"left len {len(l_buf)} != right len {len(r_buf)}"
            )
        frames = validate_block_frames(len(l_buf))
        if frames == 0:
            return
        if l_buf is r_buf:
            raise SynthError.shape_mismatch(
                "left and right buffers must not alias"
            )

        grains = [g.clone() for g in self._grains]
        rng = self._rng.clone()
        spawn_phase = self._spawn_phase
        out_l: list[float] = []
        out_r: list[float] = []

        phase_inc = self._config.density_hz / self._sample_rate_hz
        source_len = len(self._source)

        for _ in range(frames):
            if self._config.density_hz > 0.0:
                spawn_phase += phase_inc
                spawned_this_frame = 0
                while (
                    spawn_phase >= 1.0
                    and spawned_this_frame < self._config.max_grains
                ):
                    spawn_phase -= 1.0
                    spawned_this_frame += 1
                    if len(grains) < self._config.max_grains:
                        grains.append(
                            _spawn_grain_from_rng(
                                self._config,
                                source_len,
                                self._grain_duration_samples,
                                rng,
                            )
                        )
                    else:
                        spawn_phase = spawn_phase - math.floor(spawn_phase)
                        break
                if spawn_phase >= 1.0:
                    spawn_phase = spawn_phase - math.floor(spawn_phase)

            contributions: list[tuple[float, float, float, float]] = []
            window_sum = 0.0

            for g in grains:
                if g.duration_samples > 1:
                    u = float(g.age) / float(g.duration_samples - 1)
                else:
                    u = 0.5
                w = self._config.window.eval(u)
                if w > 0.0:
                    s = _read_source_interpolated(
                        self._source, g.read_pos, self._config.interpolation
                    )
                    window_sum += w
                    contributions.append((w, s, g.left_gain, g.right_gain))
                g.age += 1
                g.read_pos += g.pitch_ratio

            grains = [g for g in grains if g.age < g.duration_samples]

            norm = window_sum if window_sum > 1.0 else 1.0
            any_extreme = any(abs(s) > 1.0e290 for _, s, _, _ in contributions)
            if any_extreme:
                sl_scaled = 0.0
                sr_scaled = 0.0
                abs_weight_l = 0.0
                abs_weight_r = 0.0
                for w, s, lg, rg in contributions:
                    weight = w / norm
                    wl = weight * lg
                    wr = weight * rg
                    abs_weight_l += abs(wl)
                    abs_weight_r += abs(wr)
                    sl_scaled += wl * (s * 0.25)
                    sr_scaled += wr * (s * 0.25)
                sum_l = _scale_back_extreme(sl_scaled, abs_weight_l)
                sum_r = _scale_back_extreme(sr_scaled, abs_weight_r)
            else:
                sl = 0.0
                sr = 0.0
                for w, s, lg, rg in contributions:
                    weight = w / norm
                    sl = flush_denormal(sl + (weight * lg) * s)
                    sr = flush_denormal(sr + (weight * rg) * s)
                sum_l = sl
                sum_r = sr
            out_l.append(sum_l)
            out_r.append(sum_r)

        self._grains = grains
        self._rng = rng
        self._spawn_phase = spawn_phase
        l_buf[:] = out_l
        r_buf[:] = out_r

    def render_stereo(
        self, channels: list[list[float]] | tuple[list[float], ...]
    ) -> None:
        """Convenience stereo buffer wrapper over ``render_block``."""
        if not isinstance(channels, list | tuple) or len(channels) != 2:
            actual = len(channels) if isinstance(channels, list | tuple) else 0
            raise SynthError.shape_mismatch(
                f"expected 2 stereo channels, got {actual}"
            )
        self.render_block(channels[0], channels[1])
