"""Spectral Noise Reduction (``SpectralDenoiser``, ``AUD03``)."""

from __future__ import annotations

import math
from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass

from audio_restoration._fft import irfft_scalar, rfft_scalar
from audio_restoration.error import (
    COLA_NORM_FLOOR,
    MAX_FFT_SIZE,
    MAX_FREQ_SMOOTHING_BINS,
    MAX_NOISE_STAT_FRAMES,
    MAX_REDUCTION_DB,
    MIN_FFT_SIZE,
    RestorationError,
    WorkBudget,
    db_to_linear_clamped,
    finish_output_sample,
    flush_denormal_unchecked,
    validate_finite_range,
    validate_int_no_bool,
    validate_mono_samples_with_budget,
    validate_mutable_sequence_bounds,
    validate_sample_rate,
    validate_sequence_bounds,
    write_back_inplace,
)


@dataclass(frozen=True, slots=True)
class SpectralDenoiserConfig:
    """Configuration for ``SpectralDenoiser``."""

    sample_rate_hz: float = 48_000.0
    fft_size: int = 2_048
    hop_size: int = 512
    reduction_db: float = 18.0
    sensitivity: float = 1.0
    freq_smoothing_bins: int = 3
    time_smoothing: float = 0.7
    oversubtraction: float = 1.0


def _build_hann_window(n_fft: int) -> list[float]:
    if n_fft <= 1:
        return [1.0] * n_fft
    m = float(n_fft - 1)
    return [0.5 * (1.0 - math.cos(2.0 * math.pi * float(n) / m)) for n in range(n_fft)]


class SpectralDenoiser:
    """STFT Spectral Noise Reduction processor (``AUD03``)."""

    __slots__ = (
        "_config",
        "_gain_floor",
        "_window",
        "_noise_power",
        "_prev_gain",
        "_prev_gamma",
    )

    def __init__(self, config: SpectralDenoiserConfig | None = None) -> None:
        cfg = SpectralDenoiserConfig() if config is None else config
        if not isinstance(cfg, SpectralDenoiserConfig):
            raise RestorationError.invalid_parameter(
                "config", "must be a SpectralDenoiserConfig"
            )
        sr = validate_sample_rate(cfg.sample_rate_hz)
        nf = validate_int_no_bool("fft_size", cfg.fft_size)
        if nf < 0:
            raise RestorationError.invalid_parameter("fft_size", "must be >= 64")
        if nf == 0:
            raise RestorationError.zero_dimension("fft_size")
        if nf < MIN_FFT_SIZE:
            raise RestorationError.invalid_parameter(
                "fft_size", f"{nf} < MIN_FFT_SIZE ({MIN_FFT_SIZE})"
            )
        if nf > MAX_FFT_SIZE:
            raise RestorationError.limit_exceeded("MAX_FFT_SIZE", nf, MAX_FFT_SIZE)
        if (nf & (nf - 1)) != 0:
            raise RestorationError.invalid_parameter(
                "fft_size", f"fft_size {nf} must be a power of two"
            )
        hop = validate_int_no_bool("hop_size", cfg.hop_size)
        if hop < 0:
            raise RestorationError.invalid_parameter("hop_size", "must be > 0")
        if hop == 0:
            raise RestorationError.zero_dimension("hop_size")
        min_hop = max(1, nf // 8)
        max_hop = nf // 2
        if hop < min_hop or hop > max_hop:
            raise RestorationError.invalid_parameter(
                "hop_size", f"hop_size {hop} must be in [{min_hop}, {max_hop}]"
            )
        reduction_db = validate_finite_range(
            "reduction_db", cfg.reduction_db, 0.0, MAX_REDUCTION_DB
        )
        sensitivity = validate_finite_range("sensitivity", cfg.sensitivity, 0.1, 20.0)
        fsb = validate_int_no_bool("freq_smoothing_bins", cfg.freq_smoothing_bins)
        if fsb < 0:
            raise RestorationError.invalid_parameter(
                "freq_smoothing_bins", "must be >= 0"
            )
        if fsb > MAX_FREQ_SMOOTHING_BINS:
            raise RestorationError.limit_exceeded(
                "MAX_FREQ_SMOOTHING_BINS", fsb, MAX_FREQ_SMOOTHING_BINS
            )
        time_smoothing = validate_finite_range(
            "time_smoothing", cfg.time_smoothing, 0.0, 0.99
        )
        oversubtraction = validate_finite_range(
            "oversubtraction", cfg.oversubtraction, 1.0, 5.0
        )

        bins = nf // 2 + 1
        self._config = SpectralDenoiserConfig(
            sample_rate_hz=sr,
            fft_size=nf,
            hop_size=hop,
            reduction_db=reduction_db,
            sensitivity=sensitivity,
            freq_smoothing_bins=fsb,
            time_smoothing=time_smoothing,
            oversubtraction=oversubtraction,
        )
        self._gain_floor = db_to_linear_clamped(-reduction_db)
        self._window = _build_hann_window(nf)
        self._noise_power: list[float] | None = None
        self._prev_gain = [1.0] * bins
        self._prev_gamma = [1.0] * bins

    def config(self) -> SpectralDenoiserConfig:
        """Configured parameters."""
        return self._config

    def has_noise_profile(self) -> bool:
        """Whether a noise profile has been captured."""
        return self._noise_power is not None

    def noise_profile(self) -> tuple[float, ...] | None:
        """Captured per-bin noise power spectrum (if captured)."""
        return None if self._noise_power is None else tuple(self._noise_power)

    def reset_temporal_state(self) -> None:
        """Reset decision-directed tracking state while keeping noise profile."""
        bins = self._config.fft_size // 2 + 1
        self._prev_gain = [1.0] * bins
        self._prev_gamma = [1.0] * bins

    def clone(self) -> SpectralDenoiser:
        """Return a deep copy for staged transactional execution."""
        copy = SpectralDenoiser(self._config)
        copy._noise_power = (
            None if self._noise_power is None else list(self._noise_power)
        )
        copy._prev_gain = list(self._prev_gain)
        copy._prev_gamma = list(self._prev_gamma)
        return copy

    def capture_noise_profile(self, noise_only: Sequence[float]) -> None:
        """Capture a stationary noise profile from a noise-only slice."""
        seq = validate_sequence_bounds(noise_only, "noise_only")
        if not seq:
            raise RestorationError.zero_dimension("noise_only")
        budget = WorkBudget()
        validate_mono_samples_with_budget(seq, "noise_only", budget)

        nf = self._config.fft_size
        hop = self._config.hop_size
        bins = nf // 2 + 1
        clean = [flush_denormal_unchecked(float(s)) for s in noise_only]

        frame_powers: list[list[float]] = []
        if len(clean) < nf:
            padded = [0.0] * nf
            for i, s in enumerate(clean):
                padded[i] = s * self._window[i]
            spec = rfft_scalar(padded, budget)
            p_k = [
                spec[2 * k] * spec[2 * k] + spec[2 * k + 1] * spec[2 * k + 1]
                for k in range(bins)
            ]
            frame_powers.append(p_k)
        else:
            pos = 0
            while pos + nf <= len(clean):
                budget.charge(nf)
                frame = [clean[pos + i] * self._window[i] for i in range(nf)]
                spec = rfft_scalar(frame, budget)
                budget.charge(bins)
                p_k = [
                    spec[2 * k] * spec[2 * k] + spec[2 * k + 1] * spec[2 * k + 1]
                    for k in range(bins)
                ]
                frame_powers.append(p_k)
                pos += hop

        num_frames = len(frame_powers)
        mean_power = [0.0] * bins
        for fp in frame_powers:
            budget.charge(bins)
            for k in range(bins):
                mean_power[k] += fp[k]
        for k in range(bins):
            mean_power[k] /= float(num_frames)

        stride = max(
            1, (num_frames + MAX_NOISE_STAT_FRAMES - 1) // MAX_NOISE_STAT_FRAMES
        )
        sampled_indices = list(range(0, num_frames, stride))[:MAX_NOISE_STAT_FRAMES]
        profile = [0.0] * bins
        for k in range(bins):
            budget.charge(len(sampled_indices))
            vals = sorted(frame_powers[idx][k] for idx in sampled_indices)
            mid = len(vals) // 2
            med = vals[mid] if len(vals) % 2 == 1 else 0.5 * (vals[mid - 1] + vals[mid])
            profile[k] = max(1.0e-24, 0.5 * (mean_power[k] + med))

        self._noise_power = profile
        self.reset_temporal_state()

    def process(self, samples: Sequence[float]) -> list[float]:
        """Process a mono slice, returning a denoised buffer (atomic on error)."""
        seq = validate_sequence_bounds(samples, "sample")
        out = list(seq)
        budget = WorkBudget()
        self.process_with_budget(out, budget)
        return out

    def process_inplace(self, samples: MutableSequence[float]) -> None:
        """Process a mono slice in-place atomically."""
        buf = validate_mutable_sequence_bounds(samples, "sample")
        budget = WorkBudget()
        self.process_with_budget(buf, budget)

    def process_with_budget(
        self, samples: MutableSequence[float], budget: WorkBudget
    ) -> None:
        """Process a mono slice in-place charging ``budget``."""
        buf = validate_mutable_sequence_bounds(samples, "sample")
        if self._noise_power is None:
            raise RestorationError.missing_noise_profile()
        validate_mono_samples_with_budget(buf, "sample", budget)
        if not buf:
            return

        noise_profile = self._noise_power
        n = len(buf)
        nf = self._config.fft_size
        hop = self._config.hop_size
        bins = nf // 2 + 1
        pad = nf - hop
        min_padded = n + 2 * pad
        remainder = max(0, min_padded - nf) % hop
        extra_tail = 0 if remainder == 0 else hop - remainder
        padded_len = min_padded + extra_tail
        num_frames = 1 + (padded_len - nf) // hop

        budget.charge(padded_len)
        padded = [0.0] * padded_len
        for i, s in enumerate(buf):
            padded[pad + i] = flush_denormal_unchecked(float(s))

        ola_buf = [0.0] * padded_len
        ola_norm = [0.0] * padded_len
        windowed = [0.0] * nf
        raw_gain = [1.0] * bins
        smoothed_gain = [1.0] * bins
        staged_prev_gain = list(self._prev_gain)
        staged_prev_gamma = list(self._prev_gamma)

        alpha_t = self._config.time_smoothing
        smooth_radius = self._config.freq_smoothing_bins
        g_min = self._gain_floor
        sens = self._config.sensitivity * self._config.oversubtraction

        for m in range(num_frames):
            start = m * hop
            budget.charge(nf)
            for k in range(nf):
                windowed[k] = padded[start + k] * self._window[k]
            spec = rfft_scalar(windowed, budget)

            budget.charge(bins)
            for k in range(bins):
                re = spec[2 * k]
                im = spec[2 * k + 1]
                mag_sq = re * re + im * im
                noise_k = max(1.0e-24, noise_profile[k] * sens)
                gamma = min(1.0e12, mag_sq / noise_k)
                prior_part = (
                    alpha_t
                    * staged_prev_gain[k]
                    * staged_prev_gain[k]
                    * staged_prev_gamma[k]
                )
                post_part = (1.0 - alpha_t) * max(0.0, gamma - 1.0)
                xi = prior_part + post_part
                wiener = xi / (1.0 + xi)
                raw_gain[k] = max(g_min, min(1.0, wiener))
                staged_prev_gamma[k] = gamma

            if smooth_radius == 0:
                budget.charge(bins)
                smoothed_gain = list(raw_gain)
            else:
                for k in range(bins):
                    lo = max(0, k - smooth_radius)
                    hi = min(bins - 1, k + smooth_radius)
                    budget.charge(hi - lo + 1)
                    w_sum = 0.0
                    g_sum = 0.0
                    for j in range(lo, hi + 1):
                        w = float((smooth_radius + 1) - abs(k - j))
                        w_sum += w
                        g_sum += w * raw_gain[j]
                    smoothed_gain[k] = max(g_min, min(1.0, g_sum / w_sum))

            budget.charge(bins)
            for k in range(bins):
                g = smoothed_gain[k]
                staged_prev_gain[k] = g
                spec[2 * k] *= g
                spec[2 * k + 1] *= g

            time_frame = irfft_scalar(spec, nf, budget)
            budget.charge(nf)
            for j in range(nf):
                w = self._window[j]
                ola_buf[start + j] += time_frame[j] * w
                ola_norm[start + j] += w * w

        staged_out: list[float] = []
        budget.charge(padded_len)
        for i in range(padded_len):
            val = (
                ola_buf[i] / ola_norm[i]
                if ola_norm[i] > COLA_NORM_FLOOR
                else ola_buf[i]
            )
            if pad <= i < pad + n:
                staged_out.append(finish_output_sample(val))
            elif not math.isfinite(val):
                raise RestorationError.non_finite_output()

        write_back_inplace(buf, staged_out)
        self._prev_gain = staged_prev_gain
        self._prev_gamma = staged_prev_gamma
