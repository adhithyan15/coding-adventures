"""8-Band Parametric Equalizer with pole-checked ZDF State-Variable (TPT SVF)
and DFII-T Biquad filter topologies (``DAW05``).
"""

from __future__ import annotations

import math
from collections.abc import MutableSequence, Sequence
from dataclasses import dataclass
from enum import Enum

from daw_eq_dynamics.error import (
    MAX_EQ_BANDS,
    MAX_EQ_GAIN_DB,
    MAX_Q,
    MIN_EQ_GAIN_DB,
    MIN_Q,
    NYQUIST_GUARD_RATIO,
    SUBNORMAL_THRESHOLD,
    EqDynamicsError,
    flush_denormal_unchecked,
    validate_channels,
    validate_finite,
    validate_mutable_audio_block,
    validate_positive_nonzero,
    validate_range,
    validate_sample_rate,
)


class EqBandType(Enum):
    """Filter response shape for an ``EqBand``."""

    HPF = "Hpf"
    LPF = "Lpf"
    BANDPASS = "Bandpass"
    NOTCH = "Notch"
    PEAKING = "Peaking"
    LOW_SHELF = "LowShelf"
    HIGH_SHELF = "HighShelf"


class EqTopology(Enum):
    """Discrete filter realization topology."""

    ZDF_SVF = "ZdfSvf"
    BIQUAD_DF2T = "BiquadDf2t"


@dataclass(frozen=True, slots=True)
class EqBand:
    """Configuration for one band of ``ParametricEq``."""

    enabled: bool = True
    band_type: EqBandType = EqBandType.PEAKING
    topology: EqTopology = EqTopology.ZDF_SVF
    freq_hz: float = 1_000.0
    q: float = math.sqrt(0.5)
    gain_db: float = 0.0


@dataclass(frozen=True, slots=True)
class _BiquadCoeffs:
    b0: float
    b1: float
    b2: float
    a1: float
    a2: float
    max_pole_radius: float


@dataclass(frozen=True, slots=True)
class _SvfCoeffs:
    a1: float
    a2: float
    a3: float
    m0: float
    m1: float
    m2: float
    max_pole_radius: float


class _BandChannelState:
    __slots__ = ("z1", "z2")

    def __init__(self, z1: float = 0.0, z2: float = 0.0) -> None:
        self.z1: float = z1
        self.z2: float = z2

    def clone(self) -> _BandChannelState:
        return _BandChannelState(self.z1, self.z2)

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, _BandChannelState):
            return NotImplemented
        return self.z1 == other.z1 and self.z2 == other.z2


class _BandSlot:
    __slots__ = ("config", "coeffs", "states")

    def __init__(
        self,
        config: EqBand,
        coeffs: _SvfCoeffs | _BiquadCoeffs,
        states: list[_BandChannelState],
    ) -> None:
        self.config = config
        self.coeffs = coeffs
        self.states = states

    @classmethod
    def create(
        cls, sample_rate_hz: float, channels: int, config: EqBand
    ) -> _BandSlot:
        clean_band, coeffs = _design_band_coeffs(sample_rate_hz, config)
        return cls(
            clean_band,
            coeffs,
            [_BandChannelState() for _ in range(channels)],
        )

    def clone(self) -> _BandSlot:
        return _BandSlot(
            self.config,
            self.coeffs,
            [st.clone() for st in self.states],
        )

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, _BandSlot):
            return NotImplemented
        return (
            self.config == other.config
            and self.coeffs == other.coeffs
            and self.states == other.states
        )

    def reset(self) -> None:
        for st in self.states:
            st.z1 = 0.0
            st.z2 = 0.0

    @staticmethod
    def process_sample_state(
        enabled: bool,
        coeffs: _SvfCoeffs | _BiquadCoeffs,
        st: _BandChannelState,
        x: float,
    ) -> float:
        if not enabled:
            return x
        if isinstance(coeffs, _SvfCoeffs):
            v3 = x - st.z2
            v1 = coeffs.a1 * st.z1 + coeffs.a2 * v3
            v2 = st.z2 + coeffs.a2 * st.z1 + coeffs.a3 * v3
            next_ic1 = 2.0 * v1 - st.z1
            next_ic2 = 2.0 * v2 - st.z2
            out = coeffs.m0 * x + coeffs.m1 * v1 + coeffs.m2 * v2
            if (
                not math.isfinite(next_ic1)
                or not math.isfinite(next_ic2)
                or not math.isfinite(out)
            ):
                raise EqDynamicsError.non_finite_output()
            st.z1 = flush_denormal_unchecked(next_ic1)
            st.z2 = flush_denormal_unchecked(next_ic2)
            return flush_denormal_unchecked(out)

        out = coeffs.b0 * x + st.z1
        next_s1 = coeffs.b1 * x - coeffs.a1 * out + st.z2
        next_s2 = coeffs.b2 * x - coeffs.a2 * out
        if (
            not math.isfinite(out)
            or not math.isfinite(next_s1)
            or not math.isfinite(next_s2)
        ):
            raise EqDynamicsError.non_finite_output()
        st.z1 = flush_denormal_unchecked(next_s1)
        st.z2 = flush_denormal_unchecked(next_s2)
        return flush_denormal_unchecked(out)


class ParametricEq:
    """8-band multichannel Parametric Equalizer (``DAW05``)."""

    def __init__(
        self,
        sample_rate_hz: float,
        channels: int,
        bands: Sequence[EqBand] = (),
    ) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channels(channels)
        if not isinstance(bands, Sequence) or isinstance(
            bands, str | bytes | bytearray
        ):
            raise EqDynamicsError.shape_mismatch("bands must be a sequence of EqBand")
        if len(bands) > MAX_EQ_BANDS:
            raise EqDynamicsError.limit_exceeded(
                "MAX_EQ_BANDS", len(bands), MAX_EQ_BANDS
            )
        slots = [_BandSlot.create(sr, ch, band) for band in bands]
        self._sample_rate_hz: float = sr
        self._channels: int = ch
        self._bands: list[_BandSlot] = slots

    def clone(self) -> ParametricEq:
        """Return a deep copy of this equalizer."""
        copy_eq = ParametricEq.__new__(ParametricEq)
        copy_eq._sample_rate_hz = self._sample_rate_hz
        copy_eq._channels = self._channels
        copy_eq._bands = [slot.clone() for slot in self._bands]
        return copy_eq

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, ParametricEq):
            return NotImplemented
        return (
            self._sample_rate_hz == other._sample_rate_hz
            and self._channels == other._channels
            and self._bands == other._bands
        )

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz."""
        return self._sample_rate_hz

    def channels(self) -> int:
        """Configured channel count."""
        return self._channels

    def band_count(self) -> int:
        """Number of configured EQ bands (``0..=8``)."""
        return len(self._bands)

    def band(self, index: int) -> EqBand | None:
        """Read-only configuration of band ``index``, or ``None`` if out of range."""
        if (
            isinstance(index, bool)
            or not isinstance(index, int)
            or index < 0
            or index >= len(self._bands)
        ):
            return None
        return self._bands[index].config

    def band_max_pole_radius(self, index: int) -> float | None:
        """Maximum discrete pole magnitude ``max(|p1|, |p2|) < 1.0`` for band."""
        if (
            isinstance(index, bool)
            or not isinstance(index, int)
            or index < 0
            or index >= len(self._bands)
        ):
            return None
        return self._bands[index].coeffs.max_pole_radius

    def set_bands(self, bands: Sequence[EqBand]) -> None:
        """Atomically replace all bands (``<= MAX_EQ_BANDS``)."""
        if not isinstance(bands, Sequence) or isinstance(
            bands, str | bytes | bytearray
        ):
            raise EqDynamicsError.shape_mismatch("bands must be a sequence of EqBand")
        if len(bands) > MAX_EQ_BANDS:
            raise EqDynamicsError.limit_exceeded(
                "MAX_EQ_BANDS", len(bands), MAX_EQ_BANDS
            )
        new_slots = [
            _BandSlot.create(self._sample_rate_hz, self._channels, band)
            for band in bands
        ]
        self._bands = new_slots

    def set_band(self, index: int, band: EqBand) -> None:
        """Atomically update band ``index``, preserving filter memory on success."""
        if (
            isinstance(index, bool)
            or not isinstance(index, int)
            or index < 0
            or index >= len(self._bands)
        ):
            raise EqDynamicsError.out_of_range(
                "band_index",
                f"index {index} out of range for {len(self._bands)} bands",
            )
        clean_band, coeffs = _design_band_coeffs(self._sample_rate_hz, band)
        self._bands[index].config = clean_band
        self._bands[index].coeffs = coeffs

    def reset(self) -> None:
        """Zero all internal filter states without changing band parameters."""
        for slot in self._bands:
            slot.reset()

    def process_sample(self, ch: int, sample: float) -> float:
        """Process one finite sample for channel ``ch`` (transactional)."""
        if (
            isinstance(ch, bool)
            or not isinstance(ch, int)
            or ch < 0
            or ch >= self._channels
        ):
            raise EqDynamicsError.shape_mismatch(
                f"channel index {ch} out of range ({self._channels} channels)"
            )
        x = flush_denormal_unchecked(validate_finite("sample", sample))
        staged = [slot.states[ch].clone() for slot in self._bands]
        for idx, slot in enumerate(self._bands):
            x = _BandSlot.process_sample_state(
                slot.config.enabled, slot.coeffs, staged[idx], x
            )
        for idx, slot in enumerate(self._bands):
            slot.states[ch] = staged[idx]
        return flush_denormal_unchecked(x)

    def process_block(self, channels: Sequence[MutableSequence[float]]) -> None:
        """Process a multichannel audio block in-place (strictly transactional)."""
        frames, staged_out = validate_mutable_audio_block(self._channels, channels)
        staged_bands = [slot.clone() for slot in self._bands]
        for ch, out_buf in enumerate(staged_out):
            for f in range(frames):
                x = flush_denormal_unchecked(out_buf[f])
                for slot in staged_bands:
                    x = _BandSlot.process_sample_state(
                        slot.config.enabled, slot.coeffs, slot.states[ch], x
                    )
                out_buf[f] = flush_denormal_unchecked(x)
        for dst, src in zip(channels, staged_out, strict=True):
            dst[:] = src
        self._bands = staged_bands


def verify_biquad_poles(a1: float, a2: float) -> float:
    """Verify Jury stability triangle and return ``max(|p1|, |p2|) < 1.0``."""
    if not math.isfinite(a1) or not math.isfinite(a2):
        raise EqDynamicsError.unstable_filter("non-finite denominator coefficients")
    if abs(a2) >= 1.0 or (1.0 + a1 + a2) <= 0.0 or (1.0 - a1 + a2) <= 0.0:
        raise EqDynamicsError.unstable_filter(
            f"Jury stability triangle violated (a1={a1}, a2={a2})"
        )
    disc = a1 * a1 - 4.0 * a2
    if disc < 0.0:
        if a2 < 0.0:
            raise EqDynamicsError.unstable_filter(
                "negative a2 with negative discriminant"
            )
        max_radius = math.sqrt(a2)
    else:
        max_radius = (abs(a1) + math.sqrt(disc)) * 0.5
    if not math.isfinite(max_radius) or max_radius >= 1.0:
        raise EqDynamicsError.unstable_filter(f"pole radius {max_radius} >= 1.0")
    return max_radius


def _design_band_coeffs(
    sample_rate_hz: float, band: EqBand
) -> tuple[EqBand, _SvfCoeffs | _BiquadCoeffs]:
    if not isinstance(band, EqBand):
        raise EqDynamicsError.out_of_range("band", "expected EqBand")
    if not isinstance(band.enabled, bool):
        raise EqDynamicsError.out_of_range("enabled", "must be a bool")
    if not isinstance(band.band_type, EqBandType):
        raise EqDynamicsError.out_of_range("band_type", "invalid EqBandType")
    if not isinstance(band.topology, EqTopology):
        raise EqDynamicsError.out_of_range("topology", "invalid EqTopology")

    freq = validate_finite("freq_hz", band.freq_hz)
    nyquist_limit = NYQUIST_GUARD_RATIO * sample_rate_hz
    if freq < SUBNORMAL_THRESHOLD or freq >= nyquist_limit:
        raise EqDynamicsError.out_of_range(
            "freq_hz",
            f"must satisfy 0 < freq_hz < {nyquist_limit} (0.495 * fs), got {freq}",
        )
    q = validate_positive_nonzero("q", band.q, MIN_Q, MAX_Q)
    gain_db = validate_range("gain_db", band.gain_db, MIN_EQ_GAIN_DB, MAX_EQ_GAIN_DB)

    clean_band = EqBand(
        enabled=band.enabled,
        band_type=band.band_type,
        topology=band.topology,
        freq_hz=freq,
        q=q,
        gain_db=gain_db,
    )
    if band.topology is EqTopology.ZDF_SVF:
        return clean_band, _design_svf(
            sample_rate_hz, band.band_type, freq, q, gain_db
        )
    return clean_band, _design_biquad(
        sample_rate_hz, band.band_type, freq, q, gain_db
    )


def _design_svf(
    fs: float,
    band_type: EqBandType,
    freq_hz: float,
    q: float,
    gain_db: float,
) -> _SvfCoeffs:
    g0 = math.tan(math.pi * freq_hz / fs)
    amp = math.pow(10.0, gain_db / 40.0)
    if (
        not math.isfinite(g0)
        or g0 <= 0.0
        or not math.isfinite(amp)
        or amp <= 0.0
    ):
        raise EqDynamicsError.unstable_filter(
            "non-finite or non-positive SVF warp/gain"
        )

    if band_type is EqBandType.LPF:
        g, k, m0, m1, m2 = g0, 1.0 / q, 0.0, 0.0, 1.0
    elif band_type is EqBandType.HPF:
        k = 1.0 / q
        g, m0, m1, m2 = g0, 1.0, -k, -1.0
    elif band_type is EqBandType.BANDPASS:
        k = 1.0 / q
        g, m0, m1, m2 = g0, 0.0, k, 0.0
    elif band_type is EqBandType.NOTCH:
        k = 1.0 / q
        g, m0, m1, m2 = g0, 1.0, -k, 0.0
    elif band_type is EqBandType.PEAKING:
        k = 1.0 / (q * amp)
        g, m0, m1, m2 = g0, 1.0, k * (amp * amp - 1.0), 0.0
    elif band_type is EqBandType.LOW_SHELF:
        k = 1.0 / q
        g = g0 / math.sqrt(amp)
        m0, m1, m2 = 1.0, k * (amp - 1.0), amp * amp - 1.0
    else:
        k = 1.0 / q
        g = g0 * math.sqrt(amp)
        m0, m1, m2 = amp * amp, k * (1.0 - amp) * amp, 1.0 - amp * amp

    d0 = 1.0 + g * (g + k)
    if not math.isfinite(d0) or d0 <= 0.0:
        raise EqDynamicsError.unstable_filter("SVF denominator non-positive")
    a1 = 1.0 / d0
    a2 = g * a1
    a3 = g * a2

    a1_eq = (2.0 * (g * g - 1.0)) / d0
    a2_eq = (1.0 - k * g + g * g) / d0
    max_pole_radius = verify_biquad_poles(a1_eq, a2_eq)
    return _SvfCoeffs(
        a1=a1,
        a2=a2,
        a3=a3,
        m0=m0,
        m1=m1,
        m2=m2,
        max_pole_radius=max_pole_radius,
    )


def _design_biquad(
    fs: float,
    band_type: EqBandType,
    freq_hz: float,
    q: float,
    gain_db: float,
) -> _BiquadCoeffs:
    w0 = (2.0 * math.pi * freq_hz) / fs
    cos_w0 = math.cos(w0)
    sin_w0 = math.sin(w0)
    alpha = sin_w0 / (2.0 * q)
    amp = math.pow(10.0, gain_db / 40.0)
    if not math.isfinite(alpha) or not math.isfinite(amp) or amp <= 0.0:
        raise EqDynamicsError.unstable_filter("non-finite RBJ biquad design parameters")

    if band_type is EqBandType.LPF:
        b0 = (1.0 - cos_w0) * 0.5
        b1 = 1.0 - cos_w0
        b2 = (1.0 - cos_w0) * 0.5
        a0, a1, a2 = 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha
    elif band_type is EqBandType.HPF:
        b0 = (1.0 + cos_w0) * 0.5
        b1 = -(1.0 + cos_w0)
        b2 = (1.0 + cos_w0) * 0.5
        a0, a1, a2 = 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha
    elif band_type is EqBandType.BANDPASS:
        b0, b1, b2 = alpha, 0.0, -alpha
        a0, a1, a2 = 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha
    elif band_type is EqBandType.NOTCH:
        b0, b1, b2 = 1.0, -2.0 * cos_w0, 1.0
        a0, a1, a2 = 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha
    elif band_type is EqBandType.PEAKING:
        b0 = 1.0 + alpha * amp
        b1 = -2.0 * cos_w0
        b2 = 1.0 - alpha * amp
        a0 = 1.0 + alpha / amp
        a1 = -2.0 * cos_w0
        a2 = 1.0 - alpha / amp
    elif band_type is EqBandType.LOW_SHELF:
        two_sqrt_a_alpha = 2.0 * math.sqrt(amp) * alpha
        b0 = amp * ((amp + 1.0) - (amp - 1.0) * cos_w0 + two_sqrt_a_alpha)
        b1 = 2.0 * amp * ((amp - 1.0) - (amp + 1.0) * cos_w0)
        b2 = amp * ((amp + 1.0) - (amp - 1.0) * cos_w0 - two_sqrt_a_alpha)
        a0 = (amp + 1.0) + (amp - 1.0) * cos_w0 + two_sqrt_a_alpha
        a1 = -2.0 * ((amp - 1.0) + (amp + 1.0) * cos_w0)
        a2 = (amp + 1.0) + (amp - 1.0) * cos_w0 - two_sqrt_a_alpha
    else:
        two_sqrt_a_alpha = 2.0 * math.sqrt(amp) * alpha
        b0 = amp * ((amp + 1.0) + (amp - 1.0) * cos_w0 + two_sqrt_a_alpha)
        b1 = -2.0 * amp * ((amp - 1.0) + (amp + 1.0) * cos_w0)
        b2 = amp * ((amp + 1.0) + (amp - 1.0) * cos_w0 - two_sqrt_a_alpha)
        a0 = (amp + 1.0) - (amp - 1.0) * cos_w0 + two_sqrt_a_alpha
        a1 = 2.0 * ((amp - 1.0) - (amp + 1.0) * cos_w0)
        a2 = (amp + 1.0) - (amp - 1.0) * cos_w0 - two_sqrt_a_alpha

    if not math.isfinite(a0) or a0 == 0.0:
        raise EqDynamicsError.zero_division("a0")
    inv_a0 = 1.0 / a0
    b0n = b0 * inv_a0
    b1n = b1 * inv_a0
    b2n = b2 * inv_a0
    a1n = a1 * inv_a0
    a2n = a2 * inv_a0
    if not math.isfinite(b0n) or not math.isfinite(b1n) or not math.isfinite(b2n):
        raise EqDynamicsError.unstable_filter(
            "non-finite biquad numerator coefficients"
        )
    max_pole_radius = verify_biquad_poles(a1n, a2n)
    return _BiquadCoeffs(
        b0=b0n,
        b1=b1n,
        b2=b2n,
        a1=a1n,
        a2=a2n,
        max_pole_radius=max_pole_radius,
    )
