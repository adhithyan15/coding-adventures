"""Split-Band De-Esser (``DeEsser``, ``AUD03``)."""

from __future__ import annotations

import math
from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass

from audio_restoration.error import (
    MAX_DEESS_FREQ_HZ,
    MAX_DEESS_RATIO,
    MIN_DEESS_FREQ_HZ,
    MIN_DEESS_RATIO,
    NYQUIST_GUARD_RATIO,
    BiquadCoeffs,
    BiquadState,
    RestorationError,
    WorkBudget,
    finalize_biquad,
    finish_output_sample,
    flush_denormal_unchecked,
    validate_channels,
    validate_finite_range,
    validate_mono_samples_with_budget,
    validate_mutable_sequence_bounds,
    validate_positive_nonzero,
    validate_sample_rate,
    validate_sequence_bounds,
    write_back_inplace,
)

_FRAC_1_SQRT_2: float = 1.0 / math.sqrt(2.0)


@dataclass(frozen=True, slots=True)
class DeEsserConfig:
    """Configuration for ``DeEsser``."""

    sibilance_freq_hz: float = 6_000.0
    q: float = 1.5
    threshold_db: float = -24.0
    ratio: float = 4.0
    attack_ms: float = 2.0
    release_ms: float = 50.0
    max_reduction_db: float = 12.0


class _DeEssChannelState:
    __slots__ = ("lp1", "lp2", "hp1", "hp2", "bp", "rms_sq", "gain_env")

    def __init__(self) -> None:
        self.lp1 = BiquadState()
        self.lp2 = BiquadState()
        self.hp1 = BiquadState()
        self.hp2 = BiquadState()
        self.bp = BiquadState()
        self.rms_sq: float = 0.0
        self.gain_env: float = 1.0

    def clone(self) -> _DeEssChannelState:
        st = _DeEssChannelState()
        st.lp1 = self.lp1.clone()
        st.lp2 = self.lp2.clone()
        st.hp1 = self.hp1.clone()
        st.hp2 = self.hp2.clone()
        st.bp = self.bp.clone()
        st.rms_sq = self.rms_sq
        st.gain_env = self.gain_env
        return st

    def reset(self) -> None:
        self.lp1.reset()
        self.lp2.reset()
        self.hp1.reset()
        self.hp2.reset()
        self.bp.reset()
        self.rms_sq = 0.0
        self.gain_env = 1.0


def _design_butterworth_lpf_hpf(
    sr: float, freq_hz: float
) -> tuple[BiquadCoeffs, BiquadCoeffs]:
    w0 = (2.0 * math.pi * freq_hz) / sr
    cos_w0 = math.cos(w0)
    sin_w0 = math.sin(w0)
    alpha = sin_w0 / (2.0 * _FRAC_1_SQRT_2)
    if not math.isfinite(alpha) or alpha <= 0.0:
        raise RestorationError.unstable_filter("invalid Butterworth crossover alpha")
    lp = finalize_biquad(
        (1.0 - cos_w0) * 0.5,
        1.0 - cos_w0,
        (1.0 - cos_w0) * 0.5,
        1.0 + alpha,
        -2.0 * cos_w0,
        1.0 - alpha,
    )
    hp = finalize_biquad(
        (1.0 + cos_w0) * 0.5,
        -(1.0 + cos_w0),
        (1.0 + cos_w0) * 0.5,
        1.0 + alpha,
        -2.0 * cos_w0,
        1.0 - alpha,
    )
    return lp, hp


def _design_bandpass(sr: float, freq_hz: float, q: float) -> BiquadCoeffs:
    w0 = (2.0 * math.pi * freq_hz) / sr
    cos_w0 = math.cos(w0)
    sin_w0 = math.sin(w0)
    alpha = sin_w0 / (2.0 * q)
    if not math.isfinite(alpha) or alpha <= 0.0:
        raise RestorationError.unstable_filter("invalid bandpass detector alpha")
    return finalize_biquad(alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha)


def _time_coeff(ms: float, sr: float) -> float:
    samples = (ms * 0.001) * sr
    if not math.isfinite(samples) or samples <= 0.0:
        return 0.0
    return max(0.0, min(1.0, math.exp(-1.0 / samples)))


class DeEsser:
    """Self-contained pole-checked Split-Band De-Esser (``AUD03``)."""

    __slots__ = (
        "_sample_rate_hz",
        "_channels",
        "_config",
        "_lp_coeffs",
        "_hp_coeffs",
        "_bp_coeffs",
        "_attack_coeff",
        "_release_coeff",
        "_states",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        channels: int,
        config: DeEsserConfig | None = None,
    ) -> None:
        cfg = DeEsserConfig() if config is None else config
        if not isinstance(cfg, DeEsserConfig):
            raise RestorationError.invalid_parameter(
                "config", "must be a DeEsserConfig"
            )
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channels(channels)
        sib_freq = validate_finite_range(
            "sibilance_freq_hz",
            cfg.sibilance_freq_hz,
            MIN_DEESS_FREQ_HZ,
            MAX_DEESS_FREQ_HZ,
        )
        nyquist_limit = NYQUIST_GUARD_RATIO * sr
        if sib_freq >= nyquist_limit:
            raise RestorationError.invalid_parameter(
                "sibilance_freq_hz",
                f"{sib_freq} Hz must be below Nyquist guard {nyquist_limit} Hz",
            )
        q = validate_positive_nonzero("q", cfg.q, 0.5, 10.0)
        threshold_db = validate_finite_range(
            "threshold_db", cfg.threshold_db, -60.0, 0.0
        )
        ratio = validate_positive_nonzero(
            "ratio", cfg.ratio, MIN_DEESS_RATIO, MAX_DEESS_RATIO
        )
        attack_ms = validate_positive_nonzero("attack_ms", cfg.attack_ms, 0.1, 100.0)
        release_ms = validate_positive_nonzero(
            "release_ms", cfg.release_ms, 5.0, 500.0
        )
        max_reduction_db = validate_finite_range(
            "max_reduction_db", cfg.max_reduction_db, 0.0, 24.0
        )

        crossover_hz = max(1_000.0, min(0.45 * sr, sib_freq * 0.65))
        lp_coeffs, hp_coeffs = _design_butterworth_lpf_hpf(sr, crossover_hz)
        bp_coeffs = _design_bandpass(sr, sib_freq, q)

        self._sample_rate_hz = sr
        self._channels = ch
        self._config = DeEsserConfig(
            sibilance_freq_hz=sib_freq,
            q=q,
            threshold_db=threshold_db,
            ratio=ratio,
            attack_ms=attack_ms,
            release_ms=release_ms,
            max_reduction_db=max_reduction_db,
        )
        self._lp_coeffs = lp_coeffs
        self._hp_coeffs = hp_coeffs
        self._bp_coeffs = bp_coeffs
        self._attack_coeff = _time_coeff(attack_ms, sr)
        self._release_coeff = _time_coeff(release_ms, sr)
        self._states = [_DeEssChannelState() for _ in range(ch)]

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._sample_rate_hz

    def channels(self) -> int:
        """Configured channel count."""
        return self._channels

    def max_pole_radius(self) -> float:
        """Maximum discrete pole radius across crossover and detector (``< 1.0``)."""
        return max(
            self._lp_coeffs.max_pole_radius,
            self._hp_coeffs.max_pole_radius,
            self._bp_coeffs.max_pole_radius,
        )

    def config(self) -> DeEsserConfig:
        """Configured parameters."""
        return self._config

    def reset(self) -> None:
        """Reset all crossover, detector, and envelope states."""
        for st in self._states:
            st.reset()

    def clone(self) -> DeEsser:
        """Return a deep copy for staged transactional execution."""
        copy = DeEsser(self._sample_rate_hz, self._channels, self._config)
        copy._states = [st.clone() for st in self._states]
        return copy

    def process(self, channel_idx: int, samples: Sequence[float]) -> list[float]:
        """Process a single channel slice, returning a de-essed buffer."""
        seq = validate_sequence_bounds(samples, "sample")
        out = list(seq)
        budget = WorkBudget()
        self.process_channel_with_budget(channel_idx, out, budget)
        return out

    def process_inplace(
        self, channel_idx: int, samples: MutableSequence[float]
    ) -> None:
        """Process a single channel slice in-place atomically."""
        buf = validate_mutable_sequence_bounds(samples, "sample")
        budget = WorkBudget()
        self.process_channel_with_budget(channel_idx, buf, budget)

    def process_channel_with_budget(
        self,
        channel_idx: int,
        samples: MutableSequence[float],
        budget: WorkBudget,
    ) -> None:
        """Process a channel slice in-place charging ``budget``."""
        if (
            isinstance(channel_idx, bool)
            or not isinstance(channel_idx, int)
            or channel_idx < 0
            or channel_idx >= self._channels
        ):
            raise RestorationError.shape_mismatch(
                f"channel index {channel_idx} out of range ({self._channels} channels)"
            )
        buf = validate_mutable_sequence_bounds(samples, "sample")
        validate_mono_samples_with_budget(buf, "sample", budget)
        if not buf:
            return

        st = self._states[channel_idx].clone()
        staged: list[float] = []
        slope = 1.0 - (1.0 / self._config.ratio)
        rms_alpha = min(self._attack_coeff, self._release_coeff)
        thresh = self._config.threshold_db
        max_gr = self._config.max_reduction_db

        for raw in samples:
            budget.charge(1)
            x = flush_denormal_unchecked(float(raw))
            lo1 = st.lp1.process_sample(self._lp_coeffs, x)
            lo = st.lp2.process_sample(self._lp_coeffs, lo1)
            hi1 = st.hp1.process_sample(self._hp_coeffs, x)
            hi = st.hp2.process_sample(self._hp_coeffs, hi1)

            det = st.bp.process_sample(self._bp_coeffs, x)
            det_sq = det * det
            if not math.isfinite(det_sq):
                raise RestorationError.non_finite_output()
            next_rms_sq = flush_denormal_unchecked(
                rms_alpha * st.rms_sq + (1.0 - rms_alpha) * det_sq
            )
            st.rms_sq = next_rms_sq

            rms_db = (
                -240.0 if next_rms_sq <= 1.0e-24 else 10.0 * math.log10(next_rms_sq)
            )
            target_gr_db = (
                min((rms_db - thresh) * slope, max_gr) if rms_db > thresh else 0.0
            )
            target_gain = max(0.0, min(1.0, 10.0 ** (-target_gr_db / 20.0)))
            env_coeff = (
                self._attack_coeff
                if target_gain < st.gain_env
                else self._release_coeff
            )
            st.gain_env = max(
                0.0, min(1.0, env_coeff * st.gain_env + (1.0 - env_coeff) * target_gain)
            )
            staged.append(finish_output_sample(lo + st.gain_env * hi))

        write_back_inplace(buf, staged)
        self._states[channel_idx] = st
