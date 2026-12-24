"""Phase-locked Phase Vocoder, Formant Pitch Shifter & Resampler (``AUD02``).

Implements STFT-based time-stretching and pitch-shifting using:
- Iterative radix-2 real-input FFT/IFFT (zero external deps, zero recursion)
- Laroche & Dolson identity phase-locking around spectral magnitude peaks
- Adaptive spectral-flux transient detection with phase reset
- Optional real-cepstrum spectral envelope preservation for formant shifting
- 16-tap Hann-windowed anti-aliased sinc resampling
"""

from __future__ import annotations

import math
from collections import deque
from collections.abc import Sequence
from dataclasses import dataclass
from enum import Enum

from audio_time_pitch._fft import irfft_scalar, rfft_scalar
from audio_time_pitch.error import (
    COLA_NORM_FLOOR,
    MAX_BUFFERED_INPUT_FRAMES,
    MAX_OUTPUT_FRAMES,
    MAX_PV_STRETCH,
    MAX_TIME_RATIO,
    TimePitchError,
    WorkBudget,
    canonicalize_output_sample,
    checked_output_frames,
    checked_projected_output_frames,
    checked_scaled_frames,
    deinterleave_and_validate,
    flush_denormal,
    interleave_canonical_output,
    validate_channels,
    validate_frame_size,
    validate_int_no_bool,
    validate_pitch_semitones,
    validate_sample_rate,
    validate_time_ratio,
    validate_transient_threshold,
)

SINC_HALF_TAPS: int = 8
MAX_CEPSTRAL_ORDER: int = 128


class WindowType(Enum):
    """STFT analysis/synthesis window function."""

    RECTANGULAR = "Rectangular"
    HANN = "Hann"
    HAMMING = "Hamming"
    BLACKMAN = "Blackman"


@dataclass(frozen=True, slots=True)
class PhaseVocoderConfig:
    """Configuration for ``PhaseVocoder``."""

    sample_rate_hz: float = 48_000.0
    channels: int = 1
    time_ratio: float = 1.0
    pitch_semitones: float = 0.0
    frame_size: int = 1_024
    window: WindowType = WindowType.HANN
    phase_locking: bool = True
    transient_reset: bool = True
    transient_threshold: float = 2.5
    formant_preserving: bool = False
    cepstral_order: int = 32

    def validate(self) -> PhaseVocoderConfig:
        """Validate all configuration bounds upfront."""
        if not isinstance(self.window, WindowType):
            raise TimePitchError.invalid_parameter("window", "must be a WindowType")
        if not isinstance(self.phase_locking, bool):
            raise TimePitchError.invalid_parameter("phase_locking", "must be a bool")
        if not isinstance(self.transient_reset, bool):
            raise TimePitchError.invalid_parameter("transient_reset", "must be a bool")
        if not isinstance(self.formant_preserving, bool):
            raise TimePitchError.invalid_parameter(
                "formant_preserving", "must be a bool"
            )
        co = validate_int_no_bool("cepstral_order", self.cepstral_order)
        if co < 4 or co > MAX_CEPSTRAL_ORDER:
            raise TimePitchError.out_of_range(
                "cepstral_order", f"{co} out of [4, {MAX_CEPSTRAL_ORDER}]"
            )
        return PhaseVocoderConfig(
            sample_rate_hz=validate_sample_rate(self.sample_rate_hz),
            channels=validate_channels(self.channels),
            time_ratio=validate_time_ratio(self.time_ratio),
            pitch_semitones=validate_pitch_semitones(self.pitch_semitones),
            frame_size=validate_frame_size(self.frame_size),
            window=self.window,
            phase_locking=self.phase_locking,
            transient_reset=self.transient_reset,
            transient_threshold=validate_transient_threshold(self.transient_threshold),
            formant_preserving=self.formant_preserving,
            cepstral_order=co,
        )


class _VocoderChannelState:
    __slots__ = (
        "in_buf",
        "in_base",
        "next_a_pos",
        "prev_a_pos",
        "next_s_pos",
        "prev_s_pos",
        "ola_buf",
        "ola_norm",
        "prev_phase",
        "prev_synth_phase",
        "prev_mag",
        "flux_ema",
        "initialized",
        "pv_out_buf",
        "pv_out_base",
        "resample_pos",
    )

    def __init__(self, frame_size: int) -> None:
        bins = frame_size // 2 + 1
        self.in_buf: deque[float] = deque()
        self.in_base: int = 0
        self.next_a_pos: float = 0.0
        self.prev_a_pos: int = 0
        self.next_s_pos: float = 0.0
        self.prev_s_pos: int = 0
        self.ola_buf: list[float] = [0.0] * (frame_size * 2)
        self.ola_norm: list[float] = [0.0] * (frame_size * 2)
        self.prev_phase: list[float] = [0.0] * bins
        self.prev_synth_phase: list[float] = [0.0] * bins
        self.prev_mag: list[float] = [0.0] * bins
        self.flux_ema: float = 0.0
        self.initialized: bool = False
        self.pv_out_buf: deque[float] = deque()
        self.pv_out_base: int = 0
        self.resample_pos: float = 0.0

    def clone(self, frame_size: int, budget: WorkBudget) -> _VocoderChannelState:
        budget.charge(len(self.in_buf) + len(self.pv_out_buf) + frame_size * 4)
        st = _VocoderChannelState(frame_size)
        st.in_buf = deque(self.in_buf)
        st.in_base = self.in_base
        st.next_a_pos = self.next_a_pos
        st.prev_a_pos = self.prev_a_pos
        st.next_s_pos = self.next_s_pos
        st.prev_s_pos = self.prev_s_pos
        st.ola_buf = list(self.ola_buf)
        st.ola_norm = list(self.ola_norm)
        st.prev_phase = list(self.prev_phase)
        st.prev_synth_phase = list(self.prev_synth_phase)
        st.prev_mag = list(self.prev_mag)
        st.flux_ema = self.flux_ema
        st.initialized = self.initialized
        st.pv_out_buf = deque(self.pv_out_buf)
        st.pv_out_base = self.pv_out_base
        st.resample_pos = self.resample_pos
        return st

    def reset(self) -> None:
        self.in_buf.clear()
        self.in_base = 0
        self.next_a_pos = 0.0
        self.prev_a_pos = 0
        self.next_s_pos = 0.0
        self.prev_s_pos = 0
        self.ola_buf = [0.0] * len(self.ola_buf)
        self.ola_norm = [0.0] * len(self.ola_norm)
        self.prev_phase = [0.0] * len(self.prev_phase)
        self.prev_synth_phase = [0.0] * len(self.prev_synth_phase)
        self.prev_mag = [0.0] * len(self.prev_mag)
        self.flux_ema = 0.0
        self.initialized = False
        self.pv_out_buf.clear()
        self.pv_out_base = 0
        self.resample_pos = 0.0


def build_periodic_window(window: WindowType, n: int) -> list[float]:
    """Build a periodic analysis/synthesis window matching ``WindowType``."""
    nf = float(n)
    if window is WindowType.RECTANGULAR:
        return [1.0] * n
    if window is WindowType.HAMMING:
        return [0.54 - 0.46 * math.cos(2.0 * math.pi * float(i) / nf) for i in range(n)]
    if window is WindowType.HANN:
        return [0.5 * (1.0 - math.cos(2.0 * math.pi * float(i) / nf)) for i in range(n)]
    return [
        0.42
        - 0.5 * math.cos(2.0 * math.pi * float(i) / nf)
        + 0.08 * math.cos(4.0 * math.pi * float(i) / nf)
        for i in range(n)
    ]


def _wrap_pi(angle: float) -> float:
    two_pi = 2.0 * math.pi
    a = ((angle + math.pi) % two_pi) - math.pi
    if a == -math.pi:
        return math.pi
    return a


def _estimate_cepstral_envelope(
    mag: list[float],
    frame_size: int,
    cepstral_order: int,
    budget: WorkBudget,
) -> list[float]:
    """Estimate smooth log-spectral envelope via real-cepstrum liftering."""
    bins = len(mag)
    log_spec = [0.0] * (bins * 2)
    budget.charge(bins)
    for k in range(bins):
        log_spec[2 * k] = math.log(max(mag[k], 1.0e-6))
    ceps = irfft_scalar(log_spec, frame_size, budget)

    lifter = min(cepstral_order, frame_size // 2 - 1)
    liftered = [0.0] * frame_size
    liftered[0] = ceps[0]
    budget.charge(lifter)
    for q in range(1, lifter + 1):
        # Symmetric Hann taper on quefrency liftering to avoid spectral ringing
        w = 0.5 * (1.0 + math.cos(math.pi * float(q) / float(lifter + 1)))
        liftered[q] = ceps[q] * w
        liftered[frame_size - q] = ceps[frame_size - q] * w
    env_spec = rfft_scalar(liftered, budget)
    budget.charge(bins)
    env = [0.0] * bins
    for k in range(bins):
        v = max(-14.0, min(14.0, env_spec[2 * k]))
        env[k] = math.exp(v)
    return env


def _apply_formant_prewarp(
    mag: list[float],
    frame_size: int,
    pitch_factor: float,
    cepstral_order: int,
    budget: WorkBudget,
) -> list[float]:
    """Pre-warp spectral envelope by ``pitch_factor`` to preserve formants."""
    if abs(pitch_factor - 1.0) <= 1.0e-12:
        return mag
    bins = len(mag)
    env = _estimate_cepstral_envelope(mag, frame_size, cepstral_order, budget)
    out = [0.0] * bins
    budget.charge(bins)
    for k in range(bins):
        target_k = float(k) * pitch_factor
        if target_k >= float(bins - 1):
            env_target = env[bins - 1]
        else:
            lo = int(math.floor(target_k))
            hi = min(bins - 1, lo + 1)
            frac = target_k - float(lo)
            env_target = env[lo] * (1.0 - frac) + env[hi] * frac
        ratio = max(0.05, min(20.0, env_target / max(env[k], 1.0e-6)))
        out[k] = mag[k] * ratio
    return out


def _run_pv_channel_hops(
    state: _VocoderChannelState,
    window: list[float],
    config: PhaseVocoderConfig,
    pv_stretch: float,
    pitch_factor: float,
    budget: WorkBudget,
) -> None:
    frame_size = config.frame_size
    bins = frame_size // 2 + 1
    base_hop = float(max(1, frame_size // 4))
    if pv_stretch >= 1.0:
        ha_f = base_hop / pv_stretch
        hs_f = base_hop
    else:
        ha_f = base_hop
        hs_f = base_hop * pv_stretch

    windowed = [0.0] * frame_size
    mag = [0.0] * bins
    phase = [0.0] * bins
    synth_phase = [0.0] * bins
    is_peak = [False] * bins
    nearest_peak = [0] * bins
    spec_out = [0.0] * (bins * 2)
    nf = float(frame_size)

    while True:
        budget.charge(1)
        a_curr = max(0, round(state.next_a_pos))
        if a_curr < state.in_base:
            break
        a_local = a_curr - state.in_base
        if a_local + frame_size > len(state.in_buf):
            break

        s_curr = max(0, round(state.next_s_pos))
        if not state.initialized:
            hs_actual = 0
            ha_actual = 0
        else:
            hs_actual = min(max(0, s_curr - state.prev_s_pos), frame_size // 2)
            ha_actual = max(0, a_curr - state.prev_a_pos)

        budget.charge(frame_size)
        for i in range(frame_size):
            windowed[i] = state.in_buf[a_local + i] * window[i]
        spectrum = rfft_scalar(windowed, budget)

        pos_flux = 0.0
        total_mag = 0.0
        budget.charge(bins)
        for k in range(bins):
            re = spectrum[2 * k]
            im = spectrum[2 * k + 1]
            if not math.isfinite(re) or not math.isfinite(im):
                raise TimePitchError.non_finite_output()
            m = math.hypot(re, im)
            mag[k] = m
            phase[k] = math.atan2(im, re)
            total_mag += m
            if state.initialized and m > state.prev_mag[k]:
                pos_flux += m - state.prev_mag[k]

        if not state.initialized:
            state.flux_ema = pos_flux
            is_transient = False
        else:
            baseline = max(state.flux_ema, 1.0e-6)
            is_transient = (
                config.transient_reset
                and total_mag > 1.0e-6
                and pos_flux > config.transient_threshold * baseline
            )
            state.flux_ema = 0.85 * state.flux_ema + 0.15 * pos_flux

        if not state.initialized or is_transient:
            budget.charge(bins)
            for k in range(bins):
                synth_phase[k] = phase[k]
        elif config.phase_locking:
            budget.charge(bins)
            for k in range(bins):
                left_ok = k == 0 or mag[k] >= mag[k - 1]
                right_ok = (k + 1 == bins) or mag[k] >= mag[k + 1]
                is_peak[k] = left_ok and right_ok
            last_peak = 0
            budget.charge(bins)
            for k in range(bins):
                if is_peak[k]:
                    last_peak = k
                nearest_peak[k] = last_peak
            next_peak = bins - 1
            budget.charge(bins)
            for k in range(bins - 1, -1, -1):
                if is_peak[k]:
                    next_peak = k
                lp = nearest_peak[k]
                if not is_peak[lp] or (
                    is_peak[next_peak] and abs(next_peak - k) < abs(k - lp)
                ):
                    nearest_peak[k] = next_peak

            budget.charge(bins)
            for k in range(bins):
                if is_peak[k]:
                    omega_k = 2.0 * math.pi * float(k) / nf
                    if ha_actual > 0:
                        ha_f64 = float(ha_actual)
                        expected = omega_k * ha_f64
                        dphi = _wrap_pi(phase[k] - state.prev_phase[k] - expected)
                        inst_freq = omega_k + dphi / ha_f64
                    else:
                        inst_freq = omega_k
                    synth_phase[k] = _wrap_pi(
                        state.prev_synth_phase[k] + inst_freq * float(hs_actual)
                    )

            budget.charge(bins)
            for k in range(bins):
                if not is_peak[k]:
                    p = nearest_peak[k]
                    synth_phase[k] = _wrap_pi(
                        synth_phase[p] + (phase[k] - phase[p])
                    )
        else:
            budget.charge(bins)
            for k in range(bins):
                omega_k = 2.0 * math.pi * float(k) / nf
                if ha_actual > 0:
                    ha_f64 = float(ha_actual)
                    expected = omega_k * ha_f64
                    dphi = _wrap_pi(phase[k] - state.prev_phase[k] - expected)
                    inst_freq = omega_k + dphi / ha_f64
                else:
                    inst_freq = omega_k
                synth_phase[k] = _wrap_pi(
                    state.prev_synth_phase[k] + inst_freq * float(hs_actual)
                )

        synth_mag = (
            _apply_formant_prewarp(
                mag, frame_size, pitch_factor, config.cepstral_order, budget
            )
            if config.formant_preserving
            else mag
        )

        budget.charge(bins)
        for k in range(bins):
            m = synth_mag[k]
            if k == 0 or (frame_size % 2 == 0 and k + 1 == bins):
                spec_out[2 * k] = m * math.cos(synth_phase[k])
                spec_out[2 * k + 1] = 0.0
            else:
                spec_out[2 * k] = m * math.cos(synth_phase[k])
                spec_out[2 * k + 1] = m * math.sin(synth_phase[k])

        time_frame = irfft_scalar(spec_out, frame_size, budget)

        budget.charge(frame_size)
        for i in range(frame_size):
            s = time_frame[i]
            if not math.isfinite(s):
                raise TimePitchError.non_finite_output()
            w = window[i]
            state.ola_buf[hs_actual + i] += s * w
            state.ola_norm[hs_actual + i] += w * w

        projected_pv_len = len(state.pv_out_buf) + hs_actual
        if projected_pv_len > MAX_OUTPUT_FRAMES + 64:
            raise TimePitchError.limit_exceeded(
                "MAX_OUTPUT_FRAMES", projected_pv_len, MAX_OUTPUT_FRAMES
            )
        budget.charge(hs_actual)
        for i in range(hs_actual):
            v = (
                state.ola_buf[i] / state.ola_norm[i]
                if state.ola_norm[i] > COLA_NORM_FLOOR
                else state.ola_buf[i]
            )
            state.pv_out_buf.append(flush_denormal(v))

        if hs_actual > 0:
            total_ola = len(state.ola_buf)
            shift_len = total_ola - hs_actual
            budget.charge(shift_len)
            for i in range(shift_len):
                state.ola_buf[i] = state.ola_buf[i + hs_actual]
                state.ola_norm[i] = state.ola_norm[i + hs_actual]
            for i in range(shift_len, total_ola):
                state.ola_buf[i] = 0.0
                state.ola_norm[i] = 0.0

        state.prev_phase = list(phase)
        state.prev_synth_phase = list(synth_phase)
        state.prev_mag = list(mag)
        state.prev_a_pos = a_curr
        state.prev_s_pos = s_curr
        state.next_a_pos += ha_f
        state.next_s_pos += hs_f
        state.initialized = True

        keep_from = max(0, math.floor(state.next_a_pos))
        if keep_from > state.in_base:
            drop_count = min(keep_from - state.in_base, len(state.in_buf))
            if drop_count > 0:
                budget.charge(drop_count)
                for _ in range(drop_count):
                    state.in_buf.popleft()
                state.in_base += drop_count


def _resample_channel(
    state: _VocoderChannelState,
    pitch_factor: float,
    is_flush: bool,
    max_emit: int | None,
    budget: WorkBudget,
) -> list[float]:
    if abs(pitch_factor - 1.0) <= 1.0e-12:
        target_base = max(0, round(state.resample_pos))
        if target_base > state.pv_out_base:
            skip = min(target_base - state.pv_out_base, len(state.pv_out_buf))
            if skip > 0:
                budget.charge(skip)
                for _ in range(skip):
                    state.pv_out_buf.popleft()
                state.pv_out_base += skip
        if state.pv_out_base < target_base:
            return []

        take = (
            min(len(state.pv_out_buf), max_emit)
            if max_emit is not None
            else len(state.pv_out_buf)
        )
        out: list[float] = []
        budget.charge(take)
        for _ in range(take):
            out.append(canonicalize_output_sample(state.pv_out_buf.popleft()))
        state.pv_out_base += take
        state.resample_pos = float(state.pv_out_base)
        return out

    fc = min(1.0, 1.0 / pitch_factor)
    out = []
    limit = max_emit if max_emit is not None else (1 << 60)

    while len(out) < limit:
        budget.charge(1)
        pos = state.resample_pos
        center_global = max(0, math.floor(pos))
        frac = pos - float(center_global)
        right_needed = center_global + SINC_HALF_TAPS
        avail_end = state.pv_out_base + len(state.pv_out_buf)
        if right_needed >= avail_end and not is_flush:
            break

        acc = 0.0
        weight_sum = 0.0
        budget.charge(SINC_HALF_TAPS * 2)
        for k in range(-SINC_HALF_TAPS + 1, SINC_HALF_TAPS + 1):
            idx_i = center_global + k
            if idx_i < state.pv_out_base or idx_i >= avail_end:
                sample = 0.0
            else:
                sample = state.pv_out_buf[idx_i - state.pv_out_base]
            x = float(k) - frac
            if abs(x) >= float(SINC_HALF_TAPS):
                win = 0.0
            else:
                win = 0.5 * (1.0 + math.cos(math.pi * x / float(SINC_HALF_TAPS)))
            sinc = (
                fc
                if abs(x) < 1.0e-12
                else math.sin(math.pi * fc * x) / (math.pi * x)
            )
            w = sinc * win
            acc += sample * w
            weight_sum += w

        val = acc / weight_sum if abs(weight_sum) > 1.0e-12 else 0.0
        out.append(canonicalize_output_sample(val))
        state.resample_pos += pitch_factor

        keep_from = max(0, math.floor(state.resample_pos) - SINC_HALF_TAPS)
        if keep_from > state.pv_out_base:
            drop_count = min(keep_from - state.pv_out_base, len(state.pv_out_buf))
            if drop_count > 0:
                budget.charge(drop_count)
                for _ in range(drop_count):
                    state.pv_out_buf.popleft()
                state.pv_out_base += drop_count

    return out


class PhaseVocoder:
    """Streaming-safe, phase-locked Phase Vocoder (``AUD02``)."""

    __slots__ = (
        "_config",
        "_window",
        "_channels_state",
        "_total_in_frames",
        "_total_out_frames",
        "_target_out_frames_f",
        "_target_pv_frames_f",
    )

    def __init__(self, config: PhaseVocoderConfig) -> None:
        if not isinstance(config, PhaseVocoderConfig):
            raise TimePitchError.invalid_parameter(
                "config", "must be a PhaseVocoderConfig"
            )
        validated = config.validate()
        self._config = validated
        self._window = build_periodic_window(validated.window, validated.frame_size)
        self._channels_state = [
            _VocoderChannelState(validated.frame_size)
            for _ in range(validated.channels)
        ]
        self._total_in_frames = 0
        self._total_out_frames = 0
        self._target_out_frames_f = 0.0
        self._target_pv_frames_f = 0.0

    def config(self) -> PhaseVocoderConfig:
        """Return active validated configuration."""
        return self._config

    def total_in_frames(self) -> int:
        """Total input frames accepted since construction / ``reset``."""
        return self._total_in_frames

    def total_out_frames(self) -> int:
        """Total output frames emitted since construction / ``reset``."""
        return self._total_out_frames

    def _pitch_factor(self) -> float:
        return 2.0 ** (self._config.pitch_semitones / 12.0)

    def _reprice_targets(self, new_ratio: float, new_semitones: float) -> None:
        s0 = self._channels_state[0]
        new_pf = 2.0 ** (new_semitones / 12.0)
        new_pv_stretch = new_ratio * new_pf
        unconsumed_in = float(self._total_in_frames) - s0.next_a_pos
        emitted_pv_end = float(s0.pv_out_base + len(s0.pv_out_buf))
        staged_pv_end = (
            max(emitted_pv_end, s0.next_s_pos) if s0.initialized else emitted_pv_end
        )
        unconsumed_pv = max(0.0, staged_pv_end - s0.resample_pos)
        self._target_pv_frames_f = staged_pv_end + unconsumed_in * new_pv_stretch
        self._target_out_frames_f = (
            float(self._total_out_frames)
            + (unconsumed_pv / new_pf)
            + unconsumed_in * new_ratio
        )

    def set_time_ratio(self, ratio: float) -> None:
        """Atomically update ``time_ratio`` and re-price buffered input."""
        r = validate_time_ratio(ratio)
        self._reprice_targets(r, self._config.pitch_semitones)
        c = self._config
        self._config = PhaseVocoderConfig(
            sample_rate_hz=c.sample_rate_hz,
            channels=c.channels,
            time_ratio=r,
            pitch_semitones=c.pitch_semitones,
            frame_size=c.frame_size,
            window=c.window,
            phase_locking=c.phase_locking,
            transient_reset=c.transient_reset,
            transient_threshold=c.transient_threshold,
            formant_preserving=c.formant_preserving,
            cepstral_order=c.cepstral_order,
        )

    def set_pitch_semitones(self, semitones: float) -> None:
        """Atomically update ``pitch_semitones`` and re-price buffered input."""
        p = validate_pitch_semitones(semitones)
        self._reprice_targets(self._config.time_ratio, p)
        c = self._config
        self._config = PhaseVocoderConfig(
            sample_rate_hz=c.sample_rate_hz,
            channels=c.channels,
            time_ratio=c.time_ratio,
            pitch_semitones=p,
            frame_size=c.frame_size,
            window=c.window,
            phase_locking=c.phase_locking,
            transient_reset=c.transient_reset,
            transient_threshold=c.transient_threshold,
            formant_preserving=c.formant_preserving,
            cepstral_order=c.cepstral_order,
        )

    def reset(self) -> None:
        """Reset all streaming buffers and phase accumulators."""
        for st in self._channels_state:
            st.reset()
        self._total_in_frames = 0
        self._total_out_frames = 0
        self._target_out_frames_f = 0.0
        self._target_pv_frames_f = 0.0

    def process(self, input_samples: Sequence[float]) -> list[float]:
        """Process interleaved samples; state remains unchanged on error."""
        return self._process_with_budget(input_samples, WorkBudget())

    def _process_with_budget(
        self, input_samples: Sequence[float], budget: WorkBudget
    ) -> list[float]:
        ch_count = self._config.channels
        if isinstance(input_samples, (str, bytes, bytearray)) or not isinstance(
            input_samples, Sequence
        ):
            raise TimePitchError.shape_mismatch("input must be a sequence of floats")
        if len(input_samples) % ch_count != 0:
            raise TimePitchError.shape_mismatch(
                f"input length {len(input_samples)} not divisible by {ch_count}"
            )
        input_frames = len(input_samples) // ch_count
        checked_output_frames(input_frames, self._config.time_ratio)
        pitch_factor = self._pitch_factor()
        pv_stretch = self._config.time_ratio * pitch_factor
        checked_scaled_frames(input_frames, pv_stretch, MAX_PV_STRETCH)
        if input_frames == 0:
            return []

        buffered_before = len(self._channels_state[0].in_buf)
        projected_buf = buffered_before + input_frames
        if projected_buf > MAX_BUFFERED_INPUT_FRAMES:
            raise TimePitchError.limit_exceeded(
                "MAX_BUFFERED_INPUT_FRAMES", projected_buf, MAX_BUFFERED_INPUT_FRAMES
            )
        checked_projected_output_frames(
            projected_buf, self._config.time_ratio, MAX_TIME_RATIO
        )
        checked_projected_output_frames(projected_buf, pv_stretch, MAX_PV_STRETCH)

        planar = deinterleave_and_validate(input_samples, ch_count, budget)

        next_states = [
            st.clone(self._config.frame_size, budget) for st in self._channels_state
        ]
        ch_outputs: list[list[float]] = []
        for c, st in enumerate(next_states):
            budget.charge(1)
            st.in_buf.extend(planar[c])
            _run_pv_channel_hops(
                st, self._window, self._config, pv_stretch, pitch_factor, budget
            )
            resampled = _resample_channel(st, pitch_factor, False, None, budget)
            ch_outputs.append(resampled)

        out_frames = len(ch_outputs[0]) if ch_outputs else 0
        for ch_out in ch_outputs:
            if len(ch_out) != out_frames:
                raise TimePitchError.shape_mismatch(
                    "channel output frame mismatch in PhaseVocoder"
                )

        out = interleave_canonical_output(ch_outputs, out_frames, ch_count, budget)
        self._channels_state = next_states
        self._total_in_frames += input_frames
        self._target_out_frames_f += float(input_frames) * self._config.time_ratio
        self._target_pv_frames_f += float(input_frames) * pv_stretch
        self._total_out_frames += out_frames
        return out

    def flush(self) -> list[float]:
        """Flush remaining buffered audio at end of stream; atomic on error."""
        return self._flush_with_budget(WorkBudget())

    def _flush_with_budget(self, budget: WorkBudget) -> list[float]:
        if self._total_in_frames == 0 and not self._channels_state[0].in_buf:
            return []

        target_total = max(0, round(self._target_out_frames_f))
        remaining_frames = max(0, target_total - self._total_out_frames)
        if remaining_frames > MAX_OUTPUT_FRAMES:
            raise TimePitchError.limit_exceeded(
                "MAX_OUTPUT_FRAMES", remaining_frames, MAX_OUTPUT_FRAMES
            )

        pitch_factor = self._pitch_factor()
        pv_stretch = self._config.time_ratio * pitch_factor
        frame_size = self._config.frame_size
        ch_count = self._config.channels
        needed_pv_total = max(
            math.ceil(self._target_pv_frames_f) + SINC_HALF_TAPS + 4,
            math.ceil(
                self._channels_state[0].resample_pos
                + float(remaining_frames) * pitch_factor
            )
            + SINC_HALF_TAPS
            + 4,
        )

        next_states = [st.clone(frame_size, budget) for st in self._channels_state]
        ch_outputs: list[list[float]] = []

        for st in next_states:
            budget.charge(1)
            remaining_pv = max(0, needed_pv_total - st.pv_out_base)
            if remaining_pv > MAX_OUTPUT_FRAMES + 64:
                raise TimePitchError.limit_exceeded(
                    "MAX_OUTPUT_FRAMES", remaining_pv, MAX_OUTPUT_FRAMES
                )
            while st.pv_out_base + len(st.pv_out_buf) < needed_pv_total:
                budget.charge(1)
                a_nom_global = max(0, round(st.next_a_pos))
                a_nom_local = max(0, a_nom_global - st.in_base)
                min_len = a_nom_local + frame_size
                if len(st.in_buf) < min_len:
                    pad = min_len - len(st.in_buf)
                    budget.charge(pad)
                    st.in_buf.extend([0.0] * pad)
                before = len(st.pv_out_buf)
                _run_pv_channel_hops(
                    st, self._window, self._config, pv_stretch, pitch_factor, budget
                )
                if len(st.pv_out_buf) == before:
                    missing = max(
                        0, needed_pv_total - (st.pv_out_base + len(st.pv_out_buf))
                    )
                    take = min(missing, frame_size)
                    budget.charge(take)
                    for i in range(take):
                        v = (
                            st.ola_buf[i] / st.ola_norm[i]
                            if st.ola_norm[i] > COLA_NORM_FLOOR
                            else st.ola_buf[i]
                        )
                        st.pv_out_buf.append(flush_denormal(v))
                    if take < missing:
                        pad = missing - take
                        budget.charge(pad)
                        st.pv_out_buf.extend([0.0] * pad)
                    break

            out_ch = _resample_channel(
                st, pitch_factor, True, remaining_frames, budget
            )
            del out_ch[remaining_frames:]
            ch_outputs.append(out_ch)

        out = interleave_canonical_output(
            ch_outputs, remaining_frames, ch_count, budget
        )
        for st in next_states:
            st.reset()
        self._channels_state = next_states
        self._total_in_frames = 0
        self._total_out_frames = 0
        self._target_out_frames_f = 0.0
        self._target_pv_frames_f = 0.0
        return out

    @classmethod
    def render_offline(
        cls, config: PhaseVocoderConfig, input_samples: Sequence[float]
    ) -> list[float]:
        """Single-shot offline Phase Vocoder rendering helper."""
        if not isinstance(config, PhaseVocoderConfig):
            raise TimePitchError.invalid_parameter(
                "config", "must be a PhaseVocoderConfig"
            )
        validated = config.validate()
        ch_count = validated.channels
        if isinstance(input_samples, (str, bytes, bytearray)) or not isinstance(
            input_samples, Sequence
        ):
            raise TimePitchError.shape_mismatch("input must be a sequence of floats")
        if len(input_samples) % ch_count != 0:
            raise TimePitchError.shape_mismatch(
                f"input length {len(input_samples)} not divisible by {ch_count}"
            )
        input_frames = len(input_samples) // ch_count
        checked_output_frames(input_frames, validated.time_ratio)
        pitch_factor = 2.0 ** (validated.pitch_semitones / 12.0)
        checked_scaled_frames(
            input_frames, validated.time_ratio * pitch_factor, MAX_PV_STRETCH
        )
        if input_frames == 0:
            return []
        proc = cls(validated)
        out = proc.process(input_samples)
        out.extend(proc.flush())
        return out


@dataclass(frozen=True, slots=True)
class PitchShifterConfig:
    """High-level configuration for ``PitchShifter``."""

    sample_rate_hz: float = 48_000.0
    channels: int = 1
    pitch_semitones: float = 0.0
    frame_size: int = 1_024
    formant_preserving: bool = True
    cepstral_order: int = 32
    phase_locking: bool = True
    transient_reset: bool = True

    def validate(self) -> PitchShifterConfig:
        """Validate all configuration bounds upfront."""
        pv = PhaseVocoderConfig(
            sample_rate_hz=self.sample_rate_hz,
            channels=self.channels,
            time_ratio=1.0,
            pitch_semitones=self.pitch_semitones,
            frame_size=self.frame_size,
            phase_locking=self.phase_locking,
            transient_reset=self.transient_reset,
            formant_preserving=self.formant_preserving,
            cepstral_order=self.cepstral_order,
        ).validate()
        return PitchShifterConfig(
            sample_rate_hz=pv.sample_rate_hz,
            channels=pv.channels,
            pitch_semitones=pv.pitch_semitones,
            frame_size=pv.frame_size,
            formant_preserving=pv.formant_preserving,
            cepstral_order=pv.cepstral_order,
            phase_locking=pv.phase_locking,
            transient_reset=pv.transient_reset,
        )


class PitchShifter:
    """Streaming and offline pitch shifter with optional formant preservation."""

    __slots__ = ("_vocoder",)

    def __init__(self, config: PitchShifterConfig) -> None:
        if not isinstance(config, PitchShifterConfig):
            raise TimePitchError.invalid_parameter(
                "config", "must be a PitchShifterConfig"
            )
        v = config.validate()
        pv_cfg = PhaseVocoderConfig(
            sample_rate_hz=v.sample_rate_hz,
            channels=v.channels,
            time_ratio=1.0,
            pitch_semitones=v.pitch_semitones,
            frame_size=v.frame_size,
            phase_locking=v.phase_locking,
            transient_reset=v.transient_reset,
            formant_preserving=v.formant_preserving,
            cepstral_order=v.cepstral_order,
        )
        self._vocoder = PhaseVocoder(pv_cfg)

    def process(self, input_samples: Sequence[float]) -> list[float]:
        """Process interleaved audio frames."""
        return self._vocoder.process(input_samples)

    def flush(self) -> list[float]:
        """Flush buffered pitch-shifted tail."""
        return self._vocoder.flush()

    def reset(self) -> None:
        """Reset streaming state."""
        self._vocoder.reset()

    def set_pitch_semitones(self, semitones: float) -> None:
        """Atomically update pitch shift in semitones."""
        self._vocoder.set_pitch_semitones(semitones)

    @classmethod
    def render_offline(
        cls, config: PitchShifterConfig, input_samples: Sequence[float]
    ) -> list[float]:
        """Single-shot offline pitch-shift helper."""
        if not isinstance(config, PitchShifterConfig):
            raise TimePitchError.invalid_parameter(
                "config", "must be a PitchShifterConfig"
            )
        proc = cls(config)
        out = proc.process(input_samples)
        out.extend(proc.flush())
        return out
