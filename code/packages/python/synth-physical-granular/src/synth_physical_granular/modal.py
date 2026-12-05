"""Modal body resonator bank (``ModalResonator``, ``ModalMode``) for ``SYN03``.

Models up to ``MAX_MODES = 64`` damped 2-pole conjugate resonator modes in
normal (coupled) state-space form::

    u_i[n] = r_i cos(w_i) u_i[n-1] - r_i sin(w_i) v_i[n-1] + A_i x[n]
    v_i[n] = r_i sin(w_i) u_i[n-1] + r_i cos(w_i) v_i[n-1]

With ``|p_i| = r_i < 1.0``, every mode guarantees exact per-sample passive
energy decay on zero input, FTZ denormal flushing (``1e-30``), and strict
transactional ``process_block`` atomicity.
"""

from __future__ import annotations

import math
from dataclasses import dataclass

from synth_physical_granular.error import (
    F64_MAX,
    MAX_DECAY_SECONDS,
    MAX_MODE_AMPLITUDE,
    MAX_MODES,
    MIN_DECAY_SECONDS,
    ScaledSqAccum,
    SynthError,
    flush_coeff,
    flush_denormal,
    validate_block_frames,
    validate_mutable_float_list,
    validate_nyquist_freq,
    validate_positive_bounded,
    validate_range,
    validate_sample_rate,
    validate_sequence_finite,
)

_MAX_POLE_RADIUS: float = 1.0 - 1.0e-9
_LN_1000: float = 6.907_755_278_982_137


@dataclass(frozen=True, slots=True)
class ModalMode:
    """Specification for a single damped 2-pole resonant mode."""

    freq_hz: float = 440.0
    decay_seconds: float = 1.0
    amplitude: float = 1.0


@dataclass(slots=True)
class _CompiledMode:
    c: float
    s: float
    r: float
    gain: float
    u: float = 0.0
    v: float = 0.0

    def clone(self) -> _CompiledMode:
        return _CompiledMode(
            c=self.c,
            s=self.s,
            r=self.r,
            gain=self.gain,
            u=self.u,
            v=self.v,
        )


class ModalResonator:
    """Damped 2-pole modal body resonator bank (up to ``MAX_MODES = 64``)."""

    __slots__ = ("_sample_rate_hz", "_modes")

    def __init__(
        self,
        sample_rate_hz: float,
        mode_specs: list[ModalMode] | tuple[ModalMode, ...],
    ) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(mode_specs, list | tuple):
            raise SynthError.shape_mismatch("modes must be a list or tuple")
        specs = list(mode_specs)
        if not specs:
            raise SynthError.zero_dimension("modes")
        if len(specs) > MAX_MODES:
            raise SynthError.limit_exceeded("MAX_MODES", len(specs), MAX_MODES)

        min_hz = max(1.0e-6 * sr, 1.0e-4)
        compiled: list[_CompiledMode] = []
        for spec in specs:
            if not isinstance(spec, ModalMode):
                raise SynthError.out_of_range("modes", "expected ModalMode")
            freq = validate_nyquist_freq("freq_hz", spec.freq_hz, sr, min_hz)
            decay = validate_positive_bounded(
                "decay_seconds",
                spec.decay_seconds,
                MIN_DECAY_SECONDS,
                MAX_DECAY_SECONDS,
            )
            gain = validate_range(
                "amplitude",
                spec.amplitude,
                -MAX_MODE_AMPLITUDE,
                MAX_MODE_AMPLITUDE,
            )

            raw_r = min(math.exp(-_LN_1000 / (decay * sr)), _MAX_POLE_RADIUS)
            r = flush_coeff(raw_r)
            omega = math.tau * freq / sr
            c = flush_coeff(r * math.cos(omega))
            s = flush_coeff(r * math.sin(omega))
            compiled.append(_CompiledMode(c=c, s=s, r=r, gain=gain))

        self._sample_rate_hz: float = sr
        self._modes: list[_CompiledMode] = compiled

    @property
    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hz."""
        return self._sample_rate_hz

    @property
    def mode_count(self) -> int:
        """Number of active resonant modes."""
        return len(self._modes)

    def pole_radii(self) -> list[float]:
        """Return pole radii ``|p_i| < 1.0`` of all modes."""
        return [m.r for m in self._modes]

    def clone(self) -> ModalResonator:
        """Return an independent deep copy of this modal resonator."""
        copy_obj = ModalResonator.__new__(ModalResonator)
        copy_obj._sample_rate_hz = self._sample_rate_hz
        copy_obj._modes = [m.clone() for m in self._modes]
        return copy_obj

    def reset(self) -> None:
        """Reset all modal state variables ``(u_i, v_i)`` to zero."""
        for m in self._modes:
            m.u = 0.0
            m.v = 0.0

    def strike(self, impulse_amplitude: float) -> None:
        """Apply an instantaneous impulse strike across all modes atomically."""
        amp = validate_range(
            "impulse_amplitude",
            impulse_amplitude,
            -MAX_MODE_AMPLITUDE,
            MAX_MODE_AMPLITUDE,
        )
        next_u = [flush_denormal(m.u + m.gain * amp) for m in self._modes]
        for m, u_val in zip(self._modes, next_u, strict=True):
            m.u = u_val

    def process_block(
        self,
        input_samples: list[float] | tuple[float, ...],
        output: list[float],
    ) -> None:
        """Process ``input_samples`` through all resonant modes into ``output``."""
        out_list = validate_mutable_float_list("output", output)
        if not isinstance(input_samples, list | tuple):
            raise SynthError.shape_mismatch("input must be a list or tuple")
        if len(input_samples) != len(out_list):
            raise SynthError.shape_mismatch(
                f"input len {len(input_samples)} != output len {len(out_list)}"
            )
        frames = validate_block_frames(len(input_samples))
        clean_in = validate_sequence_finite("input", list(input_samples))
        if frames == 0:
            return

        staged_modes = [m.clone() for m in self._modes]
        staged_out: list[float] = []
        quarter_max = F64_MAX * 0.25

        for raw_x in clean_in:
            x = flush_denormal(raw_x)
            total = 0.0
            for m in staged_modes:
                max_uv = max(abs(m.u), abs(m.v))
                if max_uv > 1.0e300:
                    us = m.u * 0.25
                    vs = m.v * 0.25
                    ru = m.c * us - m.s * vs
                    rv = m.s * us + m.c * vs
                    if (
                        not math.isfinite(ru)
                        or not math.isfinite(rv)
                        or abs(ru) > quarter_max
                        or abs(rv) > quarter_max
                    ):
                        raise SynthError.non_finite_output()
                    rot_u = ru * 4.0
                    rot_v = rv * 4.0
                else:
                    rot_u = m.c * m.u - m.s * m.v
                    rot_v = m.s * m.u + m.c * m.v

                u_next = flush_denormal(rot_u + m.gain * x)
                v_next = flush_denormal(rot_v)
                m.u = u_next
                m.v = v_next
                total = flush_denormal(total + u_next)
            staged_out.append(total)

        self._modes = staged_modes
        out_list[:] = staged_out

    def total_energy_sq(self) -> float:
        """Return total modal state energy ``sum_i (u_i^2 + v_i^2)``."""
        acc = ScaledSqAccum()
        for m in self._modes:
            acc.add_weighted_sq(1.0, m.u)
            acc.add_weighted_sq(1.0, m.v)
        return acc.finish()
