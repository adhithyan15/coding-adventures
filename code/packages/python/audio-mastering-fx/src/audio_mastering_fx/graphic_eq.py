"""31-Band ISO 1/3-Octave Graphic EQ, Match EQ, Parametric EQ, and Linear-Phase EQ
(``AUD05``).

- ``GraphicEq``: Standard 31 ISO R 266 / ANSI S1.11 1/3-octave centers
  (``20.0 Hz .. 20,000.0 Hz``), safely disabling bands above ``0.45 * sr``,
  with Jury/pole-checked (``|p| < 1.0``) DFII-T RBJ peaking biquads in
  ``[-18.0, +18.0] dB``.
- ``MatchEq``: Computes symmetric Hann-windowed ``rfft_scalar`` 31-band
  spectral profiles with Parseval window-energy normalization, smooths
  ``(reference - source)`` with a triangular kernel, clamps to
  ``[-18.0, +18.0] dB``, and applies the fitted curve via ``GraphicEq``.
- ``ParametricEq``: 8-band parametric equalizer supporting both ZDF
  State-Variable (TPT SVF) and DFII-T Biquad topologies with Jury pole
  verification (``|p| < 1.0``).
- ``LinearPhaseEq``: Zero-phase FFT overlap-save FIR equalizer derived from
  interpolated magnitude curves via ``irfft_scalar``.
"""

from __future__ import annotations

import math
from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass
from enum import StrEnum

from audio_mastering_fx._fft import irfft_scalar, rfft_scalar
from audio_mastering_fx.error import (
    MAX_WORK_BUDGET,
    MIN_GAIN_DB,
    NYQUIST_GUARD_RATIO,
    BiquadCoeffs,
    BiquadState,
    MasteringError,
    WorkBudget,
    begin_block_budget,
    canonicalize_sample,
    flush_denormal_unchecked,
    validate_channels,
    validate_finite,
    validate_int_no_bool,
    validate_mutable_block_samples,
    validate_mutable_block_shape,
    validate_positive_nonzero,
    validate_range,
    validate_readonly_block_samples,
    validate_readonly_block_shape,
    validate_sample_rate,
    verify_biquad_poles,
    write_back_block_inplace,
)

NUM_GRAPHIC_BANDS: int = 31
MIN_GRAPHIC_GAIN_DB: float = -18.0
MAX_GRAPHIC_GAIN_DB: float = 18.0
DEFAULT_GRAPHIC_Q: float = 4.318_472_538_105_241
MIN_GRAPHIC_Q: float = 0.1
MAX_GRAPHIC_Q: float = 20.0
MATCH_EQ_FFT_SIZE: int = 8_192

MAX_PARAMETRIC_BANDS: int = 8
MIN_PARAMETRIC_Q: float = 1.0e-4
MAX_PARAMETRIC_Q: float = 1_000.0
MIN_PARAMETRIC_GAIN_DB: float = -36.0
MAX_PARAMETRIC_GAIN_DB: float = 36.0
PARAMETRIC_NYQUIST_RATIO: float = 0.495

ISO_31_BAND_CENTERS_HZ: tuple[float, ...] = (
    20.0,
    25.0,
    31.5,
    40.0,
    50.0,
    63.0,
    80.0,
    100.0,
    125.0,
    160.0,
    200.0,
    250.0,
    315.0,
    400.0,
    500.0,
    630.0,
    800.0,
    1_000.0,
    1_250.0,
    1_600.0,
    2_000.0,
    2_500.0,
    3_150.0,
    4_000.0,
    5_000.0,
    6_300.0,
    8_000.0,
    10_000.0,
    12_500.0,
    16_000.0,
    20_000.0,
)


def _design_peaking_biquad(
    fs: float, freq_hz: float, q: float, gain_db: float
) -> BiquadCoeffs:
    w0 = (2.0 * math.pi * freq_hz) / fs
    cos_w0 = math.cos(w0)
    sin_w0 = math.sin(w0)
    alpha = sin_w0 / (2.0 * q)
    amp = math.pow(10.0, gain_db / 40.0)
    if not math.isfinite(alpha) or not math.isfinite(amp) or amp <= 0.0:
        raise MasteringError.unstable_filter(
            "non-finite peaking biquad parameters"
        )
    b0 = 1.0 + alpha * amp
    b1 = -2.0 * cos_w0
    b2 = 1.0 - alpha * amp
    a0 = 1.0 + alpha / amp
    a1 = -2.0 * cos_w0
    a2 = 1.0 - alpha / amp
    if not math.isfinite(a0) or a0 == 0.0:
        raise MasteringError.zero_division("a0")
    inv_a0 = 1.0 / a0
    b0n = b0 * inv_a0
    b1n = b1 * inv_a0
    b2n = b2 * inv_a0
    a1n = a1 * inv_a0
    a2n = a2 * inv_a0
    if not (math.isfinite(b0n) and math.isfinite(b1n) and math.isfinite(b2n)):
        raise MasteringError.unstable_filter(
            "non-finite peaking biquad numerator"
        )
    max_pole_radius = verify_biquad_poles(a1n, a2n)
    return BiquadCoeffs(
        b0=b0n,
        b1=b1n,
        b2=b2n,
        a1=a1n,
        a2=a2n,
        max_pole_radius=max_pole_radius,
    )


class _GraphicBandSlot:
    __slots__ = ("center_hz", "gain_db", "in_nyquist", "coeffs", "states")

    def __init__(
        self,
        center_hz: float,
        gain_db: float,
        in_nyquist: bool,
        coeffs: BiquadCoeffs | None,
        states: list[BiquadState],
    ) -> None:
        self.center_hz = center_hz
        self.gain_db = gain_db
        self.in_nyquist = in_nyquist
        self.coeffs = coeffs
        self.states = states

    def clone(self) -> _GraphicBandSlot:
        return _GraphicBandSlot(
            self.center_hz,
            self.gain_db,
            self.in_nyquist,
            self.coeffs,
            [st.clone() for st in self.states],
        )

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, _GraphicBandSlot):
            return NotImplemented
        return (
            self.center_hz == other.center_hz
            and self.gain_db == other.gain_db
            and self.in_nyquist == other.in_nyquist
            and self.coeffs == other.coeffs
            and self.states == other.states
        )


class GraphicEq:
    """31-Band ISO 1/3-Octave DFII-T Graphic Equalizer (``AUD05``)."""

    __slots__ = ("_sample_rate_hz", "_channels", "_q", "_bands")

    def __init__(
        self,
        sample_rate_hz: float,
        channels: int,
        gains_db: Sequence[float] | None = None,
        q: float = DEFAULT_GRAPHIC_Q,
    ) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channels(channels)
        valid_q = validate_positive_nonzero("q", q, MIN_GRAPHIC_Q, MAX_GRAPHIC_Q)
        if gains_db is None:
            raw_gains: Sequence[float] = (0.0,) * NUM_GRAPHIC_BANDS
        else:
            if isinstance(
                gains_db, (str, bytes, bytearray, memoryview)
            ) or not isinstance(gains_db, Sequence):
                raise MasteringError.shape_mismatch(
                    "gains_db must be a 31-element sequence"
                )
            if len(gains_db) != NUM_GRAPHIC_BANDS:
                raise MasteringError.shape_mismatch(
                    f"expected {NUM_GRAPHIC_BANDS} gains, got {len(gains_db)}"
                )
            raw_gains = gains_db

        nyquist_limit = NYQUIST_GUARD_RATIO * sr
        bands: list[_GraphicBandSlot] = []
        for center_hz, raw_gain in zip(
            ISO_31_BAND_CENTERS_HZ, raw_gains, strict=True
        ):
            gain_db = validate_range(
                "gain_db", raw_gain, MIN_GRAPHIC_GAIN_DB, MAX_GRAPHIC_GAIN_DB
            )
            in_nyquist = center_hz <= nyquist_limit
            coeffs = (
                _design_peaking_biquad(sr, center_hz, valid_q, gain_db)
                if in_nyquist
                else None
            )
            bands.append(
                _GraphicBandSlot(
                    center_hz=center_hz,
                    gain_db=gain_db,
                    in_nyquist=in_nyquist,
                    coeffs=coeffs,
                    states=[BiquadState() for _ in range(ch)],
                )
            )

        self._sample_rate_hz: float = sr
        self._channels: int = ch
        self._q: float = valid_q
        self._bands: list[_GraphicBandSlot] = bands

    @classmethod
    def with_gains_and_q(
        cls,
        sample_rate_hz: float,
        channels: int,
        gains_db: Sequence[float],
        q: float,
    ) -> GraphicEq:
        """Construct a 31-band ISO Graphic EQ with explicit gains and Q."""
        return cls(sample_rate_hz, channels, gains_db=gains_db, q=q)

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._sample_rate_hz

    def channels(self) -> int:
        """Configured channel count."""
        return self._channels

    def q(self) -> float:
        """Configured peaking Q factor."""
        return self._q

    def clone(self) -> GraphicEq:
        """Return an independent deep copy of this equalizer."""
        copy = GraphicEq(self._sample_rate_hz, self._channels, q=self._q)
        copy._bands = [slot.clone() for slot in self._bands]
        return copy

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, GraphicEq):
            return NotImplemented
        return (
            self._sample_rate_hz == other._sample_rate_hz
            and self._channels == other._channels
            and self._q == other._q
            and self._bands == other._bands
        )

    def is_band_in_nyquist(self, index: int) -> bool | None:
        """Return whether band ``index`` is active below ``0.45 * sr``."""
        idx = validate_int_no_bool("index", index)
        if idx < 0 or idx >= NUM_GRAPHIC_BANDS:
            return None
        return self._bands[idx].in_nyquist

    def band_max_pole_radius(self, index: int) -> float | None:
        """Return the maximum discrete pole radius ``< 1.0`` for band ``index``."""
        idx = validate_int_no_bool("index", index)
        if idx < 0 or idx >= NUM_GRAPHIC_BANDS:
            return None
        c = self._bands[idx].coeffs
        return None if c is None else c.max_pole_radius

    def gains_db(self) -> list[float]:
        """Current gain array in decibels across all 31 bands."""
        return [slot.gain_db for slot in self._bands]

    def set_band_gain_db(self, index: int, gain_db: float) -> None:
        """Atomically update a single band's gain in ``[-18.0, +18.0] dB``."""
        idx = validate_int_no_bool("band_index", index)
        if idx < 0 or idx >= NUM_GRAPHIC_BANDS:
            raise MasteringError.out_of_range(
                "band_index", f"band index {idx} out of [0, {NUM_GRAPHIC_BANDS})"
            )
        g = validate_range(
            "gain_db", gain_db, MIN_GRAPHIC_GAIN_DB, MAX_GRAPHIC_GAIN_DB
        )
        slot = self._bands[idx]
        coeffs = (
            _design_peaking_biquad(
                self._sample_rate_hz, slot.center_hz, self._q, g
            )
            if slot.in_nyquist
            else None
        )
        slot.gain_db = g
        slot.coeffs = coeffs

    def set_gains_db(self, gains_db: Sequence[float]) -> None:
        """Atomically replace all 31 band gains (``[-18.0, +18.0] dB``)."""
        if isinstance(
            gains_db, (str, bytes, bytearray, memoryview)
        ) or not isinstance(gains_db, Sequence):
            raise MasteringError.shape_mismatch(
                "gains_db must be a 31-element sequence"
            )
        if len(gains_db) != NUM_GRAPHIC_BANDS:
            raise MasteringError.shape_mismatch(
                f"expected {NUM_GRAPHIC_BANDS} gains, got {len(gains_db)}"
            )
        clean_gains: list[float] = []
        next_coeffs: list[BiquadCoeffs | None] = []
        for i in range(NUM_GRAPHIC_BANDS):
            g = validate_range(
                "gain_db", gains_db[i], MIN_GRAPHIC_GAIN_DB, MAX_GRAPHIC_GAIN_DB
            )
            clean_gains.append(g)
            slot = self._bands[i]
            if slot.in_nyquist:
                next_coeffs.append(
                    _design_peaking_biquad(
                        self._sample_rate_hz, slot.center_hz, self._q, g
                    )
                )
            else:
                next_coeffs.append(None)
        for i in range(NUM_GRAPHIC_BANDS):
            self._bands[i].gain_db = clean_gains[i]
            self._bands[i].coeffs = next_coeffs[i]

    def reset(self) -> None:
        """Reset all biquad filter delay states without changing gains."""
        for slot in self._bands:
            for st in slot.states:
                st.reset()

    def process_block(
        self, channels: Sequence[MutableSequence[float]]
    ) -> None:
        """Process planar audio slices in-place with default ``WorkBudget``."""
        budget = WorkBudget.default_max()
        self.process_block_with_budget(channels, budget)

    def process_block_with_budget(
        self,
        channels: Sequence[MutableSequence[float]],
        budget: WorkBudget,
    ) -> None:
        """Process planar audio slices in-place against a shared ``WorkBudget``."""
        if not isinstance(budget, WorkBudget):
            raise MasteringError.out_of_range("budget", "must be a WorkBudget")
        frames = validate_mutable_block_shape(self._channels, channels)
        upfront = self._channels * frames
        inner_est = upfront * NUM_GRAPHIC_BANDS
        total_est = upfront + inner_est
        if total_est > budget.remaining() or total_est > MAX_WORK_BUDGET:
            budget.fail_exhausted(total_est)
        begin_block_budget(self._channels, frames, inner_est)
        budget.charge(upfront)
        validate_mutable_block_samples(channels)

        trial = self.clone()
        staged_out = [
            [flush_denormal_unchecked(float(s)) for s in ch] for ch in channels
        ]
        for ch_idx, ch_buf in enumerate(staged_out):
            for frame_idx in range(frames):
                x = ch_buf[frame_idx]
                for slot in trial._bands:
                    budget.charge(1)
                    if not slot.in_nyquist or slot.gain_db == 0.0:
                        continue
                    if slot.coeffs is not None:
                        x = slot.states[ch_idx].process(slot.coeffs, x)
                ch_buf[frame_idx] = canonicalize_sample(x)

        write_back_block_inplace(channels, staged_out)
        self._bands = trial._bands


@dataclass(frozen=True, slots=True)
class SpectralProfile:
    """31-band ISO 1/3-octave spectral profile in dB."""

    band_db: tuple[float, ...] = (MIN_GAIN_DB,) * NUM_GRAPHIC_BANDS

    def __post_init__(self) -> None:
        if isinstance(
            self.band_db, (str, bytes, bytearray, memoryview)
        ) or not isinstance(self.band_db, Sequence):
            raise MasteringError.shape_mismatch(
                f"band_db must be a {NUM_GRAPHIC_BANDS}-element sequence"
            )
        if len(self.band_db) != NUM_GRAPHIC_BANDS:
            raise MasteringError.shape_mismatch(
                f"band_db length must be {NUM_GRAPHIC_BANDS}, "
                f"got {len(self.band_db)}"
            )
        clean = tuple(validate_finite("band_db", v) for v in self.band_db)
        object.__setattr__(self, "band_db", clean)


class MatchEq:
    """Spectral Match Equalizer built over ``GraphicEq`` and ``rfft_scalar``."""

    __slots__ = ("_eq", "_matched_curve_db")

    def __init__(self, sample_rate_hz: float, channels: int) -> None:
        self._eq: GraphicEq = GraphicEq(sample_rate_hz, channels)
        self._matched_curve_db: list[float] = [0.0] * NUM_GRAPHIC_BANDS

    def graphic_eq(self) -> GraphicEq:
        """Return the underlying 31-band ``GraphicEq``."""
        return self._eq

    def matched_curve_db(self) -> list[float]:
        """Fitted EQ curve in dB (``[-18.0, +18.0]`` per band)."""
        return list(self._matched_curve_db)

    def clone(self) -> MatchEq:
        """Return an independent deep copy of this ``MatchEq``."""
        copy = MatchEq(self._eq.sample_rate_hz(), self._eq.channels())
        copy._eq = self._eq.clone()
        copy._matched_curve_db = list(self._matched_curve_db)
        return copy

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, MatchEq):
            return NotImplemented
        return (
            self._eq == other._eq
            and self._matched_curve_db == other._matched_curve_db
        )

    @staticmethod
    def measure_profile(
        sample_rate_hz: float, channels: Sequence[Sequence[float]]
    ) -> SpectralProfile:
        """Measure a 31-band ISO 1/3-octave ``SpectralProfile``."""
        budget = WorkBudget.default_max()
        return MatchEq.measure_profile_with_budget(
            sample_rate_hz, channels, budget
        )

    @staticmethod
    def measure_profile_with_budget(
        sample_rate_hz: float,
        channels: Sequence[Sequence[float]],
        budget: WorkBudget,
    ) -> SpectralProfile:
        """Measure a 31-band ``SpectralProfile`` against an explicit ``WorkBudget``."""
        if not isinstance(budget, WorkBudget):
            raise MasteringError.out_of_range("budget", "must be a WorkBudget")
        sr = validate_sample_rate(sample_rate_hz)
        ch_count, frames = validate_readonly_block_shape(None, None, channels)
        if frames == 0:
            return SpectralProfile()

        fft_size = MATCH_EQ_FFT_SIZE
        hop = fft_size // 2
        half_bins = fft_size // 2 + 1
        bin_hz = sr / float(fft_size)
        fft_work_per_block = fft_size * (fft_size.bit_length() - 1)

        upfront = ch_count * frames
        inner_est = 0
        sim_start = 0
        while True:
            avail = min(frames - sim_start, fft_size)
            inner_est += avail * ch_count + fft_work_per_block + NUM_GRAPHIC_BANDS
            if sim_start + fft_size >= frames:
                break
            sim_start += hop

        total_est = upfront + inner_est
        if total_est > budget.remaining() or total_est > MAX_WORK_BUDGET:
            budget.fail_exhausted(total_est)
        begin_block_budget(ch_count, frames, inner_est)
        budget.charge(upfront)
        validate_readonly_block_samples(channels)

        band_factor = math.pow(2.0, 1.0 / 6.0)
        band_power = [0.0] * NUM_GRAPHIC_BANDS
        total_blocks = 0
        fft_in = [0.0] * fft_size
        start = 0

        while True:
            for idx in range(fft_size):
                fft_in[idx] = 0.0
            avail = min(frames - start, fft_size)
            budget.charge(avail * ch_count + fft_work_per_block)

            win_energy = 0.0
            for i in range(avail):
                w_i = (
                    0.5 * (1.0 - math.cos(2.0 * math.pi * float(i) / float(avail)))
                    if avail > 1
                    else 1.0
                )
                win_energy += w_i * w_i
                mono = 0.0
                for ch_slice in channels:
                    mono += flush_denormal_unchecked(float(ch_slice[start + i]))
                mono /= float(ch_count)
                fft_in[i] = mono * w_i

            if not math.isfinite(win_energy) or win_energy <= 0.0:
                raise MasteringError.non_finite_output()
            block_norm = float(fft_size) * win_energy
            spectrum = rfft_scalar(fft_in, None)

            for b_idx, fc in enumerate(ISO_31_BAND_CENTERS_HZ):
                budget.charge(1)
                if fc > NYQUIST_GUARD_RATIO * sr:
                    continue
                lo_hz = fc / band_factor
                hi_hz = fc * band_factor
                k_lo = max(1, min(half_bins - 1, math.ceil(lo_hz / bin_hz)))
                k_hi = max(1, min(half_bins - 1, math.floor(hi_hz / bin_hz)))
                if k_lo <= k_hi:
                    idx_start, idx_end = k_lo, k_hi
                else:
                    nearest = max(
                        1, min(half_bins - 1, round(fc / bin_hz))
                    )
                    idx_start, idx_end = nearest, nearest
                sum_sq = 0.0
                count = float(idx_end - idx_start + 1)
                for k in range(idx_start, idx_end + 1):
                    re_v = spectrum[2 * k]
                    im_v = spectrum[2 * k + 1]
                    sum_sq += re_v * re_v + im_v * im_v
                band_power[b_idx] += (sum_sq / count) / block_norm

            total_blocks += 1
            if start + fft_size >= frames:
                break
            start += hop

        band_db = [MIN_GAIN_DB] * NUM_GRAPHIC_BANDS
        denom = float(max(1, total_blocks))
        for i, p in enumerate(band_power):
            mean_p = p / denom
            if mean_p > 0.0 and math.isfinite(mean_p):
                db = max(MIN_GAIN_DB, 10.0 * math.log10(mean_p))
                band_db[i] = flush_denormal_unchecked(db)

        return SpectralProfile(tuple(band_db))

    @staticmethod
    def compute_match_curve(
        source: SpectralProfile,
        reference: SpectralProfile,
        smoothing_bands: int,
        amount: float,
    ) -> list[float]:
        """Compute a smoothed ``[-18.0, +18.0] dB`` match curve."""
        if not isinstance(source, SpectralProfile) or not isinstance(
            reference, SpectralProfile
        ):
            raise MasteringError.out_of_range(
                "profile", "source and reference must be SpectralProfile"
            )
        if len(source.band_db) != NUM_GRAPHIC_BANDS:
            raise MasteringError.shape_mismatch(
                f"source.band_db length must be {NUM_GRAPHIC_BANDS}"
            )
        if len(reference.band_db) != NUM_GRAPHIC_BANDS:
            raise MasteringError.shape_mismatch(
                f"reference.band_db length must be {NUM_GRAPHIC_BANDS}"
            )
        sb = validate_int_no_bool("smoothing_bands", smoothing_bands)
        if sb < 0 or sb > NUM_GRAPHIC_BANDS:
            raise MasteringError.out_of_range(
                "smoothing_bands",
                f"smoothing_bands {sb} must be in [0, {NUM_GRAPHIC_BANDS}]",
            )
        amt = validate_range("amount", amount, 0.0, 1.0)

        raw_diff = [0.0] * NUM_GRAPHIC_BANDS
        for i in range(NUM_GRAPHIC_BANDS):
            s = validate_finite("source.band_db", source.band_db[i])
            r = validate_finite("reference.band_db", reference.band_db[i])
            raw_diff[i] = r - s

        curve = [0.0] * NUM_GRAPHIC_BANDS
        for i in range(NUM_GRAPHIC_BANDS):
            lo = max(0, i - sb)
            hi = min(NUM_GRAPHIC_BANDS - 1, i + sb)
            weighted_sum = 0.0
            weight_total = 0.0
            for j in range(lo, hi + 1):
                w = float((sb + 1) - abs(i - j))
                weighted_sum += w * raw_diff[j]
                weight_total += w
            smoothed = (weighted_sum / weight_total) * amt
            if not math.isfinite(smoothed):
                raise MasteringError.non_finite_output()
            clamped = max(
                MIN_GRAPHIC_GAIN_DB, min(MAX_GRAPHIC_GAIN_DB, smoothed)
            )
            curve[i] = flush_denormal_unchecked(clamped)
        return curve

    def fit_profiles(
        self,
        source: SpectralProfile,
        reference: SpectralProfile,
        smoothing_bands: int,
        amount: float,
    ) -> list[float]:
        """Fit ``MatchEq`` from two 31-band profiles atomically."""
        curve = MatchEq.compute_match_curve(
            source, reference, smoothing_bands, amount
        )
        self._eq.set_gains_db(curve)
        self._matched_curve_db = list(curve)
        return list(curve)

    def fit_audio(
        self,
        source_audio: Sequence[Sequence[float]],
        reference_audio: Sequence[Sequence[float]],
        smoothing_bands: int,
        amount: float,
    ) -> list[float]:
        """Measure ``source_audio`` and ``reference_audio`` and fit atomically."""
        budget = WorkBudget.default_max()
        return self.fit_audio_with_budget(
            source_audio, reference_audio, smoothing_bands, amount, budget
        )

    def fit_audio_with_budget(
        self,
        source_audio: Sequence[Sequence[float]],
        reference_audio: Sequence[Sequence[float]],
        smoothing_bands: int,
        amount: float,
        budget: WorkBudget,
    ) -> list[float]:
        """Measure and fit audio profiles against a shared ``WorkBudget``."""
        sr = self._eq.sample_rate_hz()
        src_prof = MatchEq.measure_profile_with_budget(sr, source_audio, budget)
        ref_prof = MatchEq.measure_profile_with_budget(sr, reference_audio, budget)
        return self.fit_profiles(src_prof, ref_prof, smoothing_bands, amount)

    def reset(self) -> None:
        """Reset internal EQ filter memory while keeping the matched curve."""
        self._eq.reset()

    def process_block(
        self, channels: Sequence[MutableSequence[float]]
    ) -> None:
        """Process planar audio slices in-place through the fitted EQ."""
        self._eq.process_block(channels)

    def process_block_with_budget(
        self,
        channels: Sequence[MutableSequence[float]],
        budget: WorkBudget,
    ) -> None:
        """Process planar audio slices in-place against a ``WorkBudget``."""
        self._eq.process_block_with_budget(channels, budget)


# ---- Parametric EQ (ZDF SVF & DFII-T Biquad) --------------------------------


class EqBandType(StrEnum):
    """Filter response shape for ``EqBand``."""

    HPF = "hpf"
    LPF = "lpf"
    BANDPASS = "bandpass"
    NOTCH = "notch"
    PEAKING = "peaking"
    LOW_SHELF = "low_shelf"
    HIGH_SHELF = "high_shelf"


class EqTopology(StrEnum):
    """Discrete filter realization topology."""

    ZDF_SVF = "zdf_svf"
    BIQUAD_DF2T = "biquad_df2t"


@dataclass(frozen=True, slots=True)
class EqBand:
    """Configuration for one band of ``ParametricEq``."""

    enabled: bool = True
    band_type: EqBandType = EqBandType.PEAKING
    topology: EqTopology = EqTopology.ZDF_SVF
    freq_hz: float = 1_000.0
    q: float = 1.0 / math.sqrt(2.0)
    gain_db: float = 0.0


@dataclass(frozen=True, slots=True)
class _SvfCoeffs:
    a1: float
    a2: float
    a3: float
    m0: float
    m1: float
    m2: float
    max_pole_radius: float


class _SvfState:
    __slots__ = ("ic1eq", "ic2eq")

    def __init__(self) -> None:
        self.ic1eq: float = 0.0
        self.ic2eq: float = 0.0

    def reset(self) -> None:
        self.ic1eq = 0.0
        self.ic2eq = 0.0

    def clone(self) -> _SvfState:
        st = _SvfState()
        st.ic1eq = self.ic1eq
        st.ic2eq = self.ic2eq
        return st

    def process(self, c: _SvfCoeffs, v0: float) -> float:
        v3 = v0 - self.ic2eq
        v1 = c.a1 * self.ic1eq + c.a2 * v3
        v2 = self.ic2eq + c.a2 * self.ic1eq + c.a3 * v3
        next_ic1 = 2.0 * v1 - self.ic1eq
        next_ic2 = 2.0 * v2 - self.ic2eq
        out = c.m0 * v0 + c.m1 * v1 + c.m2 * v2
        if not (
            math.isfinite(out)
            and math.isfinite(next_ic1)
            and math.isfinite(next_ic2)
        ):
            raise MasteringError.non_finite_output()
        self.ic1eq = flush_denormal_unchecked(next_ic1)
        self.ic2eq = flush_denormal_unchecked(next_ic2)
        return flush_denormal_unchecked(out)


def _design_parametric_biquad(
    fs: float, band: EqBand
) -> BiquadCoeffs:
    w0 = (2.0 * math.pi * band.freq_hz) / fs
    cos_w0 = math.cos(w0)
    sin_w0 = math.sin(w0)
    alpha = sin_w0 / (2.0 * band.q)
    amp = math.pow(10.0, band.gain_db / 40.0)
    if not (math.isfinite(alpha) and math.isfinite(amp) and amp > 0.0):
        raise MasteringError.unstable_filter("non-finite biquad parameters")

    bt = band.band_type
    if bt == EqBandType.HPF:
        b0, b1, b2 = (1.0 + cos_w0) * 0.5, -(1.0 + cos_w0), (1.0 + cos_w0) * 0.5
        a0, a1, a2 = 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha
    elif bt == EqBandType.LPF:
        b0, b1, b2 = (1.0 - cos_w0) * 0.5, 1.0 - cos_w0, (1.0 - cos_w0) * 0.5
        a0, a1, a2 = 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha
    elif bt == EqBandType.BANDPASS:
        b0, b1, b2 = alpha, 0.0, -alpha
        a0, a1, a2 = 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha
    elif bt == EqBandType.NOTCH:
        b0, b1, b2 = 1.0, -2.0 * cos_w0, 1.0
        a0, a1, a2 = 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha
    elif bt == EqBandType.PEAKING:
        return _design_peaking_biquad(fs, band.freq_hz, band.q, band.gain_db)
    elif bt == EqBandType.LOW_SHELF:
        s_term = 2.0 * math.sqrt(amp) * alpha
        b0 = amp * ((amp + 1.0) - (amp - 1.0) * cos_w0 + s_term)
        b1 = 2.0 * amp * ((amp - 1.0) - (amp + 1.0) * cos_w0)
        b2 = amp * ((amp + 1.0) - (amp - 1.0) * cos_w0 - s_term)
        a0 = (amp + 1.0) + (amp - 1.0) * cos_w0 + s_term
        a1 = -2.0 * ((amp - 1.0) + (amp + 1.0) * cos_w0)
        a2 = (amp + 1.0) + (amp - 1.0) * cos_w0 - s_term
    else:  # HIGH_SHELF
        s_term = 2.0 * math.sqrt(amp) * alpha
        b0 = amp * ((amp + 1.0) + (amp - 1.0) * cos_w0 + s_term)
        b1 = -2.0 * amp * ((amp - 1.0) + (amp + 1.0) * cos_w0)
        b2 = amp * ((amp + 1.0) + (amp - 1.0) * cos_w0 - s_term)
        a0 = (amp + 1.0) - (amp - 1.0) * cos_w0 + s_term
        a1 = 2.0 * ((amp - 1.0) - (amp + 1.0) * cos_w0)
        a2 = (amp + 1.0) - (amp - 1.0) * cos_w0 - s_term

    if not math.isfinite(a0) or a0 == 0.0:
        raise MasteringError.zero_division("a0")
    inv_a0 = 1.0 / a0
    b0n, b1n, b2n = b0 * inv_a0, b1 * inv_a0, b2 * inv_a0
    a1n, a2n = a1 * inv_a0, a2 * inv_a0
    if not (math.isfinite(b0n) and math.isfinite(b1n) and math.isfinite(b2n)):
        raise MasteringError.unstable_filter("non-finite biquad numerator")
    max_pole_radius = verify_biquad_poles(a1n, a2n)
    return BiquadCoeffs(b0n, b1n, b2n, a1n, a2n, max_pole_radius)


def _design_svf(fs: float, band: EqBand) -> _SvfCoeffs:
    g0 = math.tan(math.pi * band.freq_hz / fs)
    if not math.isfinite(g0) or g0 <= 0.0:
        raise MasteringError.unstable_filter("non-positive SVF pre-warp")
    amp = math.pow(10.0, band.gain_db / 40.0)
    k = 1.0 / band.q
    bt = band.band_type
    if bt == EqBandType.PEAKING:
        g = g0
        k_eff = k / amp
        m0, m1, m2 = 1.0, k_eff * (amp * amp - 1.0), 0.0
    elif bt == EqBandType.LOW_SHELF:
        g = g0 / math.sqrt(amp)
        k_eff = k
        m0, m1, m2 = 1.0, k * (amp - 1.0), (amp * amp - 1.0)
    elif bt == EqBandType.HIGH_SHELF:
        g = g0 * math.sqrt(amp)
        k_eff = k
        m0 = amp * amp
        m1 = k * (1.0 - amp) * amp
        m2 = 1.0 - amp * amp
    elif bt == EqBandType.LPF:
        g, k_eff, m0, m1, m2 = g0, k, 0.0, 0.0, 1.0
    elif bt == EqBandType.HPF:
        g, k_eff, m0, m1, m2 = g0, k, 1.0, -k, -1.0
    elif bt == EqBandType.BANDPASS:
        g, k_eff, m0, m1, m2 = g0, k, 0.0, k, 0.0
    else:  # NOTCH
        g, k_eff, m0, m1, m2 = g0, k, 1.0, -k, 0.0

    denom = 1.0 + g * (g + k_eff)
    if not math.isfinite(denom) or denom == 0.0:
        raise MasteringError.zero_division("svf_denom")
    a1 = 1.0 / denom
    a2 = g * a1
    a3 = g * a2
    # Equivalent discrete denominator 1 + d1*z^-1 + d2*z^-2
    g2 = g * g
    d0 = 1.0 + k_eff * g + g2
    d1 = 2.0 * (g2 - 1.0) / d0
    d2 = (1.0 - k_eff * g + g2) / d0
    max_pole_radius = verify_biquad_poles(d1, d2)
    return _SvfCoeffs(a1, a2, a3, m0, m1, m2, max_pole_radius)


class ParametricEq:
    """8-Band Parametric EQ with ZDF SVF and DFII-T Biquad topologies."""

    __slots__ = ("_sample_rate_hz", "_channels", "_bands", "_coeffs", "_states")

    def __init__(
        self,
        sample_rate_hz: float,
        channels: int,
        bands: Sequence[EqBand] | None = None,
    ) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channels(channels)
        self._sample_rate_hz: float = sr
        self._channels: int = ch
        self._bands: list[EqBand] = []
        self._coeffs: list[BiquadCoeffs | _SvfCoeffs] = []
        self._states: list[list[BiquadState | _SvfState]] = []
        if bands is not None:
            self.set_bands(bands)

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._sample_rate_hz

    def channels(self) -> int:
        """Configured channel count."""
        return self._channels

    def bands(self) -> list[EqBand]:
        """Configured bands."""
        return list(self._bands)

    def max_pole_radius(self) -> float:
        """Maximum discrete pole radius across all configured bands (``< 1.0``)."""
        if not self._coeffs:
            return 0.0
        return max(c.max_pole_radius for c in self._coeffs)

    def set_bands(self, bands: Sequence[EqBand]) -> None:
        """Atomically validate and replace all EQ bands (up to 8)."""
        if isinstance(
            bands, (str, bytes, bytearray, memoryview)
        ) or not isinstance(bands, Sequence):
            raise MasteringError.shape_mismatch("bands must be a sequence")
        if len(bands) > MAX_PARAMETRIC_BANDS:
            raise MasteringError.limit_exceeded(
                "MAX_PARAMETRIC_BANDS", len(bands), MAX_PARAMETRIC_BANDS
            )
        max_hz = PARAMETRIC_NYQUIST_RATIO * self._sample_rate_hz
        clean_bands: list[EqBand] = []
        next_coeffs: list[BiquadCoeffs | _SvfCoeffs] = []
        next_states: list[list[BiquadState | _SvfState]] = []
        for b in bands:
            if not isinstance(b, EqBand):
                raise MasteringError.out_of_range(
                    "bands", "each entry must be an EqBand"
                )
            if not isinstance(b.enabled, bool):
                raise MasteringError.out_of_range(
                    "enabled", "must be a bool"
                )
            if not isinstance(b.band_type, EqBandType):
                raise MasteringError.out_of_range(
                    "band_type", "must be an EqBandType"
                )
            if not isinstance(b.topology, EqTopology):
                raise MasteringError.out_of_range(
                    "topology", "must be an EqTopology"
                )
            freq = validate_positive_nonzero(
                "freq_hz", b.freq_hz, 1.0, max_hz
            )
            q = validate_positive_nonzero(
                "q", b.q, MIN_PARAMETRIC_Q, MAX_PARAMETRIC_Q
            )
            gain_db = validate_range(
                "gain_db",
                b.gain_db,
                MIN_PARAMETRIC_GAIN_DB,
                MAX_PARAMETRIC_GAIN_DB,
            )
            cb = EqBand(
                enabled=b.enabled,
                band_type=b.band_type,
                topology=b.topology,
                freq_hz=freq,
                q=q,
                gain_db=gain_db,
            )
            clean_bands.append(cb)
            if cb.topology == EqTopology.ZDF_SVF:
                next_coeffs.append(_design_svf(self._sample_rate_hz, cb))
                next_states.append([_SvfState() for _ in range(self._channels)])
            else:
                next_coeffs.append(
                    _design_parametric_biquad(self._sample_rate_hz, cb)
                )
                next_states.append(
                    [BiquadState() for _ in range(self._channels)]
                )
        self._bands = clean_bands
        self._coeffs = next_coeffs
        self._states = next_states

    def clone(self) -> ParametricEq:
        """Return an independent deep copy."""
        copy = ParametricEq(self._sample_rate_hz, self._channels)
        copy._bands = list(self._bands)
        copy._coeffs = list(self._coeffs)
        copy._states = [[st.clone() for st in chs] for chs in self._states]
        return copy

    def reset(self) -> None:
        """Clear filter delay states while retaining bands."""
        for chs in self._states:
            for st in chs:
                st.reset()

    def process_block(
        self, channels: Sequence[MutableSequence[float]]
    ) -> None:
        """Process planar audio slices in-place with default ``WorkBudget``."""
        budget = WorkBudget.default_max()
        self.process_block_with_budget(channels, budget)

    def process_block_with_budget(
        self,
        channels: Sequence[MutableSequence[float]],
        budget: WorkBudget,
    ) -> None:
        """Process planar audio slices in-place against a shared ``WorkBudget``."""
        if not isinstance(budget, WorkBudget):
            raise MasteringError.out_of_range("budget", "must be a WorkBudget")
        frames = validate_mutable_block_shape(self._channels, channels)
        num_bands = len(self._bands)
        upfront = self._channels * frames
        inner_est = upfront * max(1, num_bands)
        total_est = upfront + inner_est
        if total_est > budget.remaining() or total_est > MAX_WORK_BUDGET:
            budget.fail_exhausted(total_est)
        begin_block_budget(self._channels, frames, inner_est)
        budget.charge(upfront)
        validate_mutable_block_samples(channels)

        trial = self.clone()
        staged_out = [
            [flush_denormal_unchecked(float(s)) for s in ch] for ch in channels
        ]
        for ch_idx, ch_buf in enumerate(staged_out):
            for frame_idx in range(frames):
                x = ch_buf[frame_idx]
                if num_bands == 0:
                    budget.charge(1)
                else:
                    for b_idx, band in enumerate(trial._bands):
                        budget.charge(1)
                        if not band.enabled:
                            continue
                        coeff = trial._coeffs[b_idx]
                        st = trial._states[b_idx][ch_idx]
                        if (
                            isinstance(coeff, BiquadCoeffs)
                            and isinstance(st, BiquadState)
                        ) or (
                            isinstance(coeff, _SvfCoeffs)
                            and isinstance(st, _SvfState)
                        ):
                            x = st.process(coeff, x)  # type: ignore[arg-type]
                ch_buf[frame_idx] = canonicalize_sample(x)

        write_back_block_inplace(channels, staged_out)
        self._states = trial._states


# ---- Linear-Phase FFT FIR Equalizer -----------------------------------------


class LinearPhaseEq:
    """Zero-phase FFT overlap-save FIR equalizer using 31 ISO band gains."""

    __slots__ = (
        "_sample_rate_hz",
        "_channels",
        "_block_size",
        "_gains_db",
        "_ir_spectrum",
        "_input_bufs",
        "_fill_pos",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        channels: int,
        block_size: int = 512,
        gains_db: Sequence[float] | None = None,
    ) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channels(channels)
        b = validate_int_no_bool("block_size", block_size)
        if b < 64 or b > 4_096 or (b & (b - 1)) != 0:
            raise MasteringError.out_of_range(
                "block_size", f"must be power of two in [64, 4096], got {b}"
            )
        self._sample_rate_hz: float = sr
        self._channels: int = ch
        self._block_size: int = b
        self._gains_db: list[float] = [0.0] * NUM_GRAPHIC_BANDS
        self._ir_spectrum: list[float] = []
        self._input_bufs: list[list[float]] = [
            [0.0] * (2 * b) for _ in range(ch)
        ]
        self._fill_pos: list[int] = [0] * ch
        self.set_gains_db(
            (0.0,) * NUM_GRAPHIC_BANDS if gains_db is None else gains_db
        )

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._sample_rate_hz

    def channels(self) -> int:
        """Configured channel count."""
        return self._channels

    def block_size(self) -> int:
        """FIR partition block size in samples."""
        return self._block_size

    def latency_samples(self) -> int:
        """Constant linear-phase group delay ``block_size // 2``."""
        return self._block_size // 2

    def gains_db(self) -> list[float]:
        """Configured 31-band gains in dB."""
        return list(self._gains_db)

    def set_gains_db(self, gains_db: Sequence[float]) -> None:
        """Atomically update the 31-band linear-phase FIR response."""
        if isinstance(
            gains_db, (str, bytes, bytearray, memoryview)
        ) or not isinstance(gains_db, Sequence):
            raise MasteringError.shape_mismatch(
                "gains_db must be a 31-element sequence"
            )
        if len(gains_db) != NUM_GRAPHIC_BANDS:
            raise MasteringError.shape_mismatch(
                f"expected {NUM_GRAPHIC_BANDS} gains, got {len(gains_db)}"
            )
        clean_gains = [
            validate_range(
                "gain_db", gains_db[i], MIN_GRAPHIC_GAIN_DB, MAX_GRAPHIC_GAIN_DB
            )
            for i in range(NUM_GRAPHIC_BANDS)
        ]
        b = self._block_size
        fft_size = 2 * b
        bins = b // 2 + 1
        nyquist_limit = NYQUIST_GUARD_RATIO * self._sample_rate_hz
        log_centers = [math.log(fc) for fc in ISO_31_BAND_CENTERS_HZ]
        half_spec = [0.0] * (bins * 2)
        for k in range(bins):
            freq = (float(k) * self._sample_rate_hz) / float(b)
            if freq <= ISO_31_BAND_CENTERS_HZ[0]:
                g_db = clean_gains[0]
            elif freq >= ISO_31_BAND_CENTERS_HZ[-1] or freq > nyquist_limit:
                g_db = 0.0 if freq > nyquist_limit else clean_gains[-1]
            else:
                lf = math.log(freq)
                idx = 0
                while idx < NUM_GRAPHIC_BANDS - 2 and log_centers[idx + 1] < lf:
                    idx += 1
                t = (lf - log_centers[idx]) / (
                    log_centers[idx + 1] - log_centers[idx]
                )
                g_db = clean_gains[idx] * (1.0 - t) + clean_gains[idx + 1] * t
            half_spec[2 * k] = math.pow(10.0, g_db / 20.0)
            half_spec[2 * k + 1] = 0.0

        raw_ir = irfft_scalar(half_spec, b)
        # Circularly shift symmetric zero-phase kernel by b // 2 and apply Hann window.
        half_b = b // 2
        fir = [0.0] * fft_size
        for n in range(b):
            src_idx = (n - half_b) % b
            w = 0.5 * (1.0 - math.cos(2.0 * math.pi * float(n) / float(b - 1)))
            fir[n] = raw_ir[src_idx] * w if any(g != 0.0 for g in clean_gains) else (
                1.0 if n == half_b else 0.0
            )
        self._ir_spectrum = rfft_scalar(fir)
        self._gains_db = clean_gains

    def clone(self) -> LinearPhaseEq:
        """Return an independent deep copy."""
        copy = LinearPhaseEq(
            self._sample_rate_hz,
            self._channels,
            block_size=self._block_size,
            gains_db=self._gains_db,
        )
        copy._input_bufs = [list(buf) for buf in self._input_bufs]
        copy._fill_pos = list(self._fill_pos)
        return copy

    def reset(self) -> None:
        """Reset overlap-save input history."""
        for buf in self._input_bufs:
            for i in range(len(buf)):
                buf[i] = 0.0
        for i in range(len(self._fill_pos)):
            self._fill_pos[i] = 0

    def process_block(
        self, channels: Sequence[MutableSequence[float]]
    ) -> None:
        """Process planar audio slices in-place with default ``WorkBudget``."""
        budget = WorkBudget.default_max()
        self.process_block_with_budget(channels, budget)

    def process_block_with_budget(
        self,
        channels: Sequence[MutableSequence[float]],
        budget: WorkBudget,
    ) -> None:
        """Process planar audio slices in-place against a shared ``WorkBudget``."""
        if not isinstance(budget, WorkBudget):
            raise MasteringError.out_of_range("budget", "must be a WorkBudget")
        frames = validate_mutable_block_shape(self._channels, channels)
        if frames == 0:
            return
        b = self._block_size
        fft_size = 2 * b
        bins = b + 1
        fft_work = 2 * fft_size * (fft_size.bit_length() - 1)
        total_passes = sum(
            (pos + frames + b - 1) // b for pos in self._fill_pos
        )
        upfront = self._channels * frames
        inner_est = total_passes * (fft_work + bins)
        total_est = upfront + inner_est
        if total_est > budget.remaining() or total_est > MAX_WORK_BUDGET:
            budget.fail_exhausted(total_est)
        begin_block_budget(self._channels, frames, inner_est)
        budget.charge(upfront)
        validate_mutable_block_samples(channels)

        trial = self.clone()
        staged_out = [[0.0] * frames for _ in range(self._channels)]
        ir_spec = trial._ir_spectrum

        for ch in range(self._channels):
            in_buf = trial._input_bufs[ch]
            fill_pos = trial._fill_pos[ch]
            dry = channels[ch]
            out = staged_out[ch]
            frame_idx = 0
            while frame_idx < frames:
                take = min(b - fill_pos, frames - frame_idx)
                for i in range(take):
                    in_buf[b + fill_pos + i] = flush_denormal_unchecked(
                        float(dry[frame_idx + i])
                    )
                start_in_block = fill_pos
                fill_pos += take
                if fill_pos == b:
                    budget.charge(fft_work + bins)
                    x_spec = rfft_scalar(in_buf, None)
                    prod = [0.0] * (bins * 2)
                    for k in range(bins):
                        re_i = 2 * k
                        im_i = re_i + 1
                        xr, xi = x_spec[re_i], x_spec[im_i]
                        hr, hi = ir_spec[re_i], ir_spec[im_i]
                        prod[re_i] = xr * hr - xi * hi
                        prod[im_i] = xr * hi + xi * hr
                    y_full = irfft_scalar(prod, fft_size, None)
                    for i in range(take):
                        out[frame_idx + i] = canonicalize_sample(
                            y_full[b + start_in_block + i]
                        )
                    in_buf[:b] = in_buf[b:fft_size]
                    fill_pos = 0
                else:
                    budget.charge(fft_work + bins)
                    for i in range(b + fill_pos, fft_size):
                        in_buf[i] = 0.0
                    x_spec = rfft_scalar(in_buf, None)
                    prod = [0.0] * (bins * 2)
                    for k in range(bins):
                        re_i = 2 * k
                        im_i = re_i + 1
                        xr, xi = x_spec[re_i], x_spec[im_i]
                        hr, hi = ir_spec[re_i], ir_spec[im_i]
                        prod[re_i] = xr * hr - xi * hi
                        prod[im_i] = xr * hi + xi * hr
                    y_full = irfft_scalar(prod, fft_size, None)
                    for i in range(take):
                        out[frame_idx + i] = canonicalize_sample(
                            y_full[b + start_in_block + i]
                        )
                frame_idx += take
            trial._fill_pos[ch] = fill_pos

        write_back_block_inplace(channels, staged_out)
        self._input_bufs = trial._input_bufs
        self._fill_pos = trial._fill_pos
