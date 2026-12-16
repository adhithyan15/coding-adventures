"""Passive coupled-form modal resonators, Helmholtz cavity, and excitation (`IND04`).

Every modal resonator uses a 2D state-space rotation form::

    u[n+1] = r * (cos(w) * u[n] - sin(w) * v[n]) + g * x[n]
    v[n+1] = r * (sin(w) * u[n] + cos(w) * v[n])

Because the rotation matrix ``R(w)`` is orthogonal (``||R(w)||_2 = 1``), the
poles remain strictly inside the unit circle (``|p| = r <= MAX_POLE_RADIUS < 1``)
even during continuous heel-pressure *meend* or *gumki* frequency modulation.
"""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import dataclass

from indian_percussion.error import (
    MAX_BEND_CENTS,
    MAX_DECAY_SECONDS,
    MAX_POLE_RADIUS,
    U64_MAX,
    PercussionError,
    cents_to_ratio,
    clamp_derived_freq_hz,
    clamp_float,
    flush_denormal_unchecked,
    validate_coupling,
    validate_finite,
    validate_frequency_hz,
    validate_mode_count,
    validate_pole_radius,
    validate_positive_range_finite,
    validate_range_finite,
    validate_sample_rate,
    validate_u64,
    validate_unit,
)

_FRAC_PI_2: float = math.pi * 0.5


class SplitMix64:
    """Deterministic SplitMix64 PRNG (zero ambient entropy, stdlib-only)."""

    __slots__ = ("_state",)

    def __init__(self, seed: int) -> None:
        self._state: int = validate_u64("seed", seed)

    def clone(self) -> SplitMix64:
        """Return an independent copy of this PRNG."""
        return SplitMix64(self._state)

    def next_u64(self) -> int:
        """Advance and return the next uniformly distributed unsigned 64-bit int."""
        self._state = (self._state + 0x9E37_79B9_7F4A_7C15) & U64_MAX
        z = self._state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & U64_MAX
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & U64_MAX
        return z ^ (z >> 31)

    def next_bipolar(self) -> float:
        """Return a deterministic sample in ``[-1.0, 1.0]``."""
        unit = (self.next_u64() >> 11) / float(1 << 53)
        return flush_denormal_unchecked(unit * 2.0 - 1.0)

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, SplitMix64):
            return NotImplemented
        return self._state == other._state

    def __repr__(self) -> str:
        return f"SplitMix64(state={self._state:#x})"


@dataclass(frozen=True, slots=True)
class ModeSpec:
    """Static modal partial specification relative to a drum head's fundamental."""

    ratio: float
    gain: float
    decay_seconds: float

    def validate(self) -> ModeSpec:
        """Validate and canonicalize stored fields (subnormals -> ``+0.0``)."""
        ratio = validate_positive_range_finite("mode.ratio", self.ratio, 0.05, 64.0)
        gain = validate_range_finite("mode.gain", self.gain, 0.0, 4.0)
        decay_seconds = validate_positive_range_finite(
            "mode.decay_seconds",
            self.decay_seconds,
            1.0e-4,
            MAX_DECAY_SECONDS,
        )
        return ModeSpec(ratio=ratio, gain=gain, decay_seconds=decay_seconds)


class ModalResonator:
    """Passive 2D coupled-form modal resonator (``|p| <= MAX_POLE_RADIUS < 1``)."""

    __slots__ = (
        "_sample_rate_hz",
        "_base_freq_hz",
        "_current_freq_hz",
        "_base_decay_seconds",
        "_pole_radius",
        "_cos_w",
        "_sin_w",
        "_gain",
        "_weight",
        "_u",
        "_v",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        freq_hz: float,
        decay_seconds: float,
        gain: float,
    ) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        valid_freq = validate_frequency_hz("freq_hz", freq_hz, sr)
        decay = validate_positive_range_finite(
            "decay_seconds", decay_seconds, 1.0e-4, MAX_DECAY_SECONDS
        )
        g = validate_range_finite("gain", gain, 0.0, 4.0)
        pole_radius = self._compute_pole_radius(sr, decay)
        omega = math.tau * valid_freq / sr
        self._sample_rate_hz: float = sr
        self._base_freq_hz: float = valid_freq
        self._current_freq_hz: float = valid_freq
        self._base_decay_seconds: float = decay
        self._pole_radius: float = pole_radius
        self._cos_w: float = math.cos(omega)
        self._sin_w: float = math.sin(omega)
        self._gain: float = g
        self._weight: float = 1.0
        self._u: float = 0.0
        self._v: float = 0.0

    def clone(self) -> ModalResonator:
        """Return an independent deep copy of this resonator."""
        copy = ModalResonator.__new__(ModalResonator)
        copy._sample_rate_hz = self._sample_rate_hz
        copy._base_freq_hz = self._base_freq_hz
        copy._current_freq_hz = self._current_freq_hz
        copy._base_decay_seconds = self._base_decay_seconds
        copy._pole_radius = self._pole_radius
        copy._cos_w = self._cos_w
        copy._sin_w = self._sin_w
        copy._gain = self._gain
        copy._weight = self._weight
        copy._u = self._u
        copy._v = self._v
        return copy

    @staticmethod
    def _compute_pole_radius(sr: float, decay_seconds: float) -> float:
        raw = clamp_float(math.exp(-1.0 / (decay_seconds * sr)), 0.0, MAX_POLE_RADIUS)
        return validate_pole_radius("pole_radius", raw)

    def modulate(
        self, sample_rate_hz: float, freq_ratio: float, decay_scale: float
    ) -> None:
        """Update instantaneous frequency ratio and damping scale atomically."""
        sr = validate_sample_rate(sample_rate_hz)
        ratio = validate_positive_range_finite("freq_ratio", freq_ratio, 0.1, 16.0)
        d_scale = validate_positive_range_finite("decay_scale", decay_scale, 0.01, 10.0)
        target_freq = clamp_derived_freq_hz(self._base_freq_hz * ratio, sr)
        target_decay = clamp_float(
            self._base_decay_seconds * d_scale, 1.0e-4, MAX_DECAY_SECONDS
        )
        new_pole = self._compute_pole_radius(sr, target_decay)
        omega = math.tau * target_freq / sr
        self._current_freq_hz = target_freq
        self._pole_radius = new_pole
        self._cos_w = math.cos(omega)
        self._sin_w = math.sin(omega)

    def set_weight(self, weight: float) -> None:
        """Set the active stroke weight in ``[0.0, 4.0]``."""
        self._weight = validate_range_finite("mode_weight", weight, 0.0, 4.0)

    def pole_radius(self) -> float:
        """Current active pole radius (``< 1.0``)."""
        return self._pole_radius

    def current_freq_hz(self) -> float:
        """Current clamped modal frequency in Hertz."""
        return self._current_freq_hz

    def reset(self) -> None:
        """Reset resonator state to silence."""
        self._u = 0.0
        self._v = 0.0

    def process_coupled(
        self, impulse_drive: float, continuous_drive: float
    ) -> float:
        """Advance by one impulse-normalized strike + ``(1 - r)`` coupling drive."""
        imp = validate_finite("impulse_drive", impulse_drive)
        cont = validate_finite("continuous_drive", continuous_drive)
        g = self._gain * self._weight
        cont_scale = g * (1.0 - self._pole_radius)
        u_next = (
            self._pole_radius * (self._cos_w * self._u - self._sin_w * self._v)
            + g * imp
            + cont_scale * cont
        )
        v_next = self._pole_radius * (
            self._sin_w * self._u + self._cos_w * self._v
        )
        if not math.isfinite(u_next) or not math.isfinite(v_next):
            raise PercussionError.non_finite_output()
        self._u = flush_denormal_unchecked(u_next)
        self._v = flush_denormal_unchecked(v_next)
        return self._u

    def process(self, drive: float) -> float:
        """Advance the resonator by one impulse-normalized sample."""
        return self.process_coupled(drive, 0.0)

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, ModalResonator):
            return NotImplemented
        return (
            self._base_freq_hz == other._base_freq_hz
            and self._current_freq_hz == other._current_freq_hz
            and self._base_decay_seconds == other._base_decay_seconds
            and self._pole_radius == other._pole_radius
            and self._cos_w == other._cos_w
            and self._sin_w == other._sin_w
            and self._gain == other._gain
            and self._weight == other._weight
            and self._u == other._u
            and self._v == other._v
        )


class ModalBank:
    """Bounded bank of up to ``MAX_MODES`` (32) coupled-form modal resonators."""

    __slots__ = ("_sample_rate_hz", "_modes")

    def __init__(
        self, sample_rate_hz: float, modes: Sequence[ModalResonator]
    ) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        if isinstance(modes, str | bytes | bytearray | memoryview) or not isinstance(
            modes, Sequence
        ):
            raise PercussionError.invalid_configuration(
                "modes must be a sequence of ModalResonator"
            )
        validate_mode_count(len(modes))
        clean_modes: list[ModalResonator] = []
        for m in modes:
            if not isinstance(m, ModalResonator):
                raise PercussionError.invalid_configuration(
                    "all items in modes must be ModalResonator instances"
                )
            if m._sample_rate_hz != sr:
                raise PercussionError.invalid_configuration(
                    "ModalResonator sample_rate_hz mismatch"
                )
            clean_modes.append(m.clone())
        self._sample_rate_hz: float = sr
        self._modes: list[ModalResonator] = clean_modes

    @classmethod
    def from_specs(
        cls,
        sample_rate_hz: float,
        fundamental_hz: float,
        specs: Sequence[ModeSpec],
    ) -> ModalBank:
        """Build a ``ModalBank`` from ``sample_rate_hz`` and ``ModeSpec`` list."""
        sr = validate_sample_rate(sample_rate_hz)
        f0 = validate_frequency_hz("fundamental_hz", fundamental_hz, sr)
        if isinstance(specs, str | bytes | bytearray | memoryview) or not isinstance(
            specs, Sequence
        ):
            raise PercussionError.invalid_configuration(
                "specs must be a sequence of ModeSpec"
            )
        validate_mode_count(len(specs))
        specs_copy = list(specs)
        modes: list[ModalResonator] = []
        for spec in specs_copy:
            if not isinstance(spec, ModeSpec):
                raise PercussionError.invalid_configuration(
                    "all items in specs must be ModeSpec instances"
                )
            clean = spec.validate()
            mode_hz = clamp_derived_freq_hz(f0 * clean.ratio, sr)
            modes.append(ModalResonator(sr, mode_hz, clean.decay_seconds, clean.gain))
        return cls(sr, modes)

    def clone(self) -> ModalBank:
        """Return an independent deep copy of this modal bank."""
        return ModalBank(self._sample_rate_hz, [m.clone() for m in self._modes])

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._sample_rate_hz

    def __len__(self) -> int:
        return len(self._modes)

    def is_empty(self) -> bool:
        """Return ``True`` if the bank has no active resonators."""
        return len(self._modes) == 0

    def modes(self) -> list[ModalResonator]:
        """Return a defensive copy of all active modal resonators."""
        return [m.clone() for m in self._modes]

    def max_pole_radius(self) -> float:
        """Return the maximum pole radius across all modes (``< 1.0``)."""
        return max((m.pole_radius() for m in self._modes), default=0.0)

    def reset(self) -> None:
        """Reset all active modal states to zero."""
        for m in self._modes:
            m.reset()

    def apply_modulation(self, bend_cents: float, decay_scale: float) -> None:
        """Apply uniform pitch bend (in cents) and damping scale atomically."""
        clamped_cents = validate_range_finite(
            "bend_cents", bend_cents, -MAX_BEND_CENTS, MAX_BEND_CENTS
        )
        d_scale = validate_positive_range_finite("decay_scale", decay_scale, 0.01, 10.0)
        ratio = cents_to_ratio(clamped_cents)
        updated = [m.clone() for m in self._modes]
        for m in updated:
            m.modulate(self._sample_rate_hz, ratio, d_scale)
        self._modes = updated

    def configure_stroke(
        self, weights: Sequence[float], decay_scale: float
    ) -> None:
        """Apply per-mode stroke weights and uniform damping scale atomically."""
        if isinstance(weights, str | bytes | bytearray | memoryview) or not isinstance(
            weights, Sequence
        ):
            raise PercussionError.invalid_configuration(
                "weights must be a sequence of floats"
            )
        if len(weights) != len(self._modes):
            raise PercussionError.invalid_configuration(
                f"expected {len(self._modes)} mode weights, got {len(weights)}"
            )
        weights_copy = list(weights)
        d_scale = validate_positive_range_finite("decay_scale", decay_scale, 0.01, 10.0)
        updated = [m.clone() for m in self._modes]
        for m, w in zip(updated, weights_copy, strict=True):
            m.set_weight(w)
            m.modulate(self._sample_rate_hz, 1.0, d_scale)
        self._modes = updated

    def modulate_in_place(self, ratio: float, decay_scale: float) -> None:
        """Hot-path frequency modulation across all modes."""
        r = validate_positive_range_finite("freq_ratio", ratio, 0.1, 16.0)
        d_scale = validate_positive_range_finite("decay_scale", decay_scale, 0.01, 10.0)
        for m in self._modes:
            m.modulate(self._sample_rate_hz, r, d_scale)

    def set_stroke_weights_in_place(
        self, weights: Sequence[float], decay_scale: float
    ) -> None:
        """Hot-path stroke weight + decay update (fail-closed before mutating)."""
        if isinstance(
            weights, str | bytes | bytearray | memoryview
        ) or not isinstance(weights, Sequence):
            raise PercussionError.invalid_configuration(
                "weights must be a sequence of floats"
            )
        if len(weights) != len(self._modes):
            raise PercussionError.invalid_configuration(
                f"expected {len(self._modes)} mode weights, got {len(weights)}"
            )
        d_scale = validate_positive_range_finite("decay_scale", decay_scale, 0.01, 10.0)
        clean_weights = [
            validate_range_finite("mode_weight", w, 0.0, 4.0) for w in weights
        ]
        for m, w in zip(self._modes, clean_weights, strict=True):
            m.set_weight(w)
            m.modulate(self._sample_rate_hz, 1.0, d_scale)

    def process_sample_coupled(
        self, impulse_drive: float, continuous_drive: float
    ) -> float:
        """Process one impulse-normalized strike sample plus coupling feedback."""
        imp = validate_finite("impulse_drive", impulse_drive)
        cont = validate_finite("continuous_drive", continuous_drive)
        total = 0.0
        for m in self._modes:
            total += m.process_coupled(imp, cont)
        if not math.isfinite(total):
            raise PercussionError.non_finite_output()
        return flush_denormal_unchecked(total)

    def process_sample(self, drive: float) -> float:
        """Process one excitation sample through all modes and return their sum."""
        return self.process_sample_coupled(drive, 0.0)

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, ModalBank):
            return NotImplemented
        return (
            self._sample_rate_hz == other._sample_rate_hz
            and self._modes == other._modes
        )


class HelmholtzCavity:
    """Passive coupled Helmholtz cavity (``|k| <= MAX_COUPLING < 1.0``)."""

    __slots__ = (
        "_sample_rate_hz",
        "_resonator",
        "_coupling",
        "_radiation_gain",
        "_last_pressure",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        cavity_freq_hz: float,
        decay_seconds: float,
        coupling: float,
        radiation_gain: float,
    ) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        f = validate_frequency_hz("helmholtz.cavity_freq_hz", cavity_freq_hz, sr)
        k = validate_coupling("helmholtz.coupling", coupling)
        rad = validate_range_finite(
            "helmholtz.radiation_gain", radiation_gain, 0.0, 2.0
        )
        resonator = ModalResonator(sr, f, decay_seconds, 1.0)
        self._sample_rate_hz: float = sr
        self._resonator: ModalResonator = resonator
        self._coupling: float = k
        self._radiation_gain: float = rad
        self._last_pressure: float = 0.0

    def clone(self) -> HelmholtzCavity:
        """Return an independent deep copy of this Helmholtz cavity."""
        copy = HelmholtzCavity.__new__(HelmholtzCavity)
        copy._sample_rate_hz = self._sample_rate_hz
        copy._resonator = self._resonator.clone()
        copy._coupling = self._coupling
        copy._radiation_gain = self._radiation_gain
        copy._last_pressure = self._last_pressure
        return copy

    def membrane_feedback(self) -> float:
        """Continuous feedback force applied back into the primary membrane."""
        return flush_denormal_unchecked(self._last_pressure * self._coupling * 0.28)

    def pole_radius(self) -> float:
        """Current passive pole radius of the cavity resonator."""
        return self._resonator.pole_radius()

    def current_freq_hz(self) -> float:
        """Current clamped cavity resonance frequency in Hertz."""
        return self._resonator.current_freq_hz()

    def modulate(self, freq_ratio: float, decay_scale: float) -> None:
        """Modulate cavity pitch ratio (e.g. belly/heel aperture shift)."""
        self._resonator.modulate(self._sample_rate_hz, freq_ratio, decay_scale)

    def process_sample(self, membrane_disp: float) -> float:
        """Advance the Helmholtz cavity from continuous membrane coupling."""
        return self.process_coupled(0.0, membrane_disp)

    def process_coupled(
        self, impulse_drive: float, membrane_disp: float
    ) -> float:
        """Advance the Helmholtz cavity with separate impulse and membrane drives."""
        imp_in = validate_finite("impulse_drive", impulse_drive)
        disp = validate_finite("membrane_disp", membrane_disp)
        cont = disp * self._coupling * 0.42
        imp = imp_in * self._coupling * 0.55
        if not math.isfinite(imp) or not math.isfinite(cont):
            raise PercussionError.non_finite_output()
        p = self._resonator.process_coupled(imp, cont)
        self._last_pressure = flush_denormal_unchecked(p)
        out = self._last_pressure * self._radiation_gain
        if not math.isfinite(out):
            raise PercussionError.non_finite_output()
        return flush_denormal_unchecked(out)

    def reset(self) -> None:
        """Reset cavity pressure state."""
        self._resonator.reset()
        self._last_pressure = 0.0

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, HelmholtzCavity):
            return NotImplemented
        return (
            self._sample_rate_hz == other._sample_rate_hz
            and self._resonator == other._resonator
            and self._coupling == other._coupling
            and self._radiation_gain == other._radiation_gain
            and self._last_pressure == other._last_pressure
        )


class StrikeExcitation:
    """Shared impact pulse + deterministic noise transient + pitch contour."""

    _DEFAULT_NOISE_CUTOFF_HZ: float = 2_200.0

    __slots__ = (
        "_sample_rate_hz",
        "_pulse_total",
        "_pulse_pos",
        "_pulse_amp",
        "_noise_env",
        "_noise_decay_mul",
        "_noise_amp",
        "_noise_lp_state",
        "_noise_lp_alpha",
        "_bend_env",
        "_bend_decay_mul",
        "_bend_start_cents",
        "_bend_end_cents",
        "_rng",
    )

    @staticmethod
    def _compute_noise_lp_alpha(sr: float, cutoff_hz: float) -> float:
        return clamp_float(1.0 - math.exp(-math.tau * cutoff_hz / sr), 1.0e-6, 1.0)

    def __init__(self, sample_rate_hz: float, seed: int) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        rng = SplitMix64(seed)
        self._sample_rate_hz: float = sr
        self._pulse_total: int = 0
        self._pulse_pos: int = 0
        self._pulse_amp: float = 0.0
        self._noise_env: float = 0.0
        self._noise_decay_mul: float = 0.99
        self._noise_amp: float = 0.0
        self._noise_lp_state: float = 0.0
        self._noise_lp_alpha: float = self._compute_noise_lp_alpha(
            sr, self._DEFAULT_NOISE_CUTOFF_HZ
        )
        self._bend_env: float = 0.0
        self._bend_decay_mul: float = 0.999
        self._bend_start_cents: float = 0.0
        self._bend_end_cents: float = 0.0
        self._rng: SplitMix64 = rng

    def clone(self) -> StrikeExcitation:
        """Return an independent deep copy of this excitation generator."""
        copy = StrikeExcitation.__new__(StrikeExcitation)
        copy._sample_rate_hz = self._sample_rate_hz
        copy._pulse_total = self._pulse_total
        copy._pulse_pos = self._pulse_pos
        copy._pulse_amp = self._pulse_amp
        copy._noise_env = self._noise_env
        copy._noise_decay_mul = self._noise_decay_mul
        copy._noise_amp = self._noise_amp
        copy._noise_lp_state = self._noise_lp_state
        copy._noise_lp_alpha = self._noise_lp_alpha
        copy._bend_env = self._bend_env
        copy._bend_decay_mul = self._bend_decay_mul
        copy._bend_start_cents = self._bend_start_cents
        copy._bend_end_cents = self._bend_end_cents
        copy._rng = self._rng.clone()
        return copy

    def set_noise_cutoff_hz(self, cutoff_hz: float) -> None:
        """Configure the passive 1-pole low-pass cutoff frequency (Hz) for noise."""
        valid_hz = validate_frequency_hz(
            "noise_cutoff_hz", cutoff_hz, self._sample_rate_hz
        )
        self._noise_lp_alpha = self._compute_noise_lp_alpha(
            self._sample_rate_hz, valid_hz
        )

    def trigger(
        self,
        velocity: float,
        pulse_ms: float,
        noise_amp: float,
        noise_decay_ms: float,
        bend_start_cents: float,
        bend_end_cents: float,
        bend_decay_ms: float,
    ) -> None:
        """Trigger a new impact pulse, noise burst, and optional pitch contour."""
        vel = validate_unit("velocity", velocity)
        p_ms = validate_positive_range_finite("pulse_ms", pulse_ms, 0.1, 40.0)
        n_amp = validate_range_finite("noise_amp", noise_amp, 0.0, 2.0)
        n_ms = validate_positive_range_finite(
            "noise_decay_ms", noise_decay_ms, 0.1, 500.0
        )
        b_start = validate_range_finite(
            "bend_start_cents", bend_start_cents, -MAX_BEND_CENTS, MAX_BEND_CENTS
        )
        b_end = validate_range_finite(
            "bend_end_cents", bend_end_cents, -MAX_BEND_CENTS, MAX_BEND_CENTS
        )
        b_ms = validate_positive_range_finite(
            "bend_decay_ms", bend_decay_ms, 1.0, 2_000.0
        )

        p_samples = int(
            clamp_float(round((p_ms * 0.001) * self._sample_rate_hz), 1.0, 2048.0)
        )
        n_samples = max(n_ms * 0.001 * self._sample_rate_hz, 1.0)
        n_mul = clamp_float(math.exp(-1.0 / n_samples), 0.0, MAX_POLE_RADIUS)
        b_mul = clamp_float(
            math.exp(-1.0 / (b_ms * 0.001 * self._sample_rate_hz)), 0.0, MAX_POLE_RADIUS
        )

        self._pulse_total = p_samples
        self._pulse_pos = 0
        self._pulse_amp = flush_denormal_unchecked(
            vel * (_FRAC_PI_2 / float(p_samples)) * 0.45
        )
        self._noise_env = flush_denormal_unchecked(vel)
        self._noise_decay_mul = n_mul
        self._noise_amp = flush_denormal_unchecked(
            n_amp * (1.0 / math.sqrt(n_samples)) * 0.85
        )
        self._bend_env = 1.0
        self._bend_decay_mul = b_mul
        self._bend_start_cents = b_start
        self._bend_end_cents = b_end

    def reset(self) -> None:
        """Reset excitation state to idle."""
        self._pulse_total = 0
        self._pulse_pos = 0
        self._pulse_amp = 0.0
        self._noise_env = 0.0
        self._noise_lp_state = 0.0
        self._bend_env = 0.0

    def next_step(self) -> tuple[float, float]:
        """Advance one sample, returning ``(drive_impulse, current_contour_cents)``."""
        drive = 0.0
        if self._pulse_pos < self._pulse_total and self._pulse_total > 0:
            phase = (float(self._pulse_pos) + 0.5) / float(self._pulse_total)
            drive += self._pulse_amp * math.sin(math.pi * phase)
            self._pulse_pos += 1
        if self._noise_env > 0.0 or self._noise_lp_state != 0.0:
            if self._noise_env > 0.0:
                raw_noise = (
                    self._noise_env * self._noise_amp * self._rng.next_bipolar()
                )
                self._noise_env = flush_denormal_unchecked(
                    self._noise_env * self._noise_decay_mul
                )
            else:
                raw_noise = 0.0
            filtered = self._noise_lp_state + self._noise_lp_alpha * (
                raw_noise - self._noise_lp_state
            )
            self._noise_lp_state = flush_denormal_unchecked(filtered)
            drive += self._noise_lp_state
        if self._bend_env > 0.0:
            c = self._bend_end_cents + (
                self._bend_start_cents - self._bend_end_cents
            ) * self._bend_env
            self._bend_env = flush_denormal_unchecked(
                self._bend_env * self._bend_decay_mul
            )
            bend_cents = flush_denormal_unchecked(c)
        else:
            bend_cents = self._bend_end_cents

        if not math.isfinite(drive) or not math.isfinite(bend_cents):
            raise PercussionError.non_finite_output()
        return (flush_denormal_unchecked(drive), bend_cents)

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, StrikeExcitation):
            return NotImplemented
        return (
            self._sample_rate_hz == other._sample_rate_hz
            and self._pulse_total == other._pulse_total
            and self._pulse_pos == other._pulse_pos
            and self._pulse_amp == other._pulse_amp
            and self._noise_env == other._noise_env
            and self._noise_decay_mul == other._noise_decay_mul
            and self._noise_amp == other._noise_amp
            and self._noise_lp_state == other._noise_lp_state
            and self._noise_lp_alpha == other._noise_lp_alpha
            and self._bend_env == other._bend_env
            and self._bend_decay_mul == other._bend_decay_mul
            and self._bend_start_cents == other._bend_start_cents
            and self._bend_end_cents == other._bend_end_cents
            and self._rng == other._rng
        )
