"""2D Spectral Selection, Spot-Healing, Freeze, Morph & HPSS (``AUD04 §1``).

Literate Design Overview
------------------------

1. **Safe Padded STFT & ``COLA_NORM_FLOOR``**:
   Input signals of length ``N`` are zero-padded by ``pad = fft_size - hop_size``
   on the left and ``pad + extra_tail`` on the right so every input sample
   receives full overlap-add window coverage (``sum(w^2) >= 0.5 >> COLA_NORM_FLOOR``).
   During ISTFT reconstruction, samples are divided by ``ola_norm[i]`` only
   when ``ola_norm[i] > COLA_NORM_FLOOR = 1.0e-3``, preventing numerical roundoff
   on silent outer boundaries from being amplified.
2. **2D Spectral Frequency Selection (``SpectralRegion``, ``SpectralMask``)**:
   Each mask selects a 2D rectangle ``[start_frame, end_frame) x [low_hz, high_hz]``
   with raised-cosine edge feathering (``feather_bins <= 64``,
   ``feather_frames <= 32``) and applies localized gain ``gain_db in [-96.0, +24.0]``.
   Overlapping masks accumulate feathered dB deltas clamped to
   ``[MIN_GAIN_DB, MAX_GAIN_DB]``.
3. **2D Spectral Spot-Healing Brush (``SpectralSpotHeal``)**:
   Heals localized coughs, squeaks, and clicks inside a 2D spectrogram patch
   by iterative boundary-distance ("onion-peel") inverse-distance-weighted
   inpainting from clean surrounding cells within ``neighborhood_radius <= 16``,
   preserving phase where signal exists and interpolating smooth neighbor
   phasors in silent holes.
4. **Spectral Freeze, Morph & HPSS**:
   - ``spectral_freeze`` sustains a frozen spectral snapshot using coherent
     bin phase advancement.
   - ``spectral_morph`` interpolates STFT magnitudes and unit phasors between
     two equal-length signals.
   - ``hpss`` separates harmonic and percussive components via Fitzgerald
     median filtering and Wiener soft masking.
"""

from __future__ import annotations

import math
from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass
from enum import Enum

from audio_spectral_editor._fft import irfft_scalar, rfft_scalar
from audio_spectral_editor.error import (
    COLA_NORM_FLOOR,
    MAX_CHANNELS,
    MAX_FEATHER_BINS,
    MAX_FEATHER_FRAMES,
    MAX_FFT_SIZE,
    MAX_GAIN_DB,
    MAX_MASKS,
    MAX_OUTPUT_FRAMES,
    MAX_SAMPLE_RATE_HZ,
    MAX_SPOT_RADIUS,
    MIN_CHANNELS,
    MIN_FFT_SIZE,
    MIN_GAIN_DB,
    SpectralEditorError,
    WorkBudget,
    db_to_linear,
    finish_output_sample,
    flush_denormal_unchecked,
    validate_audio_block_with_budget,
    validate_budget_arg,
    validate_finite_range,
    validate_int_no_bool,
    validate_mono_samples_with_budget,
    validate_mutable_audio_block_with_budget,
    validate_sample_rate,
    validate_sequence_bounds,
    write_back_block_inplace,
)

MAX_HPSS_KERNEL: int = 65


class WindowType(Enum):
    """Analysis/synthesis window shapes for STFT processing."""

    RECTANGULAR = "rectangular"
    HAMMING = "hamming"
    HANN = "hann"
    BLACKMAN = "blackman"


@dataclass(frozen=True, slots=True)
class SpectralConfig:
    """STFT configuration for 2D spectral editing (``AUD04 §1``)."""

    sample_rate_hz: float = 48_000.0
    fft_size: int = 2_048
    hop_size: int = 512
    window: WindowType = WindowType.HANN

    def validate(self) -> SpectralConfig:
        """Validate configuration parameters against ``AUD04`` bounds."""
        sr = validate_sample_rate(self.sample_rate_hz)
        nf = validate_int_no_bool("fft_size", self.fft_size)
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
        hop = validate_int_no_bool("hop_size", self.hop_size)
        if hop < 0:
            raise SpectralEditorError.invalid_parameter("hop_size", "must be > 0")
        if hop == 0:
            raise SpectralEditorError.zero_dimension("hop_size")
        min_hop = max(1, nf // 8)
        max_hop = nf // 2
        if hop < min_hop or hop > max_hop:
            raise SpectralEditorError.invalid_parameter(
                "hop_size",
                f"hop_size {hop} must be in [{min_hop}, {max_hop}] for fft_size {nf}",
            )
        if not isinstance(self.window, WindowType):
            raise SpectralEditorError.invalid_parameter(
                "window", "must be a WindowType"
            )
        return SpectralConfig(
            sample_rate_hz=sr,
            fft_size=nf,
            hop_size=hop,
            window=self.window,
        )


@dataclass(frozen=True, slots=True)
class SpectralRegion:
    """2D time-frequency selection rectangle with raised-cosine edge feathering."""

    start_frame: int
    end_frame: int
    low_hz: float
    high_hz: float
    feather_bins: int = 0
    feather_frames: int = 0

    def __post_init__(self) -> None:
        sf = validate_int_no_bool("start_frame", self.start_frame)
        ef = validate_int_no_bool("end_frame", self.end_frame)
        if sf < 0 or sf >= ef:
            raise SpectralEditorError.invalid_parameter(
                "end_frame",
                f"start_frame ({sf}) must be >= 0 and < end_frame ({ef})",
            )
        nyquist_max = MAX_SAMPLE_RATE_HZ * 0.5
        low = validate_finite_range("low_hz", self.low_hz, 0.0, nyquist_max)
        high = validate_finite_range("high_hz", self.high_hz, low, nyquist_max)
        fb = validate_int_no_bool("feather_bins", self.feather_bins)
        if fb < 0:
            raise SpectralEditorError.invalid_parameter(
                "feather_bins", "must be >= 0"
            )
        if fb > MAX_FEATHER_BINS:
            raise SpectralEditorError.limit_exceeded(
                "MAX_FEATHER_BINS", fb, MAX_FEATHER_BINS
            )
        ff = validate_int_no_bool("feather_frames", self.feather_frames)
        if ff < 0:
            raise SpectralEditorError.invalid_parameter(
                "feather_frames", "must be >= 0"
            )
        if ff > MAX_FEATHER_FRAMES:
            raise SpectralEditorError.limit_exceeded(
                "MAX_FEATHER_FRAMES", ff, MAX_FEATHER_FRAMES
            )
        object.__setattr__(self, "low_hz", low)
        object.__setattr__(self, "high_hz", high)

    @classmethod
    def new(
        cls,
        start_frame: int,
        end_frame: int,
        low_hz: float,
        high_hz: float,
        feather_bins: int,
        feather_frames: int,
        sample_rate_hz: float,
    ) -> SpectralRegion:
        """Construct and validate a ``SpectralRegion`` against ``sample_rate_hz``."""
        sr = validate_sample_rate(sample_rate_hz)
        sf = validate_int_no_bool("start_frame", start_frame)
        ef = validate_int_no_bool("end_frame", end_frame)
        if sf < 0 or sf >= ef:
            raise SpectralEditorError.invalid_parameter(
                "end_frame",
                f"start_frame ({sf}) must be >= 0 and < end_frame ({ef})",
            )
        nyquist = sr * 0.5
        low = validate_finite_range("low_hz", low_hz, 0.0, nyquist)
        high = validate_finite_range("high_hz", high_hz, low, nyquist)
        fb = validate_int_no_bool("feather_bins", feather_bins)
        if fb < 0:
            raise SpectralEditorError.invalid_parameter(
                "feather_bins", "must be >= 0"
            )
        if fb > MAX_FEATHER_BINS:
            raise SpectralEditorError.limit_exceeded(
                "MAX_FEATHER_BINS", fb, MAX_FEATHER_BINS
            )
        ff = validate_int_no_bool("feather_frames", feather_frames)
        if ff < 0:
            raise SpectralEditorError.invalid_parameter(
                "feather_frames", "must be >= 0"
            )
        if ff > MAX_FEATHER_FRAMES:
            raise SpectralEditorError.limit_exceeded(
                "MAX_FEATHER_FRAMES", ff, MAX_FEATHER_FRAMES
            )
        return cls(
            start_frame=sf,
            end_frame=ef,
            low_hz=low,
            high_hz=high,
            feather_bins=fb,
            feather_frames=ff,
        )

    def validate_against_signal(
        self, total_frames: int, sample_rate_hz: float
    ) -> SpectralRegion:
        """Validate this region against ``total_frames`` and ``sample_rate_hz``."""
        clean = SpectralRegion.new(
            self.start_frame,
            self.end_frame,
            self.low_hz,
            self.high_hz,
            self.feather_bins,
            self.feather_frames,
            sample_rate_hz,
        )
        if clean.end_frame > total_frames:
            raise SpectralEditorError.invalid_parameter(
                "end_frame",
                f"region end_frame ({clean.end_frame}) exceeds signal length "
                f"({total_frames})",
            )
        return clean


@dataclass(frozen=True, slots=True)
class SpectralMask:
    """2D spectral gain mask over a ``SpectralRegion``."""

    region: SpectralRegion
    gain_db: float

    def __post_init__(self) -> None:
        if not isinstance(self.region, SpectralRegion):
            raise SpectralEditorError.invalid_parameter(
                "region", "must be a SpectralRegion"
            )
        gain = validate_finite_range(
            "gain_db", self.gain_db, MIN_GAIN_DB, MAX_GAIN_DB
        )
        object.__setattr__(self, "gain_db", gain)

    @classmethod
    def new(cls, region: SpectralRegion, gain_db: float) -> SpectralMask:
        """Construct and validate a ``SpectralMask``."""
        return cls(region=region, gain_db=gain_db)


@dataclass(frozen=True, slots=True)
class SpectralSpotHeal:
    """2D spectral spot-healing brush descriptor (``AUD04 §1``)."""

    region: SpectralRegion
    neighborhood_radius: int = 4
    strength: float = 1.0

    def __post_init__(self) -> None:
        if not isinstance(self.region, SpectralRegion):
            raise SpectralEditorError.invalid_parameter(
                "region", "must be a SpectralRegion"
            )
        r = validate_int_no_bool("neighborhood_radius", self.neighborhood_radius)
        if r < 0:
            raise SpectralEditorError.invalid_parameter(
                "neighborhood_radius", "must be >= 1"
            )
        if r == 0:
            raise SpectralEditorError.zero_dimension("neighborhood_radius")
        if r > MAX_SPOT_RADIUS:
            raise SpectralEditorError.limit_exceeded(
                "MAX_SPOT_RADIUS", r, MAX_SPOT_RADIUS
            )
        clean_strength = validate_finite_range(
            "strength", self.strength, 0.0, 1.0
        )
        object.__setattr__(self, "strength", clean_strength)

    @classmethod
    def new(
        cls,
        region: SpectralRegion,
        neighborhood_radius: int,
        strength: float,
    ) -> SpectralSpotHeal:
        """Construct and validate a ``SpectralSpotHeal`` descriptor."""
        return cls(
            region=region,
            neighborhood_radius=neighborhood_radius,
            strength=strength,
        )


def _build_window(window: WindowType, n_fft: int) -> list[float]:
    if n_fft <= 1:
        return [1.0] * n_fft
    m = float(n_fft - 1)
    if window is WindowType.RECTANGULAR:
        return [1.0] * n_fft
    if window is WindowType.HAMMING:
        return [
            0.54 - 0.46 * math.cos(2.0 * math.pi * float(n) / m)
            for n in range(n_fft)
        ]
    if window is WindowType.HANN:
        return [
            0.5 * (1.0 - math.cos(2.0 * math.pi * float(n) / m))
            for n in range(n_fft)
        ]
    return [
        0.42
        - 0.5 * math.cos(2.0 * math.pi * float(n) / m)
        + 0.08 * math.cos(4.0 * math.pi * float(n) / m)
        for n in range(n_fft)
    ]


class _StftWorkspace:
    __slots__ = (
        "n",
        "nf",
        "hop",
        "bins",
        "pad",
        "padded_len",
        "num_frames",
        "spec",
        "window",
    )

    def __init__(
        self,
        n: int,
        nf: int,
        hop: int,
        bins: int,
        pad: int,
        padded_len: int,
        num_frames: int,
        spec: list[float],
        window: list[float],
    ) -> None:
        self.n = n
        self.nf = nf
        self.hop = hop
        self.bins = bins
        self.pad = pad
        self.padded_len = padded_len
        self.num_frames = num_frames
        self.spec = spec
        self.window = window


def _forward_stft(
    samples: Sequence[float], config: SpectralConfig, budget: WorkBudget
) -> _StftWorkspace:
    n = len(samples)
    nf = config.fft_size
    hop = config.hop_size
    bins = nf // 2 + 1
    pad = nf - hop
    min_padded = n + 2 * pad
    remainder = max(0, min_padded - nf) % hop
    extra_tail = 0 if remainder == 0 else hop - remainder
    padded_len = min_padded + extra_tail
    num_frames = 1 + (padded_len - nf) // hop

    frame_floats = bins * 2
    budget.charge(padded_len + num_frames * bins)

    padded = [0.0] * padded_len
    for i, s in enumerate(samples):
        padded[pad + i] = flush_denormal_unchecked(float(s))

    window = _build_window(config.window, nf)
    spec = [0.0] * (num_frames * frame_floats)
    frame_buf = [0.0] * nf

    for m in range(num_frames):
        budget.charge(nf)
        start = m * hop
        for j in range(nf):
            frame_buf[j] = padded[start + j] * window[j]
        frame_spec = rfft_scalar(frame_buf, budget)
        row_off = m * frame_floats
        spec[row_off : row_off + frame_floats] = frame_spec

    return _StftWorkspace(
        n=n,
        nf=nf,
        hop=hop,
        bins=bins,
        pad=pad,
        padded_len=padded_len,
        num_frames=num_frames,
        spec=spec,
        window=window,
    )


def _inverse_stft_ola(ws: _StftWorkspace, budget: WorkBudget) -> list[float]:
    frame_floats = ws.bins * 2
    ola_buf = [0.0] * ws.padded_len
    ola_norm = [0.0] * ws.padded_len

    for m in range(ws.num_frames):
        budget.charge(ws.nf)
        start = m * ws.hop
        row_off = m * frame_floats
        time_frame = irfft_scalar(
            ws.spec[row_off : row_off + frame_floats], ws.nf, budget
        )
        for j in range(ws.nf):
            w = ws.window[j]
            ola_buf[start + j] += time_frame[j] * w
            ola_norm[start + j] += w * w

    budget.charge(ws.padded_len)
    out: list[float] = []
    end_valid = ws.pad + ws.n
    for i in range(ws.padded_len):
        val = ola_buf[i] / ola_norm[i] if ola_norm[i] > COLA_NORM_FLOOR else ola_buf[i]
        if not math.isfinite(val):
            raise SpectralEditorError.non_finite_output()
        if ws.pad <= i < end_valid:
            out.append(finish_output_sample(val))
    return out


@dataclass(frozen=True, slots=True)
class _MappedRegion:
    m_lo: int
    m_hi: int
    k_lo: int
    k_hi: int
    ext_m_lo: int
    ext_m_hi: int
    ext_k_lo: int
    ext_k_hi: int
    feather_frames: int
    feather_bins: int


def _map_region_to_grid(
    region: SpectralRegion, ws: _StftWorkspace, sr: float
) -> _MappedRegion:
    half_hop = ws.hop // 2
    shift = (ws.nf // 2) - ws.pad
    start_s = region.start_frame
    end_s = region.end_frame

    num_lo = start_s - shift - half_hop + 1
    m_lo = (
        0
        if num_lo <= 0
        else min((num_lo + ws.hop - 1) // ws.hop, ws.num_frames)
    )

    num_hi = end_s - 1 - shift + half_hop
    m_hi = 0 if num_hi < 0 else min(num_hi // ws.hop + 1, ws.num_frames)

    if m_lo >= m_hi:
        mid_s = 0.5 * float(region.start_frame + region.end_frame)
        nearest_m = int(
            max(
                0.0,
                min(
                    float(max(0, ws.num_frames - 1)),
                    round((mid_s - float(shift)) / float(ws.hop)),
                ),
            )
        )
        m_lo = nearest_m
        m_hi = min(nearest_m + 1, ws.num_frames)

    hz_per_bin = sr / float(ws.nf)
    k_lo = min(
        max(0, math.ceil((region.low_hz - 1.0e-9) / hz_per_bin)),
        ws.bins,
    )
    k_hi = min(
        max(0, math.floor((region.high_hz + 1.0e-9) / hz_per_bin) + 1),
        ws.bins,
    )

    while k_lo > 0 and float(k_lo - 1) * hz_per_bin >= region.low_hz - 1.0e-9:
        k_lo -= 1
    while k_lo < ws.bins and float(k_lo) * hz_per_bin < region.low_hz - 1.0e-9:
        k_lo += 1
    while k_hi < ws.bins and float(k_hi) * hz_per_bin <= region.high_hz + 1.0e-9:
        k_hi += 1
    while k_hi > 0 and float(k_hi - 1) * hz_per_bin > region.high_hz + 1.0e-9:
        k_hi -= 1

    if k_lo >= k_hi:
        mid_hz = 0.5 * (region.low_hz + region.high_hz)
        nearest_k = int(
            max(
                0.0,
                min(
                    float(max(0, ws.bins - 1)),
                    round(mid_hz / hz_per_bin),
                ),
            )
        )
        k_lo = nearest_k
        k_hi = min(nearest_k + 1, ws.bins)

    return _MappedRegion(
        m_lo=m_lo,
        m_hi=m_hi,
        k_lo=k_lo,
        k_hi=k_hi,
        ext_m_lo=max(0, m_lo - region.feather_frames),
        ext_m_hi=min(ws.num_frames, m_hi + region.feather_frames),
        ext_k_lo=max(0, k_lo - region.feather_bins),
        ext_k_hi=min(ws.bins, k_hi + region.feather_bins),
        feather_frames=region.feather_frames,
        feather_bins=region.feather_bins,
    )


def _raised_cosine_weight(idx: int, lo: int, hi: int, feather: int) -> float:
    if idx < lo:
        dist = lo - idx
    elif idx >= hi:
        dist = idx - hi + 1
    else:
        dist = 0
    if dist == 0:
        return 1.0
    if dist > feather:
        return 0.0
    return 0.5 * (1.0 + math.cos(math.pi * float(dist) / float(feather + 1)))


def _validate_masks(
    masks: object, n: int, sample_rate_hz: float
) -> list[SpectralMask]:
    seq = validate_sequence_bounds(
        masks, "masks", max_len=MAX_MASKS, limit_name="MAX_MASKS"
    )
    validated: list[SpectralMask] = []
    for mask in seq:
        if not isinstance(mask, SpectralMask):
            raise SpectralEditorError.invalid_parameter(
                "masks", "each item must be a SpectralMask"
            )
        region = mask.region.validate_against_signal(n, sample_rate_hz)
        validated.append(SpectralMask.new(region, mask.gain_db))
    return validated


def _validate_heals(
    heals: object, n: int, sample_rate_hz: float
) -> list[SpectralSpotHeal]:
    seq = validate_sequence_bounds(
        heals, "heals", max_len=MAX_MASKS, limit_name="MAX_MASKS"
    )
    validated: list[SpectralSpotHeal] = []
    for heal in seq:
        if not isinstance(heal, SpectralSpotHeal):
            raise SpectralEditorError.invalid_parameter(
                "heals", "each item must be a SpectralSpotHeal"
            )
        region = heal.region.validate_against_signal(n, sample_rate_hz)
        validated.append(
            SpectralSpotHeal.new(region, heal.neighborhood_radius, heal.strength)
        )
    return validated


def _apply_masks_to_workspace(
    ws: _StftWorkspace,
    sample_rate_hz: float,
    masks: Sequence[SpectralMask],
    budget: WorkBudget,
) -> None:
    if not masks:
        return
    total_cells = ws.num_frames * ws.bins
    budget.charge(total_cells)
    gain_db_grid = [0.0] * total_cells
    touched = [False] * total_cells
    dirty_m_lo = ws.num_frames
    dirty_m_hi = 0
    dirty_k_lo = ws.bins
    dirty_k_hi = 0

    for mask in masks:
        budget.charge(1)
        if mask.gain_db == 0.0:
            continue
        mapped = _map_region_to_grid(mask.region, ws, sample_rate_hz)
        rows = mapped.ext_m_hi - mapped.ext_m_lo
        cols = mapped.ext_k_hi - mapped.ext_k_lo
        budget.charge(rows * cols)
        dirty_m_lo = min(dirty_m_lo, mapped.ext_m_lo)
        dirty_m_hi = max(dirty_m_hi, mapped.ext_m_hi)
        dirty_k_lo = min(dirty_k_lo, mapped.ext_k_lo)
        dirty_k_hi = max(dirty_k_hi, mapped.ext_k_hi)

        for m in range(mapped.ext_m_lo, mapped.ext_m_hi):
            wt = _raised_cosine_weight(
                m, mapped.m_lo, mapped.m_hi, mapped.feather_frames
            )
            if wt <= 0.0:
                continue
            row_off = m * ws.bins
            for k in range(mapped.ext_k_lo, mapped.ext_k_hi):
                wf = _raised_cosine_weight(
                    k, mapped.k_lo, mapped.k_hi, mapped.feather_bins
                )
                alpha = wt * wf
                if alpha > 0.0:
                    cell = row_off + k
                    updated = gain_db_grid[cell] + alpha * mask.gain_db
                    gain_db_grid[cell] = max(
                        MIN_GAIN_DB, min(MAX_GAIN_DB, updated)
                    )
                    touched[cell] = True

    if dirty_m_lo < dirty_m_hi and dirty_k_lo < dirty_k_hi:
        frame_floats = ws.bins * 2
        for m in range(dirty_m_lo, dirty_m_hi):
            row_off = m * ws.bins
            spec_row = m * frame_floats
            for k in range(dirty_k_lo, dirty_k_hi):
                cell = row_off + k
                if touched[cell]:
                    budget.charge(1)
                    g = db_to_linear(gain_db_grid[cell])
                    ws.spec[spec_row + 2 * k] *= g
                    ws.spec[spec_row + 2 * k + 1] *= g


def _apply_spot_heals_to_workspace(
    ws: _StftWorkspace,
    sample_rate_hz: float,
    heals: Sequence[SpectralSpotHeal],
    budget: WorkBudget,
) -> None:
    if not heals:
        return
    total_cells = ws.num_frames * ws.bins
    frame_floats = ws.bins * 2

    budget.charge(total_cells * 3)
    mags = [0.0] * total_cells
    work_re = [0.0] * total_cells
    work_im = [0.0] * total_cells
    for m in range(ws.num_frames):
        row = m * frame_floats
        base = m * ws.bins
        for k in range(ws.bins):
            re_v = ws.spec[row + 2 * k]
            im_v = ws.spec[row + 2 * k + 1]
            idx = base + k
            mags[idx] = math.hypot(re_v, im_v)
            work_re[idx] = re_v
            work_im[idx] = im_v
    known = [True] * total_cells

    sentinel_ring = ws.num_frames + ws.bins + 1
    for heal in heals:
        budget.charge(1)
        if heal.strength == 0.0:
            continue
        mapped = _map_region_to_grid(heal.region, ws, sample_rate_hz)
        r = heal.neighborhood_radius

        core_rows = max(0, mapped.m_hi - mapped.m_lo)
        core_cols = max(0, mapped.k_hi - mapped.k_lo)
        core_cells = core_rows * core_cols
        patch_rows = max(0, mapped.ext_m_hi - mapped.ext_m_lo)
        patch_cols = max(0, mapped.ext_k_hi - mapped.ext_k_lo)
        patch_cells = patch_rows * patch_cols

        sort_log = max(1, max(2, core_cells).bit_length() - 1)
        core_cost = core_cells * (1 + sort_log)
        budget.charge(core_cost + patch_cells)

        orig_patch_mags: list[float] = []
        for m in range(mapped.ext_m_lo, mapped.ext_m_hi):
            row = m * ws.bins
            orig_patch_mags.extend(
                mags[row + mapped.ext_k_lo : row + mapped.ext_k_hi]
            )

        core_order: list[tuple[int, int, int]] = []
        for m in range(mapped.m_lo, mapped.m_hi):
            for k in range(mapped.k_lo, mapped.k_hi):
                known[m * ws.bins + k] = False
                d_left = m - mapped.m_lo + 1 if mapped.m_lo > 0 else sentinel_ring
                d_right = (
                    mapped.m_hi - m
                    if mapped.m_hi < ws.num_frames
                    else sentinel_ring
                )
                d_down = k - mapped.k_lo + 1 if mapped.k_lo > 0 else sentinel_ring
                d_up = mapped.k_hi - k if mapped.k_hi < ws.bins else sentinel_ring
                ring = min(d_left, d_right, d_down, d_up)
                core_order.append((ring, m, k))
        core_order.sort()

        for ring, m, k in core_order:
            cell = m * ws.bins + k
            if ring == sentinel_ring:
                known[cell] = True
                continue
            m_start = max(0, m - r)
            m_stop = min(ws.num_frames, m + r + 1)
            k_start = max(0, k - r)
            k_stop = min(ws.bins, k + r + 1)
            budget.charge((m_stop - m_start) * (k_stop - k_start))

            w_sum = 0.0
            mag_sum = 0.0
            re_sum = 0.0
            im_sum = 0.0
            for nm in range(m_start, m_stop):
                dm = float(abs(m - nm))
                dm2 = dm * dm
                n_row = nm * ws.bins
                for nk in range(k_start, k_stop):
                    n_cell = n_row + nk
                    if not known[n_cell]:
                        continue
                    dk = float(abs(k - nk))
                    d2 = dm2 + dk * dk
                    if d2 > 0.0:
                        w = 1.0 / d2
                        w_sum += w
                        mag_sum += w * mags[n_cell]
                        re_sum += w * work_re[n_cell]
                        im_sum += w * work_im[n_cell]

            if w_sum > 0.0:
                target_mag = mag_sum / w_sum
                orig_mag = orig_patch_mags[
                    (m - mapped.ext_m_lo) * patch_cols + (k - mapped.ext_k_lo)
                ]
                new_mag = orig_mag * (1.0 - heal.strength) + target_mag * heal.strength
                if orig_mag > 1.0e-12:
                    u_re = work_re[cell] / orig_mag
                    u_im = work_im[cell] / orig_mag
                else:
                    n_mag = math.hypot(re_sum, im_sum)
                    if n_mag > 1.0e-12:
                        u_re = re_sum / n_mag
                        u_im = im_sum / n_mag
                    else:
                        u_re = 1.0
                        u_im = 0.0
                mags[cell] = new_mag
                work_re[cell] = new_mag * u_re
                work_im[cell] = new_mag * u_im
            known[cell] = True

        for m in range(mapped.ext_m_lo, mapped.ext_m_hi):
            wt = _raised_cosine_weight(
                m, mapped.m_lo, mapped.m_hi, mapped.feather_frames
            )
            for k in range(mapped.ext_k_lo, mapped.ext_k_hi):
                if mapped.m_lo <= m < mapped.m_hi and mapped.k_lo <= k < mapped.k_hi:
                    continue
                wf = _raised_cosine_weight(
                    k, mapped.k_lo, mapped.k_hi, mapped.feather_bins
                )
                eff_alpha = wt * wf * heal.strength
                if eff_alpha <= 0.0:
                    continue
                m_start = max(0, m - r)
                m_stop = min(ws.num_frames, m + r + 1)
                k_start = max(0, k - r)
                k_stop = min(ws.bins, k + r + 1)
                budget.charge((m_stop - m_start) * (k_stop - k_start))

                w_sum = 0.0
                mag_sum = 0.0
                for nm in range(m_start, m_stop):
                    dm = float(abs(m - nm))
                    dm2 = dm * dm
                    n_row = nm * ws.bins
                    for nk in range(k_start, k_stop):
                        if nm == m and nk == k:
                            continue
                        dk = float(abs(k - nk))
                        w = 1.0 / (dm2 + dk * dk)
                        w_sum += w
                        mag_sum += w * mags[n_row + nk]
                if w_sum > 0.0:
                    cell = m * ws.bins + k
                    target_mag = mag_sum / w_sum
                    orig_mag = orig_patch_mags[
                        (m - mapped.ext_m_lo) * patch_cols + (k - mapped.ext_k_lo)
                    ]
                    new_mag = orig_mag * (1.0 - eff_alpha) + target_mag * eff_alpha
                    if orig_mag > 1.0e-12:
                        scale = new_mag / orig_mag
                        work_re[cell] *= scale
                        work_im[cell] *= scale
                    mags[cell] = new_mag

        for m in range(mapped.ext_m_lo, mapped.ext_m_hi):
            row = m * frame_floats
            base = m * ws.bins
            for k in range(mapped.ext_k_lo, mapped.ext_k_hi):
                cell = base + k
                ws.spec[row + 2 * k] = work_re[cell]
                ws.spec[row + 2 * k + 1] = work_im[cell]


def _validate_spectral_config(config: SpectralConfig | None) -> SpectralConfig:
    cfg = SpectralConfig() if config is None else config
    if not isinstance(cfg, SpectralConfig):
        raise SpectralEditorError.invalid_parameter(
            "config", "must be a SpectralConfig"
        )
    return cfg.validate()


def apply_spectral_masks(
    samples: Sequence[float],
    config: SpectralConfig | None = None,
    masks: Sequence[SpectralMask] = (),
) -> list[float]:
    """Apply 2D ``SpectralMask`` edits to a mono signal with default ``WorkBudget``."""
    return apply_spectral_masks_with_budget(samples, config, masks, WorkBudget())


def apply_spectral_masks_with_budget(
    samples: Sequence[float],
    config: SpectralConfig | None,
    masks: Sequence[SpectralMask],
    budget: WorkBudget,
) -> list[float]:
    """Apply 2D ``SpectralMask`` edits to a mono signal with explicit ``WorkBudget``."""
    validate_budget_arg(budget)
    cfg = _validate_spectral_config(config)
    clean = validate_mono_samples_with_budget(samples, "samples", budget)
    validated_masks = _validate_masks(masks, len(clean), cfg.sample_rate_hz)

    ws = _forward_stft(clean, cfg, budget)
    _apply_masks_to_workspace(ws, cfg.sample_rate_hz, validated_masks, budget)
    return _inverse_stft_ola(ws, budget)


def apply_spectral_masks_block(
    channels: Sequence[Sequence[float]],
    config: SpectralConfig | None = None,
    masks: Sequence[SpectralMask] = (),
) -> list[list[float]]:
    """Apply 2D ``SpectralMask`` edits across a multi-channel block (``1..=16`` ch)."""
    return apply_spectral_masks_block_with_budget(
        channels, config, masks, WorkBudget()
    )


def apply_spectral_masks_block_with_budget(
    channels: Sequence[Sequence[float]],
    config: SpectralConfig | None,
    masks: Sequence[SpectralMask],
    budget: WorkBudget,
) -> list[list[float]]:
    """Multi-channel ``apply_spectral_masks_block`` with an explicit ``WorkBudget``."""
    validate_budget_arg(budget)
    cfg = _validate_spectral_config(config)
    clean_block, n = validate_audio_block_with_budget(
        channels, MIN_CHANNELS, MAX_CHANNELS, budget
    )
    validated_masks = _validate_masks(masks, n, cfg.sample_rate_hz)

    out: list[list[float]] = []
    for ch in clean_block:
        ws = _forward_stft(ch, cfg, budget)
        _apply_masks_to_workspace(ws, cfg.sample_rate_hz, validated_masks, budget)
        out.append(_inverse_stft_ola(ws, budget))
    return out


def apply_spectral_masks_block_inplace(
    channels: Sequence[MutableSequence[float]],
    config: SpectralConfig | None = None,
    masks: Sequence[SpectralMask] = (),
) -> None:
    """In-place multi-channel ``SpectralMask`` application (atomic on error)."""
    budget = WorkBudget()
    cfg = _validate_spectral_config(config)
    clean_block, n = validate_mutable_audio_block_with_budget(
        channels, MIN_CHANNELS, MAX_CHANNELS, budget
    )
    validated_masks = _validate_masks(masks, n, cfg.sample_rate_hz)

    staged: list[list[float]] = []
    for ch in clean_block:
        ws = _forward_stft(ch, cfg, budget)
        _apply_masks_to_workspace(ws, cfg.sample_rate_hz, validated_masks, budget)
        staged.append(_inverse_stft_ola(ws, budget))
    write_back_block_inplace(channels, staged)


def apply_spot_heal(
    samples: Sequence[float],
    config: SpectralConfig | None = None,
    heals: Sequence[SpectralSpotHeal] = (),
) -> list[float]:
    """Heal localized coughs/squeaks/clicks in a mono signal via 2D STFT inpainting."""
    return apply_spot_heal_with_budget(samples, config, heals, WorkBudget())


def apply_spot_heal_with_budget(
    samples: Sequence[float],
    config: SpectralConfig | None,
    heals: Sequence[SpectralSpotHeal],
    budget: WorkBudget,
) -> list[float]:
    """Heal localized defects in a mono signal with an explicit ``WorkBudget``."""
    validate_budget_arg(budget)
    cfg = _validate_spectral_config(config)
    clean = validate_mono_samples_with_budget(samples, "samples", budget)
    validated = _validate_heals(heals, len(clean), cfg.sample_rate_hz)

    ws = _forward_stft(clean, cfg, budget)
    _apply_spot_heals_to_workspace(ws, cfg.sample_rate_hz, validated, budget)
    return _inverse_stft_ola(ws, budget)


def apply_spot_heal_block(
    channels: Sequence[Sequence[float]],
    config: SpectralConfig | None = None,
    heals: Sequence[SpectralSpotHeal] = (),
) -> list[list[float]]:
    """Apply 2D spot healing across a multi-channel block (``1..=16`` channels)."""
    return apply_spot_heal_block_with_budget(
        channels, config, heals, WorkBudget()
    )


def apply_spot_heal_block_with_budget(
    channels: Sequence[Sequence[float]],
    config: SpectralConfig | None,
    heals: Sequence[SpectralSpotHeal],
    budget: WorkBudget,
) -> list[list[float]]:
    """Multi-channel ``apply_spot_heal_block`` with an explicit ``WorkBudget``."""
    validate_budget_arg(budget)
    cfg = _validate_spectral_config(config)
    clean_block, n = validate_audio_block_with_budget(
        channels, MIN_CHANNELS, MAX_CHANNELS, budget
    )
    validated = _validate_heals(heals, n, cfg.sample_rate_hz)

    out: list[list[float]] = []
    for ch in clean_block:
        ws = _forward_stft(ch, cfg, budget)
        _apply_spot_heals_to_workspace(ws, cfg.sample_rate_hz, validated, budget)
        out.append(_inverse_stft_ola(ws, budget))
    return out


def spectral_freeze(
    samples: Sequence[float],
    config: SpectralConfig | None = None,
    freeze_frame: int = 0,
    output_frames: int | None = None,
    budget: WorkBudget | None = None,
) -> list[float]:
    """Freeze the STFT spectrum at ``freeze_frame`` for ``output_frames`` samples."""
    b = WorkBudget() if budget is None else validate_budget_arg(budget)
    cfg = _validate_spectral_config(config)
    clean = validate_mono_samples_with_budget(samples, "samples", b)
    n = len(clean)

    ff = validate_int_no_bool("freeze_frame", freeze_frame)
    if ff < 0 or ff >= n:
        raise SpectralEditorError.invalid_parameter(
            "freeze_frame", f"{ff} out of [0, {n - 1}]"
        )
    if output_frames is None:
        out_n = n
    else:
        out_n = validate_int_no_bool("output_frames", output_frames)
        if out_n <= 0:
            raise SpectralEditorError.zero_dimension("output_frames")
        if out_n > MAX_OUTPUT_FRAMES:
            raise SpectralEditorError.limit_exceeded(
                "MAX_OUTPUT_FRAMES", out_n, MAX_OUTPUT_FRAMES
            )

    ws = _forward_stft(clean, cfg, b)
    shift = (ws.nf // 2) - ws.pad
    m0 = int(
        max(
            0.0,
            min(
                float(ws.num_frames - 1),
                round(float(ff - shift) / float(ws.hop)),
            ),
        )
    )
    frame_floats = ws.bins * 2
    row0 = m0 * frame_floats
    mags = [0.0] * ws.bins
    phases = [0.0] * ws.bins
    phase_steps = [0.0] * ws.bins
    for k in range(ws.bins):
        re_v = ws.spec[row0 + 2 * k]
        im_v = ws.spec[row0 + 2 * k + 1]
        mags[k] = math.hypot(re_v, im_v)
        phases[k] = math.atan2(im_v, re_v)
        phase_steps[k] = 2.0 * math.pi * float(k * ws.hop) / float(ws.nf)

    pad = ws.pad
    min_padded = out_n + 2 * pad
    remainder = max(0, min_padded - ws.nf) % ws.hop
    extra_tail = 0 if remainder == 0 else ws.hop - remainder
    out_padded = min_padded + extra_tail
    out_num_frames = 1 + (out_padded - ws.nf) // ws.hop
    b.charge(out_num_frames * ws.bins)

    frozen_spec = [0.0] * (out_num_frames * frame_floats)
    for m in range(out_num_frames):
        row = m * frame_floats
        dm = float(m)
        for k in range(ws.bins):
            if k == 0 or (k == ws.bins - 1 and ws.nf % 2 == 0):
                frozen_spec[row + 2 * k] = ws.spec[row0 + 2 * k]
                frozen_spec[row + 2 * k + 1] = 0.0
            else:
                ang = phases[k] + dm * phase_steps[k]
                frozen_spec[row + 2 * k] = mags[k] * math.cos(ang)
                frozen_spec[row + 2 * k + 1] = mags[k] * math.sin(ang)

    out_ws = _StftWorkspace(
        n=out_n,
        nf=ws.nf,
        hop=ws.hop,
        bins=ws.bins,
        pad=pad,
        padded_len=out_padded,
        num_frames=out_num_frames,
        spec=frozen_spec,
        window=ws.window,
    )
    return _inverse_stft_ola(out_ws, b)


def spectral_morph(
    samples_a: Sequence[float],
    samples_b: Sequence[float],
    config: SpectralConfig | None = None,
    mix: float = 0.5,
    budget: WorkBudget | None = None,
) -> list[float]:
    """Morph two equal-length signals in the STFT magnitude/phasor domain."""
    b = WorkBudget() if budget is None else validate_budget_arg(budget)
    cfg = _validate_spectral_config(config)
    alpha = validate_finite_range("mix", mix, 0.0, 1.0)
    clean_a = validate_mono_samples_with_budget(samples_a, "samples_a", b)
    clean_b = validate_mono_samples_with_budget(samples_b, "samples_b", b)
    if len(clean_a) != len(clean_b):
        raise SpectralEditorError.shape_mismatch(
            f"samples_a length {len(clean_a)} != samples_b length {len(clean_b)}"
        )

    ws_a = _forward_stft(clean_a, cfg, b)
    ws_b = _forward_stft(clean_b, cfg, b)
    total_cells = ws_a.num_frames * ws_a.bins
    b.charge(total_cells)
    frame_floats = ws_a.bins * 2
    one_minus = 1.0 - alpha

    for m in range(ws_a.num_frames):
        row = m * frame_floats
        for k in range(ws_a.bins):
            idx_re = row + 2 * k
            idx_im = idx_re + 1
            ra, ia = ws_a.spec[idx_re], ws_a.spec[idx_im]
            rb, ib = ws_b.spec[idx_re], ws_b.spec[idx_im]
            ma = math.hypot(ra, ia)
            mb = math.hypot(rb, ib)
            mag = one_minus * ma + alpha * mb
            if ma > 1.0e-12 and mb > 1.0e-12:
                ua_re, ua_im = ra / ma, ia / ma
                ub_re, ub_im = rb / mb, ib / mb
                mix_re = one_minus * ua_re + alpha * ub_re
                mix_im = one_minus * ua_im + alpha * ub_im
                mix_norm = math.hypot(mix_re, mix_im)
                if mix_norm > 1.0e-12:
                    ws_a.spec[idx_re] = mag * (mix_re / mix_norm)
                    ws_a.spec[idx_im] = mag * (mix_im / mix_norm)
                else:
                    ws_a.spec[idx_re] = mag * (ua_re if alpha < 0.5 else ub_re)
                    ws_a.spec[idx_im] = mag * (ua_im if alpha < 0.5 else ub_im)
            elif ma > 1.0e-12:
                ws_a.spec[idx_re] = mag * (ra / ma)
                ws_a.spec[idx_im] = mag * (ia / ma)
            elif mb > 1.0e-12:
                ws_a.spec[idx_re] = mag * (rb / mb)
                ws_a.spec[idx_im] = mag * (ib / mb)
            else:
                ws_a.spec[idx_re] = 0.0
                ws_a.spec[idx_im] = 0.0

    return _inverse_stft_ola(ws_a, b)


def _median_odd(values: list[float]) -> float:
    ordered = sorted(values)
    return ordered[len(ordered) // 2]


def hpss(
    samples: Sequence[float],
    config: SpectralConfig | None = None,
    kernel_time: int = 17,
    kernel_freq: int = 17,
    margin: float = 1.0,
    budget: WorkBudget | None = None,
) -> tuple[list[float], list[float]]:
    """Harmonic-Percussive Source Separation via 2D median filtering + Wiener masks."""
    b = WorkBudget() if budget is None else validate_budget_arg(budget)
    cfg = _validate_spectral_config(config)
    kt = validate_int_no_bool("kernel_time", kernel_time)
    kf = validate_int_no_bool("kernel_freq", kernel_freq)
    for name, k_val in (("kernel_time", kt), ("kernel_freq", kf)):
        if k_val <= 0:
            raise SpectralEditorError.zero_dimension(name)
        if k_val > MAX_HPSS_KERNEL:
            raise SpectralEditorError.limit_exceeded(
                "MAX_HPSS_KERNEL", k_val, MAX_HPSS_KERNEL
            )
        if k_val % 2 == 0:
            raise SpectralEditorError.invalid_parameter(
                name, f"{name} ({k_val}) must be odd"
            )
    marg = validate_finite_range("margin", margin, 1.0, 10.0)
    clean = validate_mono_samples_with_budget(samples, "samples", b)

    ws_h = _forward_stft(clean, cfg, b)
    nf_frames = ws_h.num_frames
    bins = ws_h.bins
    frame_floats = bins * 2
    total_cells = nf_frames * bins
    b.charge(total_cells * (kt + kf + 1))

    mags = [[0.0] * bins for _ in range(nf_frames)]
    for m in range(nf_frames):
        row = m * frame_floats
        for k in range(bins):
            mags[m][k] = math.hypot(ws_h.spec[row + 2 * k], ws_h.spec[row + 2 * k + 1])

    rt = kt // 2
    rf = kf // 2
    harm_spec = [0.0] * len(ws_h.spec)
    perc_spec = [0.0] * len(ws_h.spec)
    eps = 1.0e-24

    for m in range(nf_frames):
        m_lo = max(0, m - rt)
        m_hi = min(nf_frames, m + rt + 1)
        row = m * frame_floats
        for k in range(bins):
            k_lo = max(0, k - rf)
            k_hi = min(bins, k + rf + 1)
            h_med = _median_odd([mags[mm][k] for mm in range(m_lo, m_hi)])
            p_med = _median_odd([mags[m][kk] for kk in range(k_lo, k_hi)])
            h2 = h_med * h_med
            p2 = p_med * p_med
            mh2 = (marg * h_med) * (marg * h_med)
            mp2 = (marg * p_med) * (marg * p_med)
            w_h = h2 / (h2 + mp2 + eps)
            w_p = p2 / (mh2 + p2 + eps)
            re_v = ws_h.spec[row + 2 * k]
            im_v = ws_h.spec[row + 2 * k + 1]
            harm_spec[row + 2 * k] = re_v * w_h
            harm_spec[row + 2 * k + 1] = im_v * w_h
            perc_spec[row + 2 * k] = re_v * w_p
            perc_spec[row + 2 * k + 1] = im_v * w_p

    ws_h.spec = harm_spec
    ws_p = _StftWorkspace(
        n=ws_h.n,
        nf=ws_h.nf,
        hop=ws_h.hop,
        bins=ws_h.bins,
        pad=ws_h.pad,
        padded_len=ws_h.padded_len,
        num_frames=ws_h.num_frames,
        spec=perc_spec,
        window=ws_h.window,
    )
    return _inverse_stft_ola(ws_h, b), _inverse_stft_ola(ws_p, b)
