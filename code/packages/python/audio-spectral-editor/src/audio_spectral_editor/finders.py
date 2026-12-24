"""Audio Region Finders & Truncate Silence (``AUD04 §2``).

Literate Design Overview
------------------------

Implements deterministic, zero-recursion, ``WorkBudget``-checked audio
analysis and silence-truncation helpers:

- ``find_silence`` / ``find_sound``: Multi-channel and mono level-threshold
  region finders (``threshold_db``, ``min_duration_ms``). ``find_sound``
  bridges sub-threshold zero crossings strictly shorter than
  ``min(10 ms, min_frames)`` so continuous tones do not shatter across cycle
  zero crossings.
- ``find_clipping``: Same-sign peak clipping detector (``threshold in
  [0.1, 1.0]``, ``min_run >= 1``).
- ``phase_correlation``: Stereo ``L``/``R`` centered Pearson correlation
  strictly bounded to ``[-1.0, +1.0]`` with a ``SUBNORMAL_THRESHOLD``
  (``1.0e-30``) zero-energy guard returning ``+0.0`` on silent, subnormal, or
  constant inputs.
- ``find_onsets``: Self-contained STFT spectral-flux + Haar detail novelty
  onset detector.
- ``truncate_silence``: Truncates or compresses long silent regions while
  enforcing ``output_frames <= MAX_OUTPUT_FRAMES`` with optional raised-cosine
  splice tapers.
"""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import dataclass

from audio_spectral_editor._fft import rfft_scalar
from audio_spectral_editor.error import (
    MAX_CHANNELS,
    MAX_CLIP_THRESHOLD,
    MAX_CROSSFADE_MS,
    MAX_DB_THRESHOLD,
    MAX_FFT_SIZE,
    MAX_FINDER_REGIONS,
    MAX_INPUT_FRAMES,
    MAX_MIN_DURATION_MS,
    MAX_OUTPUT_FRAMES,
    MAX_SAMPLE_AMPLITUDE,
    MIN_CHANNELS,
    MIN_CLIP_THRESHOLD,
    MIN_DB_THRESHOLD,
    MIN_FFT_SIZE,
    SUBNORMAL_THRESHOLD,
    SpectralEditorError,
    WorkBudget,
    canonicalize_scalar,
    db_to_linear,
    finish_output_sample,
    flush_denormal_unchecked,
    neumaier_add,
    validate_audio_block_with_budget,
    validate_budget_arg,
    validate_finite_range,
    validate_int_no_bool,
    validate_mono_samples_with_budget,
    validate_positive_nonzero,
    validate_sample_rate,
)


@dataclass(frozen=True, slots=True)
class AudioRegion:
    """Detected time region in sample frames (``[start_frame, end_frame)``)."""

    start_frame: int
    end_frame: int
    peak_amplitude: float
    rms_db: float

    def __post_init__(self) -> None:
        sf = validate_int_no_bool("start_frame", self.start_frame)
        ef = validate_int_no_bool("end_frame", self.end_frame)
        if sf < 0 or sf > ef:
            raise SpectralEditorError.invalid_parameter(
                "end_frame",
                f"start_frame ({sf}) must be >= 0 and <= end_frame ({ef})",
            )
        peak = validate_finite_range(
            "peak_amplitude", self.peak_amplitude, 0.0, MAX_SAMPLE_AMPLITUDE
        )
        rms = canonicalize_scalar("rms_db", self.rms_db)
        object.__setattr__(self, "peak_amplitude", peak)
        object.__setattr__(self, "rms_db", rms)

    def len_frames(self) -> int:
        """Length of the region in sample frames."""
        return max(0, self.end_frame - self.start_frame)

    def duration_ms(self, sample_rate_hz: float) -> float:
        """Duration of the region in milliseconds at ``sample_rate_hz``."""
        if isinstance(sample_rate_hz, bool) or not isinstance(
            sample_rate_hz, int | float
        ):
            raise SpectralEditorError.invalid_parameter(
                "sample_rate_hz",
                f"must be a number, got {type(sample_rate_hz).__name__}",
            )
        sr = float(sample_rate_hz)
        if not math.isfinite(sr) or sr <= 0.0:
            return 0.0
        return float(self.len_frames()) * 1_000.0 / sr


@dataclass(frozen=True, slots=True)
class ClipRegion:
    """Detected contiguous same-sign clipped sample region (``AUD04 §2``)."""

    channel: int
    start_frame: int
    end_frame: int
    polarity: int
    peak_amplitude: float

    def __post_init__(self) -> None:
        ch = validate_int_no_bool("channel", self.channel)
        if ch < 0 or ch >= MAX_CHANNELS:
            raise SpectralEditorError.invalid_parameter(
                "channel", f"channel {ch} out of [0, {MAX_CHANNELS - 1}]"
            )
        sf = validate_int_no_bool("start_frame", self.start_frame)
        ef = validate_int_no_bool("end_frame", self.end_frame)
        if sf < 0 or sf >= ef:
            raise SpectralEditorError.invalid_parameter(
                "end_frame",
                f"start_frame ({sf}) must be >= 0 and < end_frame ({ef})",
            )
        pol = validate_int_no_bool("polarity", self.polarity)
        if pol not in (-1, 1):
            raise SpectralEditorError.invalid_parameter(
                "polarity", f"polarity must be -1 or 1, got {pol}"
            )
        peak = validate_finite_range(
            "peak_amplitude", self.peak_amplitude, 0.0, MAX_SAMPLE_AMPLITUDE
        )
        object.__setattr__(self, "peak_amplitude", peak)


@dataclass(frozen=True, slots=True)
class OnsetConfig:
    """Configuration for ``find_onsets``."""

    fft_size: int = 1_024
    hop_size: int = 512
    threshold_factor: float = 1.5
    min_distance_ms: float = 80.0


@dataclass(frozen=True, slots=True)
class TruncateSilenceConfig:
    """Configuration for ``truncate_silence``."""

    sample_rate_hz: float = 48_000.0
    threshold_db: float = -40.0
    min_silence_ms: float = 200.0
    max_retained_silence_ms: float = 50.0
    compression_ratio: float | None = None
    crossfade_ms: float = 5.0


def _duration_ms_to_min_frames(ms: float, sample_rate_hz: float) -> int:
    if ms <= 0.0:
        return 1
    return max(1, int(math.ceil((ms * 0.001) * sample_rate_hz)))


def _summarize_region(
    channels: Sequence[Sequence[float]], start_frame: int, end_frame: int
) -> AudioRegion:
    n_ch = float(len(channels))
    length = float(end_frame - start_frame)
    sq_sum = 0.0
    comp = 0.0
    peak = 0.0
    for ch in channels:
        for i in range(start_frame, end_frame):
            x = ch[i]
            ax = abs(x)
            if ax > peak:
                peak = ax
            sq_sum, comp = neumaier_add(sq_sum, comp, x * x)
    mean_sq = max(0.0, sq_sum + comp) / max(1.0, n_ch * length)
    rms = math.sqrt(mean_sq)
    rms_db = (
        -120.0
        if rms <= 1.0e-6
        else max(-120.0, min(120.0, 20.0 * math.log10(rms)))
    )
    return AudioRegion(
        start_frame=start_frame,
        end_frame=end_frame,
        peak_amplitude=flush_denormal_unchecked(peak),
        rms_db=flush_denormal_unchecked(rms_db),
    )


def _frame_level_across_channels(
    channels: Sequence[Sequence[float]], idx: int
) -> float:
    sq_sum = 0.0
    for ch in channels:
        v = ch[idx]
        sq_sum += v * v
    return math.sqrt(sq_sum / float(len(channels)))


def _append_region_checked(
    regions: list[AudioRegion], region: AudioRegion
) -> None:
    if len(regions) >= MAX_FINDER_REGIONS:
        raise SpectralEditorError.limit_exceeded(
            "MAX_FINDER_REGIONS", len(regions) + 1, MAX_FINDER_REGIONS
        )
    regions.append(region)


def find_silence(
    channels: Sequence[Sequence[float]],
    sample_rate_hz: float,
    threshold_db: float,
    min_duration_ms: float,
) -> list[AudioRegion]:
    """Detect contiguous silent regions (``level <= threshold_db``)."""
    return find_silence_with_budget(
        channels, sample_rate_hz, threshold_db, min_duration_ms, WorkBudget()
    )


def find_silence_mono(
    samples: Sequence[float],
    sample_rate_hz: float,
    threshold_db: float,
    min_duration_ms: float,
) -> list[AudioRegion]:
    """Mono convenience wrapper for ``find_silence``."""
    return find_silence([samples], sample_rate_hz, threshold_db, min_duration_ms)


def _find_silence_validated(
    clean_block: Sequence[Sequence[float]],
    frames: int,
    sr: float,
    thresh_db: float,
    min_ms: float,
    budget: WorkBudget,
) -> list[AudioRegion]:
    thresh_lin = db_to_linear(thresh_db)
    min_frames = _duration_ms_to_min_frames(min_ms, sr)
    regions: list[AudioRegion] = []
    run_start: int | None = None

    budget.charge(frames)
    for i in range(frames):
        level = _frame_level_across_channels(clean_block, i)
        if level <= thresh_lin:
            if run_start is None:
                run_start = i
        elif run_start is not None:
            if i - run_start >= min_frames:
                _append_region_checked(
                    regions, _summarize_region(clean_block, run_start, i)
                )
            run_start = None
    if run_start is not None and frames - run_start >= min_frames:
        _append_region_checked(
            regions, _summarize_region(clean_block, run_start, frames)
        )
    return regions


def find_silence_with_budget(
    channels: Sequence[Sequence[float]],
    sample_rate_hz: float,
    threshold_db: float,
    min_duration_ms: float,
    budget: WorkBudget,
) -> list[AudioRegion]:
    """``find_silence`` with an explicit ``WorkBudget``."""
    validate_budget_arg(budget)
    sr = validate_sample_rate(sample_rate_hz)
    thresh_db = validate_finite_range(
        "threshold_db", threshold_db, MIN_DB_THRESHOLD, MAX_DB_THRESHOLD
    )
    min_ms = validate_finite_range(
        "min_duration_ms", min_duration_ms, 0.0, MAX_MIN_DURATION_MS
    )
    clean_block, frames = validate_audio_block_with_budget(
        channels, MIN_CHANNELS, MAX_CHANNELS, budget
    )
    return _find_silence_validated(
        clean_block, frames, sr, thresh_db, min_ms, budget
    )


def find_sound(
    channels: Sequence[Sequence[float]],
    sample_rate_hz: float,
    threshold_db: float,
    min_duration_ms: float,
) -> list[AudioRegion]:
    """Detect contiguous active sound regions (``level > threshold_db``)."""
    return find_sound_with_budget(
        channels, sample_rate_hz, threshold_db, min_duration_ms, WorkBudget()
    )


def find_sound_mono(
    samples: Sequence[float],
    sample_rate_hz: float,
    threshold_db: float,
    min_duration_ms: float,
) -> list[AudioRegion]:
    """Mono convenience wrapper for ``find_sound``."""
    return find_sound([samples], sample_rate_hz, threshold_db, min_duration_ms)


def find_sound_with_budget(
    channels: Sequence[Sequence[float]],
    sample_rate_hz: float,
    threshold_db: float,
    min_duration_ms: float,
    budget: WorkBudget,
) -> list[AudioRegion]:
    """``find_sound`` with an explicit ``WorkBudget``."""
    validate_budget_arg(budget)
    sr = validate_sample_rate(sample_rate_hz)
    thresh_db = validate_finite_range(
        "threshold_db", threshold_db, MIN_DB_THRESHOLD, MAX_DB_THRESHOLD
    )
    min_ms = validate_finite_range(
        "min_duration_ms", min_duration_ms, 0.0, MAX_MIN_DURATION_MS
    )
    clean_block, frames = validate_audio_block_with_budget(
        channels, MIN_CHANNELS, MAX_CHANNELS, budget
    )

    thresh_lin = db_to_linear(thresh_db)
    min_frames = _duration_ms_to_min_frames(min_ms, sr)
    bridge_cap = max(1, min(max(1, min_frames), int(round(0.010 * sr))))

    raw_runs: list[list[int]] = []
    run_start: int | None = None

    budget.charge(frames)
    for i in range(frames):
        level = _frame_level_across_channels(clean_block, i)
        if level > thresh_lin:
            if run_start is None:
                run_start = i
        elif run_start is not None:
            if raw_runs and run_start - raw_runs[-1][1] < bridge_cap:
                raw_runs[-1][1] = i
            else:
                raw_runs.append([run_start, i])
            run_start = None
    if run_start is not None:
        if raw_runs and run_start - raw_runs[-1][1] < bridge_cap:
            raw_runs[-1][1] = frames
        else:
            raw_runs.append([run_start, frames])

    regions: list[AudioRegion] = []
    budget.charge(len(raw_runs))
    for s, e in raw_runs:
        if e - s >= min_frames:
            _append_region_checked(regions, _summarize_region(clean_block, s, e))
    return regions


def find_clipping(
    channels: Sequence[Sequence[float]],
    threshold: float,
    min_run: int,
) -> list[ClipRegion]:
    """Detect contiguous same-sign clipped runs (``|x| >= threshold``)."""
    return find_clipping_with_budget(channels, threshold, min_run, WorkBudget())


def find_clipping_mono(
    samples: Sequence[float],
    threshold: float,
    min_run: int,
) -> list[ClipRegion]:
    """Mono convenience wrapper for ``find_clipping``."""
    return find_clipping([samples], threshold, min_run)


def find_clipping_with_budget(
    channels: Sequence[Sequence[float]],
    threshold: float,
    min_run: int,
    budget: WorkBudget,
) -> list[ClipRegion]:
    """``find_clipping`` with an explicit ``WorkBudget``."""
    validate_budget_arg(budget)
    thresh = validate_finite_range(
        "threshold", threshold, MIN_CLIP_THRESHOLD, MAX_CLIP_THRESHOLD
    )
    mr = validate_int_no_bool("min_run", min_run)
    if mr < 0:
        raise SpectralEditorError.invalid_parameter("min_run", "must be >= 1")
    if mr == 0:
        raise SpectralEditorError.zero_dimension("min_run")
    if mr > MAX_INPUT_FRAMES:
        raise SpectralEditorError.limit_exceeded(
            "MAX_INPUT_FRAMES", mr, MAX_INPUT_FRAMES
        )
    clean_block, frames = validate_audio_block_with_budget(
        channels, MIN_CHANNELS, MAX_CHANNELS, budget
    )

    regions: list[ClipRegion] = []
    for ch_idx, ch in enumerate(clean_block):
        budget.charge(frames)
        i = 0
        while i < frames:
            x = ch[i]
            ax = abs(x)
            if ax >= thresh:
                pol = 1 if x >= 0.0 else -1
                start = i
                peak = ax
                i += 1
                while i < frames:
                    y = ch[i]
                    y_pol = 1 if y >= 0.0 else -1
                    ay = abs(y)
                    if ay >= thresh and y_pol == pol:
                        if ay > peak:
                            peak = ay
                        i += 1
                    else:
                        break
                if i - start >= mr:
                    if len(regions) >= MAX_FINDER_REGIONS:
                        raise SpectralEditorError.limit_exceeded(
                            "MAX_FINDER_REGIONS",
                            len(regions) + 1,
                            MAX_FINDER_REGIONS,
                        )
                    regions.append(
                        ClipRegion(
                            channel=ch_idx,
                            start_frame=start,
                            end_frame=i,
                            polarity=pol,
                            peak_amplitude=flush_denormal_unchecked(peak),
                        )
                    )
            else:
                i += 1
    return regions


def phase_correlation(
    left: Sequence[float], right: Sequence[float]
) -> float:
    """Compute centered stereo ``L``/``R`` Pearson correlation in ``[-1.0, +1.0]``."""
    return phase_correlation_with_budget(left, right, WorkBudget())


def phase_correlation_with_budget(
    left: Sequence[float], right: Sequence[float], budget: WorkBudget
) -> float:
    """``phase_correlation`` with an explicit ``WorkBudget``."""
    validate_budget_arg(budget)
    clean_block, frames = validate_audio_block_with_budget(
        [left, right], 2, 2, budget
    )
    l_ch, r_ch = clean_block[0], clean_block[1]
    n_f = float(frames)

    budget.charge(frames * 2)
    sum_l = 0.0
    comp_l = 0.0
    sum_r = 0.0
    comp_r = 0.0
    for i in range(frames):
        sum_l, comp_l = neumaier_add(sum_l, comp_l, l_ch[i])
        sum_r, comp_r = neumaier_add(sum_r, comp_r, r_ch[i])
    mean_l = (sum_l + comp_l) / n_f
    mean_r = (sum_r + comp_r) / n_f

    cov = 0.0
    comp_cov = 0.0
    var_l = 0.0
    comp_vl = 0.0
    var_r = 0.0
    comp_vr = 0.0
    for i in range(frames):
        dl = l_ch[i] - mean_l
        dr = r_ch[i] - mean_r
        cov, comp_cov = neumaier_add(cov, comp_cov, dl * dr)
        var_l, comp_vl = neumaier_add(var_l, comp_vl, dl * dl)
        var_r, comp_vr = neumaier_add(var_r, comp_vr, dr * dr)

    ss_l = max(0.0, var_l + comp_vl)
    ss_r = max(0.0, var_r + comp_vr)
    if ss_l <= SUBNORMAL_THRESHOLD or ss_r <= SUBNORMAL_THRESHOLD:
        return 0.0
    denom = math.sqrt(ss_l * ss_r)
    if not math.isfinite(denom) or denom <= SUBNORMAL_THRESHOLD:
        return 0.0
    corr = max(-1.0, min(1.0, (cov + comp_cov) / denom))
    if not math.isfinite(corr):
        raise SpectralEditorError.non_finite_output()
    return flush_denormal_unchecked(corr)


def _rms_energy(samples: Sequence[float]) -> float:
    if not samples:
        return 0.0
    total = 0.0
    comp = 0.0
    for x in samples:
        total, comp = neumaier_add(total, comp, x * x)
    return math.sqrt(max(0.0, total + comp) / float(len(samples)))


def _detect_onsets_internal(
    samples: list[float],
    sr: float,
    hop_length: int,
    n_fft: int,
    threshold_factor: float,
    min_dist_sec: float,
    include_haar: bool,
    budget: WorkBudget,
) -> list[int]:
    n = len(samples)
    budget.charge(n)
    if _rms_energy(samples) < 1.0e-4:
        return []
    if n < n_fft:
        return [0]
    num_frames = 1 + (n - n_fft) // hop_length
    if num_frames <= 1:
        return [0]

    bins = n_fft // 2 + 1
    m_den = float(n_fft - 1)
    window = [
        0.5 * (1.0 - math.cos(2.0 * math.pi * float(i) / m_den))
        for i in range(n_fft)
    ]
    frame_buf = [0.0] * n_fft
    mags: list[list[float]] = []

    for m in range(num_frames):
        budget.charge(n_fft + bins)
        s_lo = m * hop_length
        for j in range(n_fft):
            frame_buf[j] = samples[s_lo + j] * window[j]
        spec = rfft_scalar(frame_buf, budget)
        row = [math.hypot(spec[2 * k], spec[2 * k + 1]) for k in range(bins)]
        mags.append(row)

    sf = [0.0] * num_frames
    max_sf = 0.0
    budget.charge(num_frames * bins)
    for m in range(1, num_frames):
        prev = mags[m - 1]
        curr = mags[m]
        flux = 0.0
        for k in range(bins):
            diff = curr[k] - prev[k]
            if diff > 0.0:
                flux += diff
        sf[m] = flux
        if flux > max_sf:
            max_sf = flux
    if max_sf > 0.0:
        for m in range(num_frames):
            sf[m] /= max_sf

    novelty = sf
    detected: list[int] = []

    if include_haar and n >= 2:
        # 1-level Haar detail energy novelty curve matching music-analysis.
        n_pairs = n // 2
        budget.charge(n_pairs + num_frames)
        inv_sqrt2 = 1.0 / math.sqrt(2.0)
        cd = [(samples[2 * i] - samples[2 * i + 1]) * inv_sqrt2 for i in range(n_pairs)]
        d_hop = max(1, hop_length // 2)
        raw_we = [0.0] * num_frames
        for m in range(num_frames):
            c_start = m * d_hop
            c_end = min(n_pairs, c_start + d_hop)
            if c_start < n_pairs:
                e_sum = 0.0
                for idx in range(c_start, c_end):
                    v = cd[idx]
                    e_sum += v * v
                raw_we[m] = e_sum
        we_diff = [0.0] * num_frames
        max_we = 0.0
        for m in range(1, num_frames):
            diff = raw_we[m] - raw_we[m - 1]
            if diff > 0.0:
                we_diff[m] = diff
                if diff > max_we:
                    max_we = diff
        if max_we > 0.0:
            for m in range(num_frames):
                we_diff[m] /= max_we
        novelty = [0.5 * sf[m] + 0.5 * we_diff[m] for m in range(num_frames)]
        if _rms_energy(samples[: min(n, n_fft)]) > 0.02:
            detected.append(0)

    min_dist_frames = max(1, int(round(min_dist_sec * sr / float(hop_length))))
    window_half = 3
    budget.charge(num_frames)
    for m in range(1, num_frames - 1):
        val = novelty[m]
        if val <= novelty[m - 1] or val < novelty[m + 1]:
            continue
        w_lo = max(0, m - window_half)
        w_hi = min(num_frames, m + window_half + 1)
        w_len = float(w_hi - w_lo)
        mean = sum(novelty[w_lo:w_hi]) / w_len
        var = sum((x - mean) * (x - mean) for x in novelty[w_lo:w_hi]) / w_len
        thresh = mean + threshold_factor * math.sqrt(var)
        far_enough = not detected or (m - detected[-1]) >= min_dist_frames
        if val >= thresh and val > 0.15 and far_enough:
            detected.append(m)

    if not detected:
        detected.append(0)
    return [m * hop_length for m in detected]


def find_onsets(
    samples: Sequence[float],
    sample_rate_hz: float,
    config: OnsetConfig | None = None,
) -> list[AudioRegion]:
    """Detect musical/transient onset regions using STFT spectral flux."""
    return find_onsets_with_budget(samples, sample_rate_hz, config, WorkBudget())


def find_onsets_simple(
    samples: Sequence[float], sample_rate_hz: float
) -> list[AudioRegion]:
    """Convenience wrapper for ``find_onsets`` with ``OnsetConfig()``."""
    return find_onsets(samples, sample_rate_hz, OnsetConfig())


def find_onsets_with_budget(
    samples: Sequence[float],
    sample_rate_hz: float,
    config: OnsetConfig | None,
    budget: WorkBudget,
) -> list[AudioRegion]:
    """``find_onsets`` with an explicit ``WorkBudget``."""
    validate_budget_arg(budget)
    cfg = OnsetConfig() if config is None else config
    if not isinstance(cfg, OnsetConfig):
        raise SpectralEditorError.invalid_parameter(
            "config", "must be an OnsetConfig"
        )
    sr = validate_sample_rate(sample_rate_hz)
    clean = validate_mono_samples_with_budget(samples, "samples", budget)
    n = len(clean)

    nf = validate_int_no_bool("fft_size", cfg.fft_size)
    if nf < 0:
        raise SpectralEditorError.invalid_parameter("fft_size", "must be >= 64")
    if nf == 0:
        raise SpectralEditorError.zero_dimension("fft_size")
    if nf < MIN_FFT_SIZE:
        raise SpectralEditorError.invalid_parameter(
            "fft_size", f"{nf} < MIN_FFT_SIZE ({MIN_FFT_SIZE})"
        )
    if nf > MAX_FFT_SIZE:
        raise SpectralEditorError.limit_exceeded("MAX_FFT_SIZE", nf, MAX_FFT_SIZE)
    if (nf & (nf - 1)) != 0:
        raise SpectralEditorError.invalid_parameter(
            "fft_size", f"fft_size {nf} must be a power of two"
        )
    hop = validate_int_no_bool("hop_size", cfg.hop_size)
    if hop < 0:
        raise SpectralEditorError.invalid_parameter("hop_size", "must be > 0")
    if hop == 0:
        raise SpectralEditorError.zero_dimension("hop_size")
    min_hop = max(1, nf // 8)
    if hop < min_hop or hop > nf:
        raise SpectralEditorError.invalid_parameter(
            "hop_size", f"hop_size {hop} must be in [{min_hop}, {nf}] for fft_size {nf}"
        )
    threshold_factor = validate_positive_nonzero(
        "threshold_factor", cfg.threshold_factor, 1.0e-6, 10.0
    )
    min_distance_ms = validate_positive_nonzero(
        "min_distance_ms", cfg.min_distance_ms, 1.0e-3, 10_000.0
    )

    est_frames = 1 + (n - nf) // hop if n >= nf else 1
    fft_work = est_frames * nf * max(1, nf.bit_length() - 1)
    budget.charge(fft_work)

    include_haar = sr <= 192_000.0
    onset_indices = _detect_onsets_internal(
        clean,
        sr,
        hop,
        nf,
        threshold_factor,
        min_distance_ms * 0.001,
        include_haar,
        budget,
    )

    regions: list[AudioRegion] = []
    budget.charge(len(onset_indices))
    block = [clean]
    for idx, start in enumerate(onset_indices):
        if start >= n:
            continue
        next_start = (
            min(onset_indices[idx + 1], n) if idx + 1 < len(onset_indices) else n
        )
        end = min(max(next_start, start + 1), n)
        if start < end:
            _append_region_checked(regions, _summarize_region(block, start, end))
    return regions


def truncate_silence(
    channels: Sequence[Sequence[float]],
    config: TruncateSilenceConfig | None = None,
) -> list[list[float]]:
    """Truncate or compress long silent regions across multi-channel audio."""
    return truncate_silence_with_budget(channels, config, WorkBudget())


def truncate_silence_mono(
    samples: Sequence[float],
    config: TruncateSilenceConfig | None = None,
) -> list[float]:
    """Mono convenience wrapper for ``truncate_silence``."""
    out = truncate_silence([samples], config)
    return out[0] if out else []


def truncate_silence_with_budget(
    channels: Sequence[Sequence[float]],
    config: TruncateSilenceConfig | None,
    budget: WorkBudget,
) -> list[list[float]]:
    """``truncate_silence`` with an explicit ``WorkBudget``."""
    validate_budget_arg(budget)
    cfg = TruncateSilenceConfig() if config is None else config
    if not isinstance(cfg, TruncateSilenceConfig):
        raise SpectralEditorError.invalid_parameter(
            "config", "must be a TruncateSilenceConfig"
        )
    sr = validate_sample_rate(cfg.sample_rate_hz)
    threshold_db = validate_finite_range(
        "threshold_db", cfg.threshold_db, MIN_DB_THRESHOLD, MAX_DB_THRESHOLD
    )
    min_silence_ms = validate_positive_nonzero(
        "min_silence_ms", cfg.min_silence_ms, 1.0e-3, MAX_MIN_DURATION_MS
    )
    retained_ms = validate_finite_range(
        "max_retained_silence_ms",
        cfg.max_retained_silence_ms,
        0.0,
        MAX_MIN_DURATION_MS,
    )
    ratio = (
        None
        if cfg.compression_ratio is None
        else validate_positive_nonzero(
            "compression_ratio", cfg.compression_ratio, 1.0, 100.0
        )
    )
    crossfade_ms = validate_finite_range(
        "crossfade_ms", cfg.crossfade_ms, 0.0, MAX_CROSSFADE_MS
    )

    clean_block, frames = validate_audio_block_with_budget(
        channels, MIN_CHANNELS, MAX_CHANNELS, budget
    )
    n_ch = len(clean_block)

    silent_regions = _find_silence_validated(
        clean_block, frames, sr, threshold_db, min_silence_ms, budget
    )

    retained_frames = int(round((retained_ms * 0.001) * sr))
    xf_frames = int(round((crossfade_ms * 0.001) * sr))

    kept_spans: list[tuple[int, int]] = []
    cursor = 0
    out_frames = 0

    for region in silent_regions:
        if region.start_frame > cursor:
            span_len = region.start_frame - cursor
            out_frames += span_len
            kept_spans.append((cursor, region.start_frame))
        reg_len = region.len_frames()
        if ratio is not None:
            keep = int(max(float(retained_frames), round(float(reg_len) / ratio)))
        else:
            keep = retained_frames
        keep = min(keep, reg_len)

        if keep > 0:
            head = keep // 2
            tail = keep - head
            if head > 0:
                out_frames += head
                kept_spans.append((region.start_frame, region.start_frame + head))
            if tail > 0:
                out_frames += tail
                kept_spans.append((region.end_frame - tail, region.end_frame))
        cursor = region.end_frame

    if cursor < frames:
        span_len = frames - cursor
        out_frames += span_len
        kept_spans.append((cursor, frames))

    if out_frames > MAX_OUTPUT_FRAMES:
        raise SpectralEditorError.limit_exceeded(
            "MAX_OUTPUT_FRAMES", out_frames, MAX_OUTPUT_FRAMES
        )

    merged: list[list[int]] = []
    for s, e in kept_spans:
        if s >= e:
            continue
        if merged and merged[-1][1] == s:
            merged[-1][1] = e
        else:
            merged.append([s, e])

    budget.charge(n_ch * out_frames)
    out: list[list[float]] = [[] for _ in range(n_ch)]
    num_spans = len(merged)
    for span_idx, (s, e) in enumerate(merged):
        span_len = e - s
        taper_in = (
            min(xf_frames, span_len // 2)
            if span_idx > 0 and xf_frames > 0
            else 0
        )
        taper_out = (
            min(xf_frames, span_len // 2)
            if span_idx + 1 < num_spans and xf_frames > 0
            else 0
        )
        for c_idx, ch in enumerate(clean_block):
            dst = out[c_idx]
            for offset in range(span_len):
                sample = ch[s + offset]
                if taper_in > 0 and offset < taper_in:
                    t = (float(offset) + 0.5) / float(taper_in)
                    sample *= 0.5 * (1.0 - math.cos(math.pi * t))
                if taper_out > 0 and offset >= span_len - taper_out:
                    dist = float(span_len - 1 - offset)
                    t = (dist + 0.5) / float(taper_out)
                    sample *= 0.5 * (1.0 - math.cos(math.pi * t))
                dst.append(finish_output_sample(sample))
    return out
