"""Passive *jawari* curved-bridge nonlinearity and *jiva* thread (``IND02``).

Physical Model
--------------
On Indian plucked and drone instruments (Tanpura, Sitar, Sarod, Veena), strings
terminate on a broad, gently curved bridge (*jawari* / *gharach*) rather than a
sharp knife-edge saddle::

    wave x -> [Grazing r(x)] -> [Bridge LP] -> [Orthogonal Allpass] -> y
                 |                                                   |
                 +---> [Jiva Grazing Shimmer (tap)] ---------> bridge_force

- **Asymmetric grazing contact**: Negative excursions (``x < 0``) press into the
  curved ramp and incur higher damping than positive lifting excursions (``x >= 0``),
  producing even and odd upper harmonics while keeping ``0 < r(x) <= 1.0``.
- **Envelope-modulated formant sweep**: A DC-preserving orthogonal 2x2 symmetric
  lattice allpass (``Q = [[sin(theta), cos(theta)], [cos(theta), -sin(theta)]]``)
  varies its dispersion angle with the vibration envelope while preserving exact
  unit energy ``y^2 + ap'^2 == damped^2 + ap^2`` and ``H(1) = +1``.
- ***Jiva* cotton-thread micro-impulses**: High-passed grazing micro-impulses
  near the grazing threshold modulate the output tap without ever pushing loop
  reflection magnitude above ``1.0``.
"""

from __future__ import annotations

import math
from dataclasses import dataclass

from indian_plucked_drone.error import (
    IndianInstrumentError,
    _clamp_finite,
    _flush_denormal_unchecked,
    _validate_finite_raw,
    validate_range,
    validate_unit_interval,
)


@dataclass(frozen=True, slots=True)
class JawariConfig:
    """Configuration for a passive *jawari* curved bridge."""

    curvature: float = 0.65
    grazing_threshold: float = 0.15
    jiva_thread: float = 0.0
    brightness: float = 0.72
    formant_sweep_depth: float = 0.55

    @classmethod
    def default(cls) -> JawariConfig:
        """Return default *jawari* bridge parameters."""
        return cls()

    @classmethod
    def tanpura(cls) -> JawariConfig:
        """Preset for an open-*jawari* Tanpura bridge with *jiva* cotton thread."""
        return cls(
            curvature=0.85,
            grazing_threshold=0.10,
            jiva_thread=0.72,
            brightness=0.78,
            formant_sweep_depth=0.80,
        )

    @classmethod
    def sitar(cls) -> JawariConfig:
        """Preset for a Sitar *jawari* bridge (bright bloom, subtle *jiva* buzz)."""
        return cls(
            curvature=0.75,
            grazing_threshold=0.14,
            jiva_thread=0.10,
            brightness=0.80,
            formant_sweep_depth=0.65,
        )

    @classmethod
    def sarod(cls) -> JawariConfig:
        """Preset for a Sarod bridge (tighter, warmer *chamra* termination)."""
        return cls(
            curvature=0.30,
            grazing_threshold=0.22,
            jiva_thread=0.0,
            brightness=0.45,
            formant_sweep_depth=0.25,
        )

    @classmethod
    def veena(cls) -> JawariConfig:
        """Preset for a Rudra / Saraswati Veena curved metallic *kudirai* bridge."""
        return cls(
            curvature=0.58,
            grazing_threshold=0.16,
            jiva_thread=0.18,
            brightness=0.65,
            formant_sweep_depth=0.50,
        )

    def validate(self) -> JawariConfig:
        """Validate all fields fail-closed before constructing DSP state."""
        gt_raw = _validate_finite_raw("grazing_threshold", self.grazing_threshold)
        if gt_raw == 0.0:
            raise IndianInstrumentError.zero_division("grazing_threshold")
        grazing_threshold = validate_range("grazing_threshold", gt_raw, 1.0e-6, 1.0)
        return JawariConfig(
            curvature=validate_unit_interval("curvature", self.curvature),
            grazing_threshold=grazing_threshold,
            jiva_thread=validate_unit_interval("jiva_thread", self.jiva_thread),
            brightness=validate_unit_interval("brightness", self.brightness),
            formant_sweep_depth=validate_unit_interval(
                "formant_sweep_depth", self.formant_sweep_depth
            ),
        )


class JawariBridge:
    """Stateful passive *jawari* curved-bridge termination filter."""

    __slots__ = ("_config", "_envelope", "_lp_state", "_ap_state", "_prev_in")

    def __init__(self, config: JawariConfig) -> None:
        """Construct a validated ``JawariBridge``."""
        if not isinstance(config, JawariConfig):
            raise IndianInstrumentError.out_of_range(
                "config", "expected JawariConfig"
            )
        self._config: JawariConfig = config.validate()
        self._envelope: float = 0.0
        self._lp_state: float = 0.0
        self._ap_state: float = 0.0
        self._prev_in: float = 0.0

    def config(self) -> JawariConfig:
        """Return the active bridge configuration."""
        return self._config

    def set_config(self, config: JawariConfig) -> None:
        """Update bridge configuration atomically after validation."""
        if not isinstance(config, JawariConfig):
            raise IndianInstrumentError.out_of_range(
                "config", "expected JawariConfig"
            )
        self._config = config.validate()

    def reset(self) -> None:
        """Reset internal envelope and filter states to ``0.0``."""
        self._envelope = 0.0
        self._lp_state = 0.0
        self._ap_state = 0.0
        self._prev_in = 0.0

    def clone(self) -> JawariBridge:
        """Return an independent copy of this bridge with identical state."""
        dup = JawariBridge.__new__(JawariBridge)
        dup._config = self._config
        dup._envelope = self._envelope
        dup._lp_state = self._lp_state
        dup._ap_state = self._ap_state
        dup._prev_in = self._prev_in
        return dup

    def _effective_reflection_gain_unchecked(self, x: float) -> float:
        mag = abs(x)
        gt = self._config.grazing_threshold
        contact = mag / (gt + mag)
        if x < 0.0:
            asym_gain = 1.0 - self._config.curvature * 0.42 * contact
        else:
            asym_gain = 1.0 - self._config.curvature * 0.10 * contact
        dist = abs(x + gt) / (gt + 1.0e-6)
        buzz_gate = math.exp(-dist * dist * 6.0)
        jiva_atten = 1.0 - 0.08 * self._config.jiva_thread * buzz_gate
        return _clamp_finite(asym_gain * jiva_atten, 0.0, 1.0)

    def effective_reflection_gain(self, incoming: float) -> float:
        """Compute instantaneous passive ``R_jawari(incoming)`` in ``[0, 1]``."""
        x = _flush_denormal_unchecked(_validate_finite_raw("incoming", incoming))
        return self._effective_reflection_gain_unchecked(x)

    def reflect(self, incoming: float) -> tuple[float, float]:
        """Process one string wave sample through the passive *jawari* bridge.

        Returns ``(reflected_into_string, bridge_force_output)`` with strict
        passivity (``|R_jawari| <= 1.0``, orthogonal allpass ``|a| <= 0.85``)
        and FTZ-flushed finite outputs.
        """
        x = _clamp_finite(_validate_finite_raw("incoming", incoming), -4.0, 4.0)

        self._envelope = _flush_denormal_unchecked(
            0.996 * self._envelope + 0.004 * abs(x)
        )

        r = self._effective_reflection_gain_unchecked(x)
        grazed = r * x

        lp_pole = 0.04 + 0.56 * (1.0 - self._config.brightness)
        damped = (1.0 - lp_pole) * grazed + lp_pole * self._lp_state
        self._lp_state = _flush_denormal_unchecked(damped)

        # Time-varying passive DC-preserving orthogonal symmetric lattice allpass:
        # H(z) = (sin(theta) + z^-1) / (1 + sin(theta) * z^-1) => H(1) = +1.
        env_norm = self._envelope / (0.20 + self._envelope)
        theta = 0.05 + self._config.formant_sweep_depth * 0.22 * env_norm
        sin_t = math.sin(theta)
        cos_t = math.cos(theta)
        ap_out = sin_t * damped + cos_t * self._ap_state
        self._ap_state = _flush_denormal_unchecked(
            cos_t * damped - sin_t * self._ap_state
        )

        gt = self._config.grazing_threshold
        if self._config.jiva_thread > 0.0 and self._envelope > 1.0e-5:
            dist = abs(x + gt) / (gt + 1.0e-6)
            buzz_gate = math.exp(-dist * dist * 6.0)
            slope = _clamp_finite(x - self._prev_in, -0.8, 0.8)
            micro_impulse = (
                0.24
                * self._config.jiva_thread
                * buzz_gate
                * slope
                * (self._envelope / (0.08 + self._envelope))
            )
            bridge_out = (
                ap_out * (1.0 - 0.12 * self._config.jiva_thread * buzz_gate)
                + micro_impulse
            )
        else:
            bridge_out = ap_out

        if not math.isfinite(ap_out) or not math.isfinite(bridge_out):
            raise IndianInstrumentError.non_finite_output()

        self._prev_in = x
        return (
            _flush_denormal_unchecked(ap_out),
            _flush_denormal_unchecked(bridge_out),
        )

    def envelope(self) -> float:
        """Return current smoothed bridge vibration envelope."""
        return self._envelope

    def nominal_group_delay_samples(self) -> float:
        """Return instantaneous low-frequency group delay in samples."""
        lp_pole = 0.04 + 0.56 * (1.0 - self._config.brightness)
        lp_delay = lp_pole / (1.0 - lp_pole)
        env_norm = self._envelope / (0.20 + self._envelope)
        theta = 0.05 + self._config.formant_sweep_depth * 0.22 * env_norm
        sin_t = math.sin(theta)
        ap_delay = (1.0 - sin_t) / (1.0 + sin_t)
        return lp_delay + ap_delay
