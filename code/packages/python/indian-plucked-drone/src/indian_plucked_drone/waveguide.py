"""Continuous fractional-delay digital waveguide plucked string (``IND02``).

Each string uses a pre-allocated circular delay line (bounded by
``MAX_DELAY_SAMPLES``) with continuous linear fractional-delay interpolation,
zipper-free pitch-bend and glide smoothers, a passive one-pole loop damping
filter, and an optional ``JawariBridge``.
"""

from __future__ import annotations

import math
from dataclasses import dataclass

from indian_plucked_drone.error import (
    MAX_CONTROL_SECONDS,
    MAX_DELAY_SAMPLES,
    MIN_STRING_FREQ_HZ,
    IndianInstrumentError,
    SplitMix64,
    _clamp_finite,
    _flush_denormal_unchecked,
    _validate_finite_raw,
    validate_frequency,
    validate_output_list,
    validate_range,
    validate_sample_rate,
    validate_u64,
    validate_unit_interval,
)
from indian_plucked_drone.jawari import JawariBridge, JawariConfig


@dataclass(frozen=True, slots=True)
class StringParams:
    """Construction parameters for a ``PluckedString``."""

    freq_hz: float
    decay: float = 0.9965
    damping: float = 0.25
    pluck_pos: float = 0.14
    bend_smoothing_seconds: float = 0.012
    jawari: JawariConfig | None = None

    @classmethod
    def melody(cls, freq_hz: float) -> StringParams:
        """Default waveguide parameters for a melody string at ``freq_hz``."""
        return cls(
            freq_hz=freq_hz,
            decay=0.9965,
            damping=0.25,
            pluck_pos=0.14,
            bend_smoothing_seconds=0.012,
            jawari=JawariConfig.sitar(),
        )

    def validate(self, sample_rate_hz: float) -> StringParams:
        """Validate parameters against ``sample_rate_hz``."""
        sr = validate_sample_rate(sample_rate_hz)
        freq_hz = validate_frequency("freq_hz", self.freq_hz, sr)
        decay = validate_range("decay", self.decay, 0.5, 0.9999)
        damping = validate_range("damping", self.damping, 0.0, 0.98)
        pluck_pos = validate_range("pluck_pos", self.pluck_pos, 0.02, 0.5)
        bend_smoothing_seconds = validate_range(
            "bend_smoothing_seconds",
            self.bend_smoothing_seconds,
            0.0,
            MAX_CONTROL_SECONDS,
        )
        if self.jawari is None:
            jawari = None
        elif isinstance(self.jawari, JawariConfig):
            jawari = self.jawari.validate()
        else:
            raise IndianInstrumentError.out_of_range(
                "jawari", "jawari must be JawariConfig or None"
            )
        return StringParams(
            freq_hz=freq_hz,
            decay=decay,
            damping=damping,
            pluck_pos=pluck_pos,
            bend_smoothing_seconds=bend_smoothing_seconds,
            jawari=jawari,
        )


class PluckedString:
    """Digital waveguide string with continuous fractional delay and *jawari* bridge."""

    __slots__ = (
        "_sample_rate_hz",
        "_delay_line",
        "_write_idx",
        "_base_freq_hz",
        "_current_freq_hz",
        "_target_freq_hz",
        "_freq_smooth_coeff",
        "_target_bend_cents",
        "_current_bend_cents",
        "_bend_smooth_coeff",
        "_decay",
        "_damping",
        "_pluck_pos",
        "_lp_state",
        "_dc_x1",
        "_dc_y1",
        "_jawari",
        "_rng",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        params: StringParams,
        seed: int,
    ) -> None:
        """Construct a ``PluckedString`` with a pre-allocated bounded delay line."""
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(params, StringParams):
            raise IndianInstrumentError.out_of_range(
                "params", "expected StringParams"
            )
        validated = params.validate(sr)
        validate_u64("seed", seed)

        max_delay = min(
            math.ceil(sr / MIN_STRING_FREQ_HZ) + 8, MAX_DELAY_SAMPLES
        )
        jawari = (
            JawariBridge(validated.jawari)
            if validated.jawari is not None
            else None
        )
        bend_coeff = self._smoothing_coeff(sr, validated.bend_smoothing_seconds)

        self._sample_rate_hz: float = sr
        self._delay_line: list[float] = [0.0] * max_delay
        self._write_idx: int = 0
        self._base_freq_hz: float = validated.freq_hz
        self._current_freq_hz: float = validated.freq_hz
        self._target_freq_hz: float = validated.freq_hz
        self._freq_smooth_coeff: float = bend_coeff
        self._target_bend_cents: float = 0.0
        self._current_bend_cents: float = 0.0
        self._bend_smooth_coeff: float = bend_coeff
        self._decay: float = validated.decay
        self._damping: float = validated.damping
        self._pluck_pos: float = validated.pluck_pos
        self._lp_state: float = 0.0
        self._dc_x1: float = 0.0
        self._dc_y1: float = 0.0
        self._jawari: JawariBridge | None = jawari
        self._rng: SplitMix64 = SplitMix64(seed)

    @staticmethod
    def _smoothing_coeff(sample_rate_hz: float, time_seconds: float) -> float:
        if time_seconds <= 0.0:
            return 0.0
        samples = time_seconds * sample_rate_hz
        if samples <= 1.0:
            return 0.0
        return _flush_denormal_unchecked(math.exp(-1.0 / samples))

    def sample_rate_hz(self) -> float:
        """Return configured sample rate in Hz."""
        return self._sample_rate_hz

    def base_freq_hz(self) -> float:
        """Return nominal base frequency in Hz."""
        return self._base_freq_hz

    def effective_freq_hz(self) -> float:
        """Return instantaneous effective pitch in Hz including glide and *meend*."""
        raw = self._current_freq_hz * math.pow(2.0, self._current_bend_cents / 1200.0)
        return min(max(raw, MIN_STRING_FREQ_HZ), self._sample_rate_hz * 0.45)

    def current_delay_samples(self) -> float:
        """Return current delay length in fractional samples."""
        max_usable = float(max(0, len(self._delay_line) - 3))
        raw_delay = self._sample_rate_hz / self.effective_freq_hz()
        lp_group_delay = self._damping / max(1.0 - self._damping, 0.02)
        jawari_group_delay = (
            self._jawari.nominal_group_delay_samples()
            if self._jawari is not None
            else 0.0
        )
        total_filter_delay = min(lp_group_delay + jawari_group_delay, raw_delay * 0.35)
        return min(max(raw_delay - total_filter_delay, 2.0), max_usable)

    def current_bend_cents(self) -> float:
        """Return current *meend*/pitch bend in cents."""
        return self._current_bend_cents

    def set_pitch_bend_cents_bounded(
        self, cents: float, min_cents: float, max_cents: float
    ) -> None:
        """Set continuous pitch bend target within ``[min_cents, max_cents]``."""
        c = validate_range("bend_cents", cents, min_cents, max_cents)
        self._target_bend_cents = c
        if self._bend_smooth_coeff == 0.0:
            self._current_bend_cents = c

    def set_pitch_bend_immediate_bounded(
        self, cents: float, min_cents: float, max_cents: float
    ) -> None:
        """Set pitch bend immediately within ``[min_cents, max_cents]``."""
        c = validate_range("bend_cents", cents, min_cents, max_cents)
        self._target_bend_cents = c
        self._current_bend_cents = c

    def set_target_frequency(self, freq_hz: float, glide_seconds: float) -> None:
        """Set a new target fundamental frequency with optional fretless glide."""
        f = validate_frequency("freq_hz", freq_hz, self._sample_rate_hz)
        glide = validate_range(
            "glide_seconds", glide_seconds, 0.0, MAX_CONTROL_SECONDS
        )
        self._base_freq_hz = f
        self._target_freq_hz = f
        self._freq_smooth_coeff = self._smoothing_coeff(self._sample_rate_hz, glide)
        if self._freq_smooth_coeff == 0.0:
            self._current_freq_hz = f

    def set_decay_and_damping(self, decay: float, damping: float) -> None:
        """Update round-trip decay and damping factors transactionally."""
        dec = validate_range("decay", decay, 0.5, 0.9999)
        damp = validate_range("damping", damping, 0.0, 0.98)
        self._decay = dec
        self._damping = damp

    def jawari(self) -> JawariBridge | None:
        """Return the configured *jawari* bridge, if present."""
        return self._jawari

    def pluck(
        self,
        velocity: float,
        pluck_pos_override: float | None = None,
        brightness_override: float | None = None,
    ) -> None:
        """Pluck the string with normalized ``velocity`` in ``[0.0, 1.0]``."""
        vel = validate_unit_interval("velocity", velocity)
        if pluck_pos_override is None:
            pos = self._pluck_pos
        else:
            pos = validate_range("pluck_pos", pluck_pos_override, 0.02, 0.5)
        if brightness_override is None:
            bright = 0.78
        else:
            bright = validate_unit_interval("brightness", brightness_override)

        if vel == 0.0:
            return

        length = len(self._delay_line)
        period = min(max(round(self.current_delay_samples()), 4), length - 2)
        comb_delay = min(max(round(period * pos), 1), period - 1)

        lp_alpha = 0.08 + 0.75 * (1.0 - bright)
        lp = 0.0
        prev_noise = 0.0
        for i in range(period):
            n = self._rng.next_bipolar()
            lp = (1.0 - lp_alpha) * n + lp_alpha * lp
            win = math.sin(math.pi * (i + 0.5) / period)
            raw = vel * (0.75 * lp + 0.25 * (lp - prev_noise)) * (0.35 + 0.65 * win)
            prev_noise = lp

            idx = (self._write_idx + length - period + i) % length
            existing = self._delay_line[idx]
            if i >= comb_delay:
                comb_idx = (
                    self._write_idx + length - period + i - comb_delay
                ) % length
                comb_sub = 0.45 * self._delay_line[comb_idx]
            else:
                comb_sub = 0.0
            combined = existing + raw - comb_sub
            bounded = combined / (1.0 + 0.25 * abs(combined))
            self._delay_line[idx] = _clamp_finite(bounded, -1.0, 1.0)

    def inject_transient(self, impulse: float) -> None:
        """Inject a sharp plectrum micro-transient directly into the delay head."""
        x = _clamp_finite(_validate_finite_raw("impulse", impulse), -1.0, 1.0)
        if x == 0.0:
            return
        length = len(self._delay_line)
        idx = (self._write_idx + length - 1) % length
        self._delay_line[idx] = _clamp_finite(self._delay_line[idx] + x, -1.0, 1.0)

    def reset(self) -> None:
        """Reset delay buffer and filter states to ``0.0``."""
        self._delay_line = [0.0] * len(self._delay_line)
        self._write_idx = 0
        self._lp_state = 0.0
        self._dc_x1 = 0.0
        self._dc_y1 = 0.0
        self._current_freq_hz = self._target_freq_hz
        self._current_bend_cents = self._target_bend_cents
        if self._jawari is not None:
            self._jawari.reset()

    def clone(self) -> PluckedString:
        """Return an independent deep copy of this ``PluckedString``."""
        dup = PluckedString.__new__(PluckedString)
        dup._sample_rate_hz = self._sample_rate_hz
        dup._delay_line = list(self._delay_line)
        dup._write_idx = self._write_idx
        dup._base_freq_hz = self._base_freq_hz
        dup._current_freq_hz = self._current_freq_hz
        dup._target_freq_hz = self._target_freq_hz
        dup._freq_smooth_coeff = self._freq_smooth_coeff
        dup._target_bend_cents = self._target_bend_cents
        dup._current_bend_cents = self._current_bend_cents
        dup._bend_smooth_coeff = self._bend_smooth_coeff
        dup._decay = self._decay
        dup._damping = self._damping
        dup._pluck_pos = self._pluck_pos
        dup._lp_state = self._lp_state
        dup._dc_x1 = self._dc_x1
        dup._dc_y1 = self._dc_y1
        dup._jawari = self._jawari.clone() if self._jawari is not None else None
        dup._rng = self._rng.clone()
        return dup

    def energy(self) -> float:
        """Compute total instantaneous squared energy stored in the delay line."""
        total = 0.0
        for s in self._delay_line:
            total += s * s
        return _flush_denormal_unchecked(total)

    def tick_with_excitation(self, external_input: float) -> tuple[float, float]:
        """Advance waveguide by one sample, injecting ``external_input``.

        Returns ``(bridge_force_output, dc_blocked_audio_output)``.
        """
        ext_raw = _validate_finite_raw("external_input", external_input)
        if self._bend_smooth_coeff > 0.0:
            self._current_bend_cents = _flush_denormal_unchecked(
                self._target_bend_cents
                + self._bend_smooth_coeff
                * (self._current_bend_cents - self._target_bend_cents)
            )
        if self._freq_smooth_coeff > 0.0:
            self._current_freq_hz = _flush_denormal_unchecked(
                self._target_freq_hz
                + self._freq_smooth_coeff
                * (self._current_freq_hz - self._target_freq_hz)
            )

        length = len(self._delay_line)
        delay = self.current_delay_samples()
        int_delay = math.floor(delay)
        frac = delay - float(int_delay)

        idx0 = (self._write_idx + length - int_delay) % length
        idx1 = (idx0 + length - 1) % length
        delayed = (1.0 - frac) * self._delay_line[idx0] + frac * self._delay_line[idx1]

        lp = (1.0 - self._damping) * delayed + self._damping * self._lp_state
        self._lp_state = _flush_denormal_unchecked(lp)
        loop_wave = _flush_denormal_unchecked(lp * self._decay)

        if self._jawari is not None:
            reflected, bridge_tap = self._jawari.reflect(loop_wave)
        else:
            reflected, bridge_tap = loop_wave, loop_wave

        ext = _clamp_finite(ext_raw, -1.0, 1.0)
        next_write = _clamp_finite(reflected + ext, -2.0, 2.0)
        self._delay_line[self._write_idx] = next_write
        self._write_idx = (self._write_idx + 1) % length

        dc_out = bridge_tap - self._dc_x1 + 0.995 * self._dc_y1
        if not math.isfinite(dc_out):
            raise IndianInstrumentError.non_finite_output()
        self._dc_x1 = bridge_tap
        self._dc_y1 = _flush_denormal_unchecked(dc_out)

        return (
            _flush_denormal_unchecked(bridge_tap),
            _flush_denormal_unchecked(self._dc_y1),
        )

    def process_sample(self) -> float:
        """Advance the waveguide by one sample and return the acoustic output."""
        return self.tick_with_excitation(0.0)[1]

    def render_block(self, output: list[float]) -> None:
        """Fill mutable ``output`` list with samples (transactional on error)."""
        n = validate_output_list(output)
        for i in range(n):
            output[i] = self.process_sample()
