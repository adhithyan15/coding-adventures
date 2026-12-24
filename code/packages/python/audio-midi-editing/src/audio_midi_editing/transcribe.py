"""Audio-to-MIDI / MPE transcription with self-contained pure-Python STFT
spectral flux, Haar DWT detail energy, YIN/HPS fundamental pitch tracking,
and upfront ``WorkBudget`` accounting (``AUD09``).
"""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import dataclass

from audio_midi_editing.budget import WorkBudget, resolve_work_budget
from audio_midi_editing.error import (
    DEFAULT_MPE_BEND_RANGE_SEMITONES,
    ELEMENT_BYTES_F64,
    ELEMENT_BYTES_NOTE,
    MAX_AUDIO_SAMPLES,
    MAX_EVENTS,
    MAX_MPE_BEND_RANGE_SEMITONES,
    MAX_TICK,
    MidiEditError,
    canonicalize_f64,
    rust_round,
    validate_bool_strict,
    validate_bpm,
    validate_channel,
    validate_finite_range,
    validate_int_no_bool,
    validate_positive_finite,
    validate_ppqn,
    validate_sample_rate,
    validate_sequence_bounds,
)
from audio_midi_editing.note import (
    MidiFile,
    PianoRollNote,
    notes_to_midi_file,
)
from audio_midi_editing.quantize import quantize_tick_swung_checked
from audio_midi_editing.scale_snap import (
    DEFAULT_SA_HZ,
    ScaleSnapMode,
    TuningOutputMode,
    snap_notes_to_scale,
)

DEFAULT_A4_HZ: float = 440.0
_PITCH_NAMES: tuple[str, ...] = (
    "C",
    "C#",
    "D",
    "D#",
    "E",
    "F",
    "F#",
    "G",
    "G#",
    "A",
    "A#",
    "B",
)
_MAX_FFT_LEN: int = 32_768
_MAX_ONSETS: int = 65_536


@dataclass(frozen=True, slots=True)
class NotePitch:
    """Equal-tempered pitch result from ``frequency_to_note``."""

    note: str
    midi: int
    cents: float

    def __post_init__(self) -> None:
        if not isinstance(self.note, str) or not self.note:
            raise MidiEditError.invalid_parameter(
                "note", "note name must be a non-empty str"
            )
        m = validate_int_no_bool("midi", self.midi)
        c = canonicalize_f64("cents", self.cents)
        object.__setattr__(self, "midi", m)
        object.__setattr__(self, "cents", c)


def _validate_audio_samples(
    samples: Sequence[float],
    budget: WorkBudget,
    *,
    allow_empty: bool,
) -> list[float]:
    seq = validate_sequence_bounds(
        samples, "MAX_AUDIO_SAMPLES", MAX_AUDIO_SAMPLES
    )
    if not allow_empty and len(seq) == 0:
        raise MidiEditError.invalid_parameter(
            "samples", "samples must be non-empty"
        )
    if len(seq) == 0:
        return []
    budget.reserve_output(len(seq), ELEMENT_BYTES_F64, len(seq))
    clean: list[float] = []
    for s in seq:
        c = canonicalize_f64("samples", s)
        if abs(c) > 1.0e6:
            raise MidiEditError.out_of_bounds(
                "audio sample magnitude exceeds 1.0e6"
            )
        clean.append(c)
    return clean


def _rms_energy_clean(samples: Sequence[float]) -> float:
    n = len(samples)
    if n == 0:
        raise MidiEditError.invalid_parameter(
            "samples", "samples must be non-empty"
        )
    sum_sq = 0.0
    for s in samples:
        sum_sq += s * s
    return math.sqrt(sum_sq / float(n))


def rms_energy(
    samples: Sequence[float], budget: WorkBudget | None = None
) -> float:
    """Compute root-mean-square energy of a finite sample slice."""
    b = resolve_work_budget(budget)
    clean = _validate_audio_samples(samples, b, allow_empty=False)
    return _rms_energy_clean(clean)


def frequency_to_note(hz: float, a4_hz: float = DEFAULT_A4_HZ) -> NotePitch:
    """Convert positive frequency in Hz to nearest note, MIDI index, and cents."""
    valid_hz = validate_positive_finite("hz", hz, 96_000.0)
    valid_a4 = validate_positive_finite("a4_hz", a4_hz, 10_000.0)
    semis_from_a4 = 12.0 * math.log2(valid_hz / valid_a4)
    exact_midi = 69.0 + semis_from_a4
    nearest_midi = math.floor(exact_midi + 0.5)
    cents = (exact_midi - float(nearest_midi)) * 100.0
    pitch_class = _PITCH_NAMES[nearest_midi % 12]
    octave = (nearest_midi // 12) - 1
    rounded_cents = float(rust_round(cents * 100.0)) / 100.0
    return NotePitch(
        note=f"{pitch_class}{octave}",
        midi=nearest_midi,
        cents=rounded_cents,
    )


def _bit_reverse_perm(n: int) -> list[int]:
    bits = n.bit_length() - 1
    perm = [0] * n
    for i in range(n):
        rev = 0
        x = i
        for _ in range(bits):
            rev = (rev << 1) | (x & 1)
            x >>= 1
        perm[i] = rev
    return perm


_PERM_CACHE: dict[int, list[int]] = {}
_TWIDDLE_CACHE: dict[tuple[int, bool], list[tuple[list[float], list[float]]]] = {}


def _get_perm(n: int) -> list[int]:
    if n <= _MAX_FFT_LEN:
        perm = _PERM_CACHE.get(n)
        if perm is not None:
            return perm
    perm = _bit_reverse_perm(n)
    if n <= _MAX_FFT_LEN:
        _PERM_CACHE[n] = perm
    return perm


def _get_twiddles(
    n: int, inverse: bool
) -> list[tuple[list[float], list[float]]]:
    key = (n, inverse)
    if n <= _MAX_FFT_LEN:
        cached = _TWIDDLE_CACHE.get(key)
        if cached is not None:
            return cached
    sign = 1.0 if inverse else -1.0
    stages: list[tuple[list[float], list[float]]] = []
    size = 2
    while size <= n:
        half = size // 2
        angle_step = sign * (2.0 * math.pi / float(size))
        cos_tbl = [math.cos(angle_step * k) for k in range(half)]
        sin_tbl = [math.sin(angle_step * k) for k in range(half)]
        stages.append((cos_tbl, sin_tbl))
        size <<= 1
    if n <= _MAX_FFT_LEN:
        _TWIDDLE_CACHE[key] = stages
    return stages


def _fft_inplace(re: list[float], im: list[float], inverse: bool) -> None:
    """Iterative radix-2 Cooley-Tukey FFT (**CWE-674** zero recursion)."""
    n = len(re)
    if n <= 1:
        return
    perm = _get_perm(n)
    for i in range(n):
        j = perm[i]
        if i < j:
            re[i], re[j] = re[j], re[i]
            im[i], im[j] = im[j], im[i]

    stages = _get_twiddles(n, inverse)
    size = 2
    for cos_tbl, sin_tbl in stages:
        half = size >> 1
        for start in range(0, n, size):
            for k in range(half):
                even_idx = start + k
                odd_idx = even_idx + half
                w_re = cos_tbl[k]
                w_im = sin_tbl[k]
                o_re = re[odd_idx]
                o_im = im[odd_idx]
                t_re = w_re * o_re - w_im * o_im
                t_im = w_re * o_im + w_im * o_re
                e_re = re[even_idx]
                e_im = im[even_idx]
                re[even_idx] = e_re + t_re
                im[even_idx] = e_im + t_im
                re[odd_idx] = e_re - t_re
                im[odd_idx] = e_im - t_im
        size <<= 1

    if inverse:
        inv_n = 1.0 / float(n)
        for i in range(n):
            re[i] *= inv_n
            im[i] *= inv_n


def _rfft_magnitudes(windowed: list[float]) -> list[float]:
    n = len(windowed)
    if n < 2 or n > _MAX_FFT_LEN or (n & (n - 1)) != 0:
        raise MidiEditError.invalid_parameter(
            "n_fft", f"FFT length {n} must be power of two in [2, {_MAX_FFT_LEN}]"
        )
    re = list(windowed)
    im = [0.0] * n
    _fft_inplace(re, im, False)
    bins = n // 2 + 1
    return [math.hypot(re[k], im[k]) for k in range(bins)]


def _build_hann_window(n: int) -> list[float]:
    if n <= 0:
        return []
    if n == 1:
        return [1.0]
    m = float(n - 1)
    two_pi = 2.0 * math.pi
    return [0.5 * (1.0 - math.cos(two_pi * float(i) / m)) for i in range(n)]


def _parabolic_interpolation(y0: float, y1: float, y2: float, peak_x: int) -> float:
    denom = 2.0 * (y0 - 2.0 * y1 + y2)
    if abs(denom) > 1.0e-12:
        delta = (y0 - y2) / denom
        if abs(delta) < 1.0:
            return float(peak_x) + delta
    return float(peak_x)


def _haar_dwt_detail_level1(samples: list[float]) -> list[float]:
    """Single-level Haar DWT detail coefficients with symmetric extension."""
    n = len(samples)
    if n == 0:
        return []
    inv_sqrt2 = 1.0 / math.sqrt(2.0)
    out: list[float] = []
    for i in range(0, n, 2):
        x0 = samples[i]
        x1 = samples[i + 1] if i + 1 < n else samples[i]
        out.append((x0 - x1) * inv_sqrt2)
    return out


def _validate_fft_len(field: str, value: object) -> int:
    nf = validate_int_no_bool(field, value)
    if nf == 0:
        raise MidiEditError.zero_division(field)
    if nf < 2:
        raise MidiEditError.invalid_parameter(field, f"{field} must be >= 2")
    if nf > _MAX_FFT_LEN:
        raise MidiEditError.limit_exceeded("_MAX_FFT_LEN", nf, _MAX_FFT_LEN)
    if (nf & (nf - 1)) != 0:
        raise MidiEditError.invalid_parameter(
            field, f"{field} ({nf}) must be a power of 2"
        )
    return nf


def _validate_freq_band(
    f_min: object, f_max: object, nyquist: float
) -> tuple[float, float]:
    lo = canonicalize_f64("f_min", f_min)
    if lo == 0.0:
        raise MidiEditError.zero_division("f_min")
    if lo < 0.0 or lo > nyquist:
        raise MidiEditError.invalid_parameter(
            "f_min", f"f_min {lo} out of (0.0, {nyquist}]"
        )
    hi = canonicalize_f64("f_max", f_max)
    if hi == 0.0:
        raise MidiEditError.zero_division("f_max")
    if hi <= lo or hi > nyquist:
        raise MidiEditError.invalid_parameter(
            "f_max", f"f_max {hi} must satisfy f_min ({lo}) < f_max <= {nyquist}"
        )
    return lo, hi


def _detect_onsets_clean(
    samples: list[float],
    sr: float,
    hop_length: int,
    n_fft: int,
    threshold_factor: float,
    min_distance_seconds: float,
) -> list[float]:
    n = len(samples)
    if n == 0:
        return []
    if _rms_energy_clean(samples) < 1.0e-4:
        return []
    if n < n_fft:
        return [0.0]

    num_frames = 1 + (n - n_fft) // hop_length
    if num_frames <= 1:
        return [0.0]

    win = _build_hann_window(n_fft)
    bins = n_fft // 2 + 1
    sf = [0.0] * num_frames
    max_sf = 0.0
    prev_mags = _rfft_magnitudes([samples[i] * win[i] for i in range(n_fft)])
    for m in range(1, num_frames):
        off = m * hop_length
        curr_mags = _rfft_magnitudes(
            [samples[off + i] * win[i] for i in range(n_fft)]
        )
        flux = 0.0
        for k in range(bins):
            diff = curr_mags[k] - prev_mags[k]
            if diff > 0.0:
                flux += diff
        sf[m] = flux
        if flux > max_sf:
            max_sf = flux
        prev_mags = curr_mags
    if max_sf > 0.0:
        inv_max_sf = 1.0 / max_sf
        for m in range(num_frames):
            sf[m] *= inv_max_sf

    cd = _haar_dwt_detail_level1(samples)
    we_diff = [0.0] * num_frames
    d_hop = max(1, hop_length // 2)
    n_cd = len(cd)
    raw_we = [0.0] * num_frames
    for m in range(num_frames):
        c_start = m * d_hop
        if c_start < n_cd:
            c_end = min(n_cd, c_start + d_hop)
            e_sum = 0.0
            for idx in range(c_start, c_end):
                v = cd[idx]
                e_sum += v * v
            raw_we[m] = e_sum
    max_we = 0.0
    for m in range(1, num_frames):
        diff = raw_we[m] - raw_we[m - 1]
        if diff > 0.0:
            we_diff[m] = diff
            if diff > max_we:
                max_we = diff
    if max_we > 0.0:
        inv_max_we = 1.0 / max_we
        for m in range(num_frames):
            we_diff[m] *= inv_max_we

    novelty = [0.5 * sf[m] + 0.5 * we_diff[m] for m in range(num_frames)]

    detected_frames: list[int] = []
    if _rms_energy_clean(samples[: min(n, n_fft)]) > 0.02:
        detected_frames.append(0)

    min_dist_frames = max(
        1, rust_round(min_distance_seconds * sr / float(hop_length))
    )
    window_half = 3
    for m in range(1, num_frames - 1):
        val = novelty[m]
        if val <= novelty[m - 1] or val < novelty[m + 1]:
            continue
        w_start = max(0, m - window_half)
        w_end = min(num_frames, m + window_half + 1)
        w_len = float(w_end - w_start)
        mean_val = sum(novelty[w_start:w_end]) / w_len
        var_sum = sum((x - mean_val) * (x - mean_val) for x in novelty[w_start:w_end])
        std_val = math.sqrt(var_sum / w_len)
        threshold = mean_val + threshold_factor * std_val
        far_enough = (
            True
            if not detected_frames
            else (m - detected_frames[-1]) >= min_dist_frames
        )
        if val >= threshold and val > 0.15 and far_enough:
            detected_frames.append(m)
            if len(detected_frames) > _MAX_ONSETS:
                raise MidiEditError.limit_exceeded(
                    "MAX_ONSETS", len(detected_frames), _MAX_ONSETS
                )

    if not detected_frames:
        detected_frames.append(0)

    return [float(f * hop_length) / sr for f in detected_frames]


def detect_onsets(
    samples: Sequence[float],
    sample_rate_hz: float,
    hop_length: int = 512,
    n_fft: int = 1024,
    threshold_factor: float = 1.5,
    min_distance_seconds: float = 0.08,
    budget: WorkBudget | None = None,
) -> list[float]:
    """Detect musical note onset timestamps (seconds) via STFT flux + Haar DWT."""
    sr = validate_sample_rate(sample_rate_hz)
    hop = validate_int_no_bool("hop_length", hop_length)
    if hop == 0:
        raise MidiEditError.zero_division("hop_length")
    if hop < 1:
        raise MidiEditError.invalid_parameter("hop_length", "must be >= 1")
    if hop > MAX_AUDIO_SAMPLES:
        raise MidiEditError.limit_exceeded(
            "MAX_AUDIO_SAMPLES", hop, MAX_AUDIO_SAMPLES
        )
    nf = _validate_fft_len("n_fft", n_fft)
    tf = validate_positive_finite("threshold_factor", threshold_factor, 100.0)
    mds = validate_positive_finite(
        "min_distance_seconds", min_distance_seconds, 60.0
    )
    b = resolve_work_budget(budget)
    clean = _validate_audio_samples(samples, b, allow_empty=True)
    n_clean = len(clean)
    if n_clean >= nf:
        num_frames = 1 + (n_clean - nf) // hop
        if num_frames > 1:
            stft_work = n_clean * 4 + num_frames * nf * nf.bit_length()
            stft_alloc = (
                (n_clean // 2 + 1) * 8
                + num_frames * 24
                + (nf * 3 + (nf // 2 + 1) * 2) * 8
            )
            b.check_available(stft_work)
            b.check_alloc(stft_alloc)
            b.charge(stft_work)
            b.charge_alloc(stft_alloc)
    return _detect_onsets_clean(clean, sr, hop, nf, tf, mds)


def _yin_difference_fft(
    samples: list[float], w_size: int, tau_max: int
) -> list[float]:
    """Compute exact YIN difference function ``d(tau)`` in ``O(N log N)``."""
    n = len(samples)
    sq = [0.0] * (n + 1)
    acc = 0.0
    for i, x in enumerate(samples):
        acc += x * x
        sq[i + 1] = acc

    needed = n + w_size
    fft_len = 1 << (needed - 1).bit_length()
    a_re = [0.0] * fft_len
    a_im = [0.0] * fft_len
    b_re = [0.0] * fft_len
    b_im = [0.0] * fft_len

    for k in range(w_size):
        a_re[k] = samples[w_size - 1 - k]
    for k in range(n):
        b_re[k] = samples[k]

    _fft_inplace(a_re, a_im, False)
    _fft_inplace(b_re, b_im, False)
    for k in range(fft_len):
        ar, ai = a_re[k], a_im[k]
        br, bi = b_re[k], b_im[k]
        a_re[k] = ar * br - ai * bi
        a_im[k] = ar * bi + ai * br
    _fft_inplace(a_re, a_im, True)

    d = [0.0] * (tau_max + 1)
    energy0 = sq[w_size]
    for tau in range(1, tau_max + 1):
        energy_tau = sq[w_size + tau] - sq[tau]
        cross = a_re[w_size - 1 + tau]
        val = energy0 + energy_tau - 2.0 * cross
        d[tau] = val if val > 0.0 else 0.0
    return d


def _yin_pitch_clean(
    samples: list[float],
    sr: float,
    f_min: float,
    f_max: float,
    threshold: float,
) -> float:
    if len(samples) == 0 or _rms_energy_clean(samples) < 1.0e-4:
        return 0.0
    n = len(samples)
    tau_min = max(2, math.floor(sr / f_max))
    tau_max = min(n // 2, math.ceil(sr / f_min))
    if tau_max <= tau_min:
        return 0.0
    w_size = n - tau_max

    if tau_max * w_size <= 200_000:
        d = [0.0] * (tau_max + 1)
        for tau in range(1, tau_max + 1):
            diff_sum = 0.0
            for j in range(w_size):
                diff = samples[j] - samples[j + tau]
                diff_sum += diff * diff
            d[tau] = diff_sum
    else:
        d = _yin_difference_fft(samples, w_size, tau_max)

    d_prime = [1.0] * (tau_max + 1)
    running_sum = 0.0
    for tau in range(1, tau_max + 1):
        running_sum += d[tau]
        if running_sum > 0.0:
            d_prime[tau] = d[tau] / (running_sum / float(tau))
        else:
            d_prime[tau] = 1.0

    best_tau: int | None = None
    for tau in range(tau_min, tau_max + 1):
        if d_prime[tau] < threshold:
            t = tau
            while t < tau_max and d_prime[t + 1] < d_prime[t]:
                t += 1
            best_tau = t
            break

    if best_tau is None:
        min_val = math.inf
        min_tau = tau_min
        for tau in range(tau_min, tau_max + 1):
            if d_prime[tau] < min_val:
                min_val = d_prime[tau]
                min_tau = tau
        if min_val > 0.85:
            return 0.0
        chosen_tau = min_tau
    else:
        chosen_tau = best_tau

    if tau_min < chosen_tau < tau_max:
        refined_tau = _parabolic_interpolation(
            d_prime[chosen_tau - 1],
            d_prime[chosen_tau],
            d_prime[chosen_tau + 1],
            chosen_tau,
        )
    else:
        refined_tau = float(chosen_tau)

    if refined_tau <= 0.0:
        return 0.0
    pitch = sr / refined_tau
    if f_min <= pitch <= f_max:
        return pitch
    return 0.0


def yin_pitch(
    samples: Sequence[float],
    sample_rate_hz: float,
    f_min: float = 40.0,
    f_max: float = 2_000.0,
    threshold: float = 0.15,
    budget: WorkBudget | None = None,
) -> float:
    """Estimate fundamental pitch (Hz) using strictly iterative YIN."""
    sr = validate_sample_rate(sample_rate_hz)
    fmin, fmax = _validate_freq_band(f_min, f_max, sr / 2.0)
    thr = validate_finite_range("threshold", threshold, 0.0, 1.0)
    if thr <= 0.0 or thr >= 1.0:
        raise MidiEditError.invalid_parameter(
            "threshold", f"threshold {thr} must lie in (0.0, 1.0)"
        )
    b = resolve_work_budget(budget)
    clean = _validate_audio_samples(samples, b, allow_empty=True)
    n_clean = len(clean)
    if n_clean > 0:
        tau_min = max(2, math.floor(sr / fmax))
        tau_max = min(n_clean // 2, math.ceil(sr / fmin))
        if tau_max > tau_min:
            w_size = n_clean - tau_max
            if tau_max * w_size <= 200_000:
                yin_work = tau_max * w_size
                yin_alloc = (tau_max + 1) * 16
            else:
                fft_len = 1 << (n_clean + w_size - 1).bit_length()
                yin_work = (
                    3 * fft_len * fft_len.bit_length() + n_clean + tau_max
                )
                yin_alloc = (
                    4 * fft_len + n_clean + 1 + 2 * (tau_max + 1)
                ) * 8
            b.check_available(yin_work)
            b.check_alloc(yin_alloc)
            b.charge(yin_work)
            b.charge_alloc(yin_alloc)
    return _yin_pitch_clean(clean, sr, fmin, fmax, thr)


def _hps_pitch_clean(
    samples: list[float],
    sr: float,
    num_harmonics: int,
    f_min: float,
    f_max: float,
    n_fft: int | None,
) -> float:
    n = len(samples)
    if n == 0 or _rms_energy_clean(samples) < 1.0e-4:
        return 0.0
    if n_fft is None:
        p2 = 1 if n <= 1 else 1 << (n - 1).bit_length()
        fft_len = min(8_192, max(1_024, p2))
    else:
        fft_len = n_fft

    take_len = min(n, fft_len)
    win = _build_hann_window(take_len)
    windowed = [0.0] * fft_len
    for i in range(take_len):
        windowed[i] = samples[i] * win[i]

    mags = _rfft_magnitudes(windowed)
    k_bins = len(mags)
    freq_step = sr / float(fft_len)
    k_min = max(1, math.floor(f_min / freq_step))
    k_max = min(k_bins // num_harmonics, math.ceil(f_max / freq_step))
    if k_max <= k_min:
        return 0.0

    best_k = k_min
    max_hps = -math.inf
    hps_scores = [0.0] * (k_max + 2)
    for k in range(k_min, k_max + 1):
        log_prod = 0.0
        for h in range(1, num_harmonics + 1):
            kh = k * h
            if kh < k_bins:
                log_prod += math.log(mags[kh] + 1.0e-9)
        hps_scores[k] = log_prod
        if log_prod > max_hps:
            max_hps = log_prod
            best_k = k

    if k_min < best_k < k_max:
        refined_k = _parabolic_interpolation(
            hps_scores[best_k - 1], max_hps, hps_scores[best_k + 1], best_k
        )
    else:
        refined_k = float(best_k)

    pitch = refined_k * freq_step
    if f_min <= pitch <= f_max:
        return pitch
    return 0.0


def hps_pitch(
    samples: Sequence[float],
    sample_rate_hz: float,
    num_harmonics: int = 5,
    f_min: float = 40.0,
    f_max: float = 2_000.0,
    n_fft: int | None = None,
    budget: WorkBudget | None = None,
) -> float:
    """Estimate fundamental pitch (Hz) via Harmonic Product Spectrum."""
    sr = validate_sample_rate(sample_rate_hz)
    nh = validate_int_no_bool("num_harmonics", num_harmonics)
    if nh == 0:
        raise MidiEditError.zero_division("num_harmonics")
    if nh < 1 or nh > 64:
        raise MidiEditError.invalid_parameter(
            "num_harmonics", f"num_harmonics {nh} out of 1..=64"
        )
    fmin, fmax = _validate_freq_band(f_min, f_max, sr / 2.0)
    nf: int | None = None
    if n_fft is not None:
        nf = _validate_fft_len("n_fft", n_fft)
    b = resolve_work_budget(budget)
    clean = _validate_audio_samples(samples, b, allow_empty=True)
    n_clean = len(clean)
    if n_clean > 0:
        if nf is None:
            p2 = 1 if n_clean <= 1 else 1 << (n_clean - 1).bit_length()
            fft_len = min(8_192, max(1_024, p2))
        else:
            fft_len = nf
        hps_work = fft_len * fft_len.bit_length() + (fft_len // 2 + 1) * nh
        hps_alloc = fft_len * 32
        b.check_available(hps_work)
        b.check_alloc(hps_alloc)
        b.charge(hps_work)
        b.charge_alloc(hps_alloc)
    return _hps_pitch_clean(clean, sr, nh, fmin, fmax, nf)


@dataclass(frozen=True, slots=True)
class AudioTranscriptionConfig:
    """Configuration for ``transcribe_audio_to_notes``."""

    bpm: float = 120.0
    ppqn: int = 480
    channel: int = 0
    quantize_grid_ticks: int | None = None
    quantize_strength: float = 1.0
    use_mpe: bool = True
    mpe_bend_range_semitones: int = DEFAULT_MPE_BEND_RANGE_SEMITONES
    scale_snap: ScaleSnapMode | None = None
    onset_threshold_factor: float = 1.5
    min_onset_distance_seconds: float = 0.08
    a4_hz: float = DEFAULT_A4_HZ

    def __post_init__(self) -> None:
        b = validate_bpm(self.bpm)
        p = validate_ppqn(self.ppqn)
        ch = validate_channel(self.channel)
        if self.quantize_grid_ticks is not None:
            g = validate_int_no_bool(
                "quantize_grid_ticks", self.quantize_grid_ticks
            )
            if g < 0:
                raise MidiEditError.invalid_parameter(
                    "quantize_grid_ticks", "must be >= 0"
                )
            if g == 0:
                raise MidiEditError.zero_division("quantize_grid_ticks")
            object.__setattr__(self, "quantize_grid_ticks", g)
        qs = validate_finite_range(
            "quantize_strength", self.quantize_strength, 0.0, 1.0
        )
        um = validate_bool_strict("use_mpe", self.use_mpe)
        mbr = validate_int_no_bool(
            "mpe_bend_range_semitones", self.mpe_bend_range_semitones
        )
        if mbr < 1 or mbr > MAX_MPE_BEND_RANGE_SEMITONES:
            raise MidiEditError.invalid_parameter(
                "mpe_bend_range_semitones",
                (
                    f"mpe_bend_range_semitones {mbr} out of "
                    f"1..={MAX_MPE_BEND_RANGE_SEMITONES}"
                ),
            )
        if self.scale_snap is not None and not isinstance(
            self.scale_snap, ScaleSnapMode
        ):
            raise MidiEditError.invalid_parameter(
                "scale_snap",
                f"expected ScaleSnapMode, got {type(self.scale_snap).__name__}",
            )
        otf = validate_positive_finite(
            "onset_threshold_factor", self.onset_threshold_factor, 10.0
        )
        mods = validate_positive_finite(
            "min_onset_distance_seconds", self.min_onset_distance_seconds, 10.0
        )
        a4 = validate_finite_range("a4_hz", self.a4_hz, 100.0, 2_000.0)
        object.__setattr__(self, "bpm", b)
        object.__setattr__(self, "ppqn", p)
        object.__setattr__(self, "channel", ch)
        object.__setattr__(self, "quantize_strength", qs)
        object.__setattr__(self, "use_mpe", um)
        object.__setattr__(self, "mpe_bend_range_semitones", mbr)
        object.__setattr__(self, "onset_threshold_factor", otf)
        object.__setattr__(self, "min_onset_distance_seconds", mods)
        object.__setattr__(self, "a4_hz", a4)

    def validate(self) -> None:
        _ = AudioTranscriptionConfig(
            bpm=self.bpm,
            ppqn=self.ppqn,
            channel=self.channel,
            quantize_grid_ticks=self.quantize_grid_ticks,
            quantize_strength=self.quantize_strength,
            use_mpe=self.use_mpe,
            mpe_bend_range_semitones=self.mpe_bend_range_semitones,
            scale_snap=self.scale_snap,
            onset_threshold_factor=self.onset_threshold_factor,
            min_onset_distance_seconds=self.min_onset_distance_seconds,
            a4_hz=self.a4_hz,
        )


@dataclass(frozen=True, slots=True)
class TranscriptionResult:
    """Output of ``transcribe_audio_to_notes``."""

    notes: tuple[PianoRollNote, ...]
    midi_file: MidiFile

    def __post_init__(self) -> None:
        seq = validate_sequence_bounds(self.notes, "MAX_EVENTS", MAX_EVENTS)
        validated: list[PianoRollNote] = []
        for idx, n in enumerate(seq):
            if not isinstance(n, PianoRollNote):
                raise MidiEditError.invalid_parameter(
                    f"notes[{idx}]",
                    f"expected PianoRollNote, got {type(n).__name__}",
                )
            validated.append(n.validate())
        if not isinstance(self.midi_file, MidiFile):
            raise MidiEditError.invalid_parameter(
                "midi_file",
                f"expected MidiFile, got {type(self.midi_file).__name__}",
            )
        object.__setattr__(self, "notes", tuple(validated))


def transcribe_audio_to_notes(
    samples: Sequence[float],
    sample_rate_hz: float,
    config: AudioTranscriptionConfig | None = None,
    budget: WorkBudget | None = None,
) -> TranscriptionResult:
    """Transcribe a finite mono audio buffer into ``PianoRollNote``s and SMF."""
    cfg = AudioTranscriptionConfig() if config is None else config
    if not isinstance(cfg, AudioTranscriptionConfig):
        raise MidiEditError.invalid_parameter(
            "config",
            f"expected AudioTranscriptionConfig, got {type(cfg).__name__}",
        )
    cfg.validate()
    sr = validate_sample_rate(sample_rate_hz)
    seq = validate_sequence_bounds(
        samples, "MAX_AUDIO_SAMPLES", MAX_AUDIO_SAMPLES
    )
    if len(seq) == 0:
        raise MidiEditError.invalid_parameter(
            "samples", "audio buffer must be non-empty"
        )
    b = resolve_work_budget(budget)

    n_samples = len(seq)
    b.reserve_output(n_samples, ELEMENT_BYTES_F64, n_samples)
    clean: list[float] = []
    for s in seq:
        c = canonicalize_f64("samples", s)
        if abs(c) > 1.0e6:
            raise MidiEditError.out_of_bounds(
                "audio sample magnitude exceeds 1.0e6"
            )
        clean.append(c)

    b.check_available(n_samples)
    b.charge(n_samples)
    overall_rms = _rms_energy_clean(clean)
    notes: list[PianoRollNote] = []

    if overall_rms >= 1.0e-4:
        num_frames = 1 if n_samples < 1024 else 1 + (n_samples - 1024) // 512
        stft_alloc = n_samples * 12 + num_frames * (513 * 16 + 64)
        stft_work = n_samples * 4 + num_frames * 10_240
        b.check_available(stft_work)
        b.check_alloc(stft_alloc)
        b.charge(stft_work)
        b.charge_alloc(stft_alloc)

        onsets = _detect_onsets_clean(
            clean,
            sr,
            512,
            1024,
            cfg.onset_threshold_factor,
            cfg.min_onset_distance_seconds,
        )
        if not onsets:
            onsets = [0.0]

        total_dur_sec = float(n_samples) / sr
        tps = (cfg.bpm * float(cfg.ppqn)) / 60.0
        strength_milli = max(
            0, min(1000, rust_round(cfg.quantize_strength * 1000.0))
        )
        max_win = max(4_096, min(16_384, math.ceil(3.0 * sr / 40.0)))

        max_notes = min(len(onsets), MAX_EVENTS)
        b.reserve_output(max_notes, ELEMENT_BYTES_NOTE, max_notes)

        for idx, t_start in enumerate(onsets):
            if len(notes) >= MAX_EVENTS:
                break
            t_next = onsets[idx + 1] if idx + 1 < len(onsets) else total_dur_sec
            s_start = min(n_samples, max(0, rust_round(t_start * sr)))
            s_end = min(n_samples, max(0, rust_round(t_next * sr)))
            if s_end - s_start < 64:
                continue

            seg = clean[s_start:s_end]
            skip = min(len(seg) // 4, int(0.015 * sr))
            stable = seg[skip:] if len(seg) > skip + 32 else seg

            pitch_slice = stable[: min(len(stable), max_win)]
            tau_max = min(len(pitch_slice) // 2, math.ceil(sr / 40.0))
            w_size = max(0, len(pitch_slice) - tau_max)
            yin_work = max(len(pitch_slice), (tau_max * w_size) // 4)
            yin_alloc = (tau_max + 1) * 16
            b.check_available(yin_work)
            b.check_alloc(yin_alloc)
            b.charge(yin_work)
            b.charge_alloc(yin_alloc)

            pitch_hz = _yin_pitch_clean(pitch_slice, sr, 40.0, 2000.0, 0.15)
            if pitch_hz <= 0.0:
                hps_work = 8_192 * 14
                hps_alloc = 8_192 * 24
                b.check_available(hps_work)
                b.check_alloc(hps_alloc)
                b.charge(hps_work)
                b.charge_alloc(hps_alloc)
                pitch_hz = _hps_pitch_clean(
                    pitch_slice, sr, 5, 40.0, 2000.0, None
                )
            if pitch_hz <= 0.0:
                continue

            note_pitch = frequency_to_note(pitch_hz, cfg.a4_hz)
            if note_pitch.midi < 0 or note_pitch.midi > 127:
                continue

            raw_start = max(0, rust_round(t_start * tps))
            if cfg.quantize_grid_ticks is not None:
                start_tick = quantize_tick_swung_checked(
                    raw_start, cfg.quantize_grid_ticks, strength_milli, 0
                )
            else:
                start_tick = min(raw_start, MAX_TICK - 1)

            seg_dur_ticks = max(
                1,
                min(
                    MAX_TICK - start_tick,
                    max(1, rust_round((t_next - t_start) * tps)),
                ),
            )

            rms_work = len(stable)
            b.check_available(rms_work)
            b.charge(rms_work)
            seg_rms = _rms_energy_clean(stable)
            vel = max(1, min(127, rust_round(seg_rms * 200.0)))
            bend_cents = (
                max(-50.0, min(50.0, note_pitch.cents)) if cfg.use_mpe else 0.0
            )

            notes.append(
                PianoRollNote.with_mpe(
                    start_tick,
                    seg_dur_ticks,
                    cfg.channel,
                    note_pitch.midi,
                    vel,
                    bend_cents,
                    64,
                    0,
                )
            )

    if cfg.scale_snap is not None and notes:
        tuning = (
            TuningOutputMode.MpeShrutiMicrotonal(
                sa_hz=DEFAULT_SA_HZ,
                bend_range_semitones=cfg.mpe_bend_range_semitones,
            )
            if cfg.use_mpe
            else TuningOutputMode.TwelveTetMidi
        )
        notes = snap_notes_to_scale(notes, cfg.scale_snap, tuning, b)

    mpe_opt = cfg.mpe_bend_range_semitones if cfg.use_mpe else None
    midi_file = notes_to_midi_file(notes, cfg.ppqn, cfg.bpm, mpe_opt, b)
    return TranscriptionResult(notes=tuple(notes), midi_file=midi_file)


@dataclass(frozen=True, slots=True)
class AnalysisFrame:
    """Pre-extracted audio analysis frame for deterministic transcription."""

    time_seconds: float
    is_onset: bool
    pitch_hz: float
    rms_amplitude: float

    def __post_init__(self) -> None:
        t = validate_finite_range("time_seconds", self.time_seconds, 0.0, 86_400.0)
        onset = validate_bool_strict("is_onset", self.is_onset)
        phz = validate_finite_range("pitch_hz", self.pitch_hz, 0.0, 96_000.0)
        rms = validate_finite_range("rms_amplitude", self.rms_amplitude, 0.0, 1.0)
        object.__setattr__(self, "time_seconds", t)
        object.__setattr__(self, "is_onset", onset)
        object.__setattr__(self, "pitch_hz", phz)
        object.__setattr__(self, "rms_amplitude", rms)


@dataclass(frozen=True, slots=True)
class FrameTranscriptionConfig:
    """Configuration for ``transcribe_frames_to_notes``."""

    bpm: float = 120.0
    ppqn: int = 480
    channel: int = 0
    use_mpe: bool = True
    a4_hz: float = DEFAULT_A4_HZ
    min_rms_threshold: float = 0.01

    def __post_init__(self) -> None:
        b = validate_bpm(self.bpm)
        p = validate_ppqn(self.ppqn)
        ch = validate_channel(self.channel)
        um = validate_bool_strict("use_mpe", self.use_mpe)
        a4 = validate_finite_range("a4_hz", self.a4_hz, 100.0, 2_000.0)
        mr = validate_finite_range(
            "min_rms_threshold", self.min_rms_threshold, 0.0, 1.0
        )
        object.__setattr__(self, "bpm", b)
        object.__setattr__(self, "ppqn", p)
        object.__setattr__(self, "channel", ch)
        object.__setattr__(self, "use_mpe", um)
        object.__setattr__(self, "a4_hz", a4)
        object.__setattr__(self, "min_rms_threshold", mr)


def transcribe_frames_to_notes(
    frames: Sequence[AnalysisFrame],
    config: FrameTranscriptionConfig | None = None,
    budget: WorkBudget | None = None,
) -> list[PianoRollNote]:
    """Convert pre-extracted ``AnalysisFrame``s into ``PianoRollNote``s."""
    cfg = FrameTranscriptionConfig() if config is None else config
    if not isinstance(cfg, FrameTranscriptionConfig):
        raise MidiEditError.invalid_parameter(
            "config",
            f"expected FrameTranscriptionConfig, got {type(cfg).__name__}",
        )
    seq = validate_sequence_bounds(frames, "MAX_EVENTS", MAX_EVENTS)
    b = resolve_work_budget(budget)
    b.check_available(len(seq))

    prev_time = -1.0
    valid_frames: list[AnalysisFrame] = []
    for idx, fr in enumerate(seq):
        b.charge(1)
        if not isinstance(fr, AnalysisFrame):
            raise MidiEditError.invalid_parameter(
                f"frames[{idx}]",
                f"expected AnalysisFrame, got {type(fr).__name__}",
            )
        t = validate_finite_range(
            "time_seconds", fr.time_seconds, 0.0, 86_400.0
        )
        if idx > 0 and t < prev_time:
            raise MidiEditError.invalid_parameter(
                "time_seconds",
                f"frame timestamps must be non-decreasing at index {idx}",
            )
        prev_time = t
        valid_frames.append(fr)

    tps = (cfg.bpm * float(cfg.ppqn)) / 60.0
    b.reserve_output(len(valid_frames), ELEMENT_BYTES_NOTE, len(valid_frames))
    out: list[PianoRollNote] = []

    idx = 0
    n_frames = len(valid_frames)
    while idx < n_frames:
        fr = valid_frames[idx]
        if (
            (not fr.is_onset and idx > 0)
            or fr.pitch_hz <= 0.0
            or fr.rms_amplitude < cfg.min_rms_threshold
        ):
            idx += 1
            continue
        end_idx = idx + 1
        while (
            end_idx < n_frames
            and not valid_frames[end_idx].is_onset
            and valid_frames[end_idx].rms_amplitude >= cfg.min_rms_threshold
        ):
            end_idx += 1
        t_end = (
            valid_frames[end_idx].time_seconds
            if end_idx < n_frames
            else valid_frames[end_idx - 1].time_seconds + 0.1
        )
        np = frequency_to_note(fr.pitch_hz, cfg.a4_hz)
        if 0 <= np.midi <= 127:
            start_tick = min(
                MAX_TICK - 1, max(0, rust_round(fr.time_seconds * tps))
            )
            dur_raw = max(1, rust_round(max(0.01, t_end - fr.time_seconds) * tps))
            dur_ticks = max(1, min(MAX_TICK - start_tick, dur_raw))
            vel = max(1, min(127, rust_round(fr.rms_amplitude * 127.0)))
            bend = max(-50.0, min(50.0, np.cents)) if cfg.use_mpe else 0.0
            out.append(
                PianoRollNote.with_mpe(
                    start_tick,
                    dur_ticks,
                    cfg.channel,
                    np.midi,
                    vel,
                    bend,
                    64,
                    0,
                )
            )
        idx = end_idx

    return out
