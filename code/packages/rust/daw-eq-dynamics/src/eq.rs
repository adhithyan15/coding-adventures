//! 8-Band Parametric Equalizer with pole-checked **ZDF State-Variable (TPT SVF)**
//! and **DFII-T Biquad** filter topologies (`DAW05`).
//!
//! ## Literate Design Overview
//!
//! Every [`EqBand`] specifies:
//! - [`EqBandType`]: `Hpf`, `Lpf`, `Bandpass`, `Notch`, `Peaking`, `LowShelf`, `HighShelf`.
//! - [`EqTopology`]: `ZdfSvf` (Cytomic trapezoidal-integrated SVF, immune to
//!   audio-rate modulation artifacts) or `BiquadDf2t` (RBJ Audio EQ Cookbook
//!   Direct Form II Transposed).
//! - `freq_hz`: strictly guarded inside `(0.0, 0.495 * sample_rate_hz)`.
//! - `q`: strictly positive resonance factor (`q == 0.0` returns `ZeroDivision`,
//!   bounds `[MIN_Q, MAX_Q] = [1e-4, 1000.0]`).
//! - `gain_db`: bounded within `[-36.0, +36.0] dB` (used by `Peaking`,
//!   `LowShelf`, `HighShelf`, and still validated on all band types).
//!
//! Before any band is committed, both topologies undergo an explicit Jury
//! stability-triangle check (`|a2| < 1`, `1 + a1 + a2 > 0`, `1 - a1 + a2 > 0`)
//! and exact pole-radius evaluation (`max(|p1|, |p2|) < 1.0`).

use std::f64::consts::PI;

use crate::error::{
    flush_denormal_unchecked, validate_channels, validate_finite, validate_mutable_audio_block,
    validate_positive_nonzero, validate_range, validate_sample_rate, EqDynamicsError,
    MAX_EQ_BANDS, MAX_EQ_GAIN_DB, MAX_Q, MIN_EQ_GAIN_DB, MIN_Q, NYQUIST_GUARD_RATIO,
};

/// Filter response shape for an [`EqBand`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EqBandType {
    /// 2-pole High-Pass Filter.
    Hpf,
    /// 2-pole Low-Pass Filter.
    Lpf,
    /// Constant 0 dB peak Band-Pass Filter.
    Bandpass,
    /// Band-Reject / Notch Filter.
    Notch,
    /// Parametric Bell / Peaking EQ.
    Peaking,
    /// Low-Shelf EQ.
    LowShelf,
    /// High-Shelf EQ.
    HighShelf,
}

/// Discrete filter realization topology.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EqTopology {
    /// Zero-Delay Feedback (Trapezoidal TPT) State-Variable Filter.
    #[default]
    ZdfSvf,
    /// Direct Form II Transposed biquad (RBJ Audio EQ Cookbook).
    BiquadDf2t,
}

/// Configuration for one band of [`ParametricEq`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EqBand {
    /// Whether the band processes audio (`false` = clean bypass).
    pub enabled: bool,
    /// Filter shape (`Hpf`, `Lpf`, `Bandpass`, `Notch`, `Peaking`, `LowShelf`, `HighShelf`).
    pub band_type: EqBandType,
    /// Internal filter topology (`ZdfSvf` or `BiquadDf2t`).
    pub topology: EqTopology,
    /// Center / corner frequency in Hz (`0 < freq_hz < 0.495 * sample_rate_hz`).
    pub freq_hz: f64,
    /// Quality / resonance factor (`q > 0`, in `[1e-4, 1000.0]`).
    pub q: f64,
    /// Boost / cut in dB (`[-36.0, +36.0]`).
    pub gain_db: f64,
}

impl Default for EqBand {
    fn default() -> Self {
        Self {
            enabled: true,
            band_type: EqBandType::Peaking,
            topology: EqTopology::ZdfSvf,
            freq_hz: 1_000.0,
            q: std::f64::consts::FRAC_1_SQRT_2,
            gain_db: 0.0,
        }
    }
}

/// Verified DFII-T normalized biquad coefficients (`a0 = 1.0`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct BiquadCoeffs {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    max_pole_radius: f64,
}

/// Verified ZDF State-Variable Filter coefficients and equivalent discrete pole radius.
#[derive(Debug, Clone, Copy, PartialEq)]
struct SvFCoeffs {
    a1: f64,
    a2: f64,
    a3: f64,
    m0: f64,
    m1: f64,
    m2: f64,
    max_pole_radius: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum DesignedCoeffs {
    Svf(SvFCoeffs),
    Biquad(BiquadCoeffs),
}

impl DesignedCoeffs {
    fn max_pole_radius(self) -> f64 {
        match self {
            Self::Svf(c) => c.max_pole_radius,
            Self::Biquad(c) => c.max_pole_radius,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct BandChannelState {
    z1: f64,
    z2: f64,
}

#[derive(Debug, Clone, PartialEq)]
struct BandSlot {
    config: EqBand,
    coeffs: DesignedCoeffs,
    states: Vec<BandChannelState>,
}

impl BandSlot {
    fn new(sample_rate_hz: f64, channels: usize, config: EqBand) -> Result<Self, EqDynamicsError> {
        let coeffs = design_band_coeffs(sample_rate_hz, config)?;
        Ok(Self {
            config,
            coeffs,
            states: vec![BandChannelState::default(); channels],
        })
    }

    fn reset(&mut self) {
        self.states.fill(BandChannelState::default());
    }

    #[inline]
    fn process_sample_state(
        enabled: bool,
        coeffs: DesignedCoeffs,
        st: &mut BandChannelState,
        x: f64,
    ) -> Result<f64, EqDynamicsError> {
        if !enabled {
            return Ok(x);
        }
        let y = match coeffs {
            DesignedCoeffs::Svf(c) => {
                let v3 = x - st.z2;
                let v1 = c.a1 * st.z1 + c.a2 * v3;
                let v2 = st.z2 + c.a2 * st.z1 + c.a3 * v3;
                let next_ic1 = 2.0 * v1 - st.z1;
                let next_ic2 = 2.0 * v2 - st.z2;
                let out = c.m0 * x + c.m1 * v1 + c.m2 * v2;
                if !next_ic1.is_finite() || !next_ic2.is_finite() || !out.is_finite() {
                    return Err(EqDynamicsError::NonFiniteOutput);
                }
                st.z1 = flush_denormal_unchecked(next_ic1);
                st.z2 = flush_denormal_unchecked(next_ic2);
                flush_denormal_unchecked(out)
            }
            DesignedCoeffs::Biquad(c) => {
                let out = c.b0 * x + st.z1;
                let next_s1 = c.b1 * x - c.a1 * out + st.z2;
                let next_s2 = c.b2 * x - c.a2 * out;
                if !out.is_finite() || !next_s1.is_finite() || !next_s2.is_finite() {
                    return Err(EqDynamicsError::NonFiniteOutput);
                }
                st.z1 = flush_denormal_unchecked(next_s1);
                st.z2 = flush_denormal_unchecked(next_s2);
                flush_denormal_unchecked(out)
            }
        };
        Ok(y)
    }
}

/// 8-band multichannel Parametric Equalizer (`DAW05`).
#[derive(Debug, Clone, PartialEq)]
pub struct ParametricEq {
    sample_rate_hz: f64,
    channels: usize,
    bands: Vec<BandSlot>,
}

impl ParametricEq {
    /// Construct a [`ParametricEq`] with up to [`MAX_EQ_BANDS`] (`8`) validated bands.
    pub fn new(
        sample_rate_hz: f64,
        channels: usize,
        bands: &[EqBand],
    ) -> Result<Self, EqDynamicsError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let ch = validate_channels(channels)?;
        if bands.len() > MAX_EQ_BANDS {
            return Err(EqDynamicsError::LimitExceeded {
                limit: "MAX_EQ_BANDS",
                actual: bands.len(),
                max: MAX_EQ_BANDS,
            });
        }
        let mut slots = Vec::with_capacity(bands.len());
        for &band in bands {
            slots.push(BandSlot::new(sr, ch, band)?);
        }
        Ok(Self {
            sample_rate_hz: sr,
            channels: ch,
            bands: slots,
        })
    }

    /// Configured sample rate in Hertz.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Configured channel count.
    #[inline]
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Number of configured EQ bands (`0..=8`).
    #[inline]
    pub fn band_count(&self) -> usize {
        self.bands.len()
    }

    /// Read-only configuration of band `index`.
    pub fn band(&self, index: usize) -> Option<EqBand> {
        self.bands.get(index).map(|slot| slot.config)
    }

    /// Maximum discrete pole magnitude `max(|p1|, |p2|) < 1.0` proved for band `index`.
    pub fn band_max_pole_radius(&self, index: usize) -> Option<f64> {
        self.bands
            .get(index)
            .map(|slot| slot.coeffs.max_pole_radius())
    }

    /// Atomically replace all bands (`<= MAX_EQ_BANDS`), preserving existing state if
    /// any band fails validation or pole stability.
    pub fn set_bands(&mut self, bands: &[EqBand]) -> Result<(), EqDynamicsError> {
        if bands.len() > MAX_EQ_BANDS {
            return Err(EqDynamicsError::LimitExceeded {
                limit: "MAX_EQ_BANDS",
                actual: bands.len(),
                max: MAX_EQ_BANDS,
            });
        }
        let mut new_slots = Vec::with_capacity(bands.len());
        for &band in bands {
            new_slots.push(BandSlot::new(self.sample_rate_hz, self.channels, band)?);
        }
        self.bands = new_slots;
        Ok(())
    }

    /// Atomically update band `index`, preserving its filter delay memory on success
    /// and leaving state untouched on error.
    pub fn set_band(&mut self, index: usize, band: EqBand) -> Result<(), EqDynamicsError> {
        if index >= self.bands.len() {
            return Err(EqDynamicsError::OutOfRange {
                field: "band_index",
                detail: format!("index {index} out of range for {} bands", self.bands.len()),
            });
        }
        let coeffs = design_band_coeffs(self.sample_rate_hz, band)?;
        self.bands[index].config = band;
        self.bands[index].coeffs = coeffs;
        Ok(())
    }

    /// Zero all internal filter states without changing band parameters.
    pub fn reset(&mut self) {
        for slot in &mut self.bands {
            slot.reset();
        }
    }

    /// Process one finite sample for channel `ch` (transactional: preserves state on error).
    pub fn process_sample(&mut self, ch: usize, sample: f64) -> Result<f64, EqDynamicsError> {
        if ch >= self.channels {
            return Err(EqDynamicsError::ShapeMismatch {
                detail: format!("channel index {ch} out of range ({} channels)", self.channels),
            });
        }
        let mut x = flush_denormal_unchecked(validate_finite("sample", sample)?);
        let mut staged = [BandChannelState::default(); MAX_EQ_BANDS];
        for (i, slot) in self.bands.iter().enumerate() {
            staged[i] = slot.states[ch];
            x = BandSlot::process_sample_state(slot.config.enabled, slot.coeffs, &mut staged[i], x)?;
        }
        for (i, slot) in self.bands.iter_mut().enumerate() {
            slot.states[ch] = staged[i];
        }
        Ok(flush_denormal_unchecked(x))
    }

    /// Process a multichannel audio block in-place (transactional: validates channels,
    /// lengths `<= MAX_BLOCK_FRAMES`, and finiteness of all samples, and only commits
    /// state and outputs if every frame completes without non-finite output).
    pub fn process_block(&mut self, channels: &mut [&mut [f64]]) -> Result<(), EqDynamicsError> {
        let frames = validate_mutable_audio_block(self.channels, channels)?;
        let mut staged_bands = self.bands.clone();
        let mut staged_out: Vec<Vec<f64>> = channels.iter().map(|ch| ch.to_vec()).collect();
        for (ch, out_buf) in staged_out.iter_mut().enumerate() {
            for sample_ref in out_buf.iter_mut().take(frames) {
                let mut x = flush_denormal_unchecked(*sample_ref);
                for slot in &mut staged_bands {
                    x = BandSlot::process_sample_state(
                        slot.config.enabled,
                        slot.coeffs,
                        &mut slot.states[ch],
                        x,
                    )?;
                }
                *sample_ref = flush_denormal_unchecked(x);
            }
        }
        self.bands = staged_bands;
        for (dst, src) in channels.iter_mut().zip(staged_out.iter()) {
            dst.copy_from_slice(src);
        }
        Ok(())
    }
}

/// Validate parameters and design pole-checked coefficients for one EQ band.
fn design_band_coeffs(
    sample_rate_hz: f64,
    band: EqBand,
) -> Result<DesignedCoeffs, EqDynamicsError> {
    let freq = validate_finite("freq_hz", band.freq_hz)?;
    let nyquist_limit = NYQUIST_GUARD_RATIO * sample_rate_hz;
    if freq <= 0.0 || freq >= nyquist_limit {
        return Err(EqDynamicsError::OutOfRange {
            field: "freq_hz",
            detail: format!("must satisfy 0 < freq_hz < {nyquist_limit} (0.495 * fs), got {freq}"),
        });
    }
    let q = validate_positive_nonzero("q", band.q, MIN_Q, MAX_Q)?;
    let gain_db = validate_range("gain_db", band.gain_db, MIN_EQ_GAIN_DB, MAX_EQ_GAIN_DB)?;

    match band.topology {
        EqTopology::ZdfSvf => design_svf(sample_rate_hz, band.band_type, freq, q, gain_db),
        EqTopology::BiquadDf2t => design_biquad(sample_rate_hz, band.band_type, freq, q, gain_db),
    }
}

/// Verify Jury stability triangle (`|a2| < 1`, `1 + a1 + a2 > 0`, `1 - a1 + a2 > 0`)
/// and return exact maximum discrete pole magnitude `max(|p1|, |p2|) < 1.0`.
pub(crate) fn verify_biquad_poles(a1: f64, a2: f64) -> Result<f64, EqDynamicsError> {
    if !a1.is_finite() || !a2.is_finite() {
        return Err(EqDynamicsError::UnstableFilter {
            detail: "non-finite denominator coefficients".to_string(),
        });
    }
    if a2.abs() >= 1.0 || (1.0 + a1 + a2) <= 0.0 || (1.0 - a1 + a2) <= 0.0 {
        return Err(EqDynamicsError::UnstableFilter {
            detail: format!("Jury stability triangle violated (a1={a1}, a2={a2})"),
        });
    }
    let disc = a1 * a1 - 4.0 * a2;
    let max_radius = if disc < 0.0 {
        if a2 < 0.0 {
            return Err(EqDynamicsError::UnstableFilter {
                detail: "negative a2 with negative discriminant".to_string(),
            });
        }
        a2.sqrt()
    } else {
        (a1.abs() + disc.sqrt()) * 0.5
    };
    if !max_radius.is_finite() || max_radius >= 1.0 {
        return Err(EqDynamicsError::UnstableFilter {
            detail: format!("pole radius {max_radius} >= 1.0"),
        });
    }
    Ok(max_radius)
}

fn design_svf(
    fs: f64,
    band_type: EqBandType,
    freq_hz: f64,
    q: f64,
    gain_db: f64,
) -> Result<DesignedCoeffs, EqDynamicsError> {
    let g0 = (PI * freq_hz / fs).tan();
    let amp = 10.0_f64.powf(gain_db / 40.0);
    if !g0.is_finite() || g0 <= 0.0 || !amp.is_finite() || amp <= 0.0 {
        return Err(EqDynamicsError::UnstableFilter {
            detail: "non-finite or non-positive SVF warp/gain".to_string(),
        });
    }

    let (g, k, m0, m1, m2) = match band_type {
        EqBandType::Lpf => (g0, 1.0 / q, 0.0, 0.0, 1.0),
        EqBandType::Hpf => {
            let k = 1.0 / q;
            (g0, k, 1.0, -k, -1.0)
        }
        EqBandType::Bandpass => {
            let k = 1.0 / q;
            (g0, k, 0.0, k, 0.0)
        }
        EqBandType::Notch => {
            let k = 1.0 / q;
            (g0, k, 1.0, -k, 0.0)
        }
        EqBandType::Peaking => {
            let k = 1.0 / (q * amp);
            (g0, k, 1.0, k * (amp * amp - 1.0), 0.0)
        }
        EqBandType::LowShelf => {
            let k = 1.0 / q;
            (
                g0 / amp.sqrt(),
                k,
                1.0,
                k * (amp - 1.0),
                amp * amp - 1.0,
            )
        }
        EqBandType::HighShelf => {
            let k = 1.0 / q;
            (
                g0 * amp.sqrt(),
                k,
                amp * amp,
                k * (1.0 - amp) * amp,
                1.0 - amp * amp,
            )
        }
    };

    let d0 = 1.0 + g * (g + k);
    if !d0.is_finite() || d0 <= 0.0 {
        return Err(EqDynamicsError::UnstableFilter {
            detail: "SVF denominator non-positive".to_string(),
        });
    }
    let a1 = 1.0 / d0;
    let a2 = g * a1;
    let a3 = g * a2;

    // Equivalent discrete denominator `1 + a1_eq z^-1 + a2_eq z^-2` via bilinear s -> (1/g)*(1-z^-1)/(1+z^-1).
    let a1_eq = (2.0 * (g * g - 1.0)) / d0;
    let a2_eq = (1.0 - k * g + g * g) / d0;
    let max_pole_radius = verify_biquad_poles(a1_eq, a2_eq)?;

    Ok(DesignedCoeffs::Svf(SvFCoeffs {
        a1,
        a2,
        a3,
        m0,
        m1,
        m2,
        max_pole_radius,
    }))
}

fn design_biquad(
    fs: f64,
    band_type: EqBandType,
    freq_hz: f64,
    q: f64,
    gain_db: f64,
) -> Result<DesignedCoeffs, EqDynamicsError> {
    let w0 = (2.0 * PI * freq_hz) / fs;
    let cos_w0 = w0.cos();
    let sin_w0 = w0.sin();
    let alpha = sin_w0 / (2.0 * q);
    let amp = 10.0_f64.powf(gain_db / 40.0);
    if !alpha.is_finite() || !amp.is_finite() || amp <= 0.0 {
        return Err(EqDynamicsError::UnstableFilter {
            detail: "non-finite RBJ biquad design parameters".to_string(),
        });
    }

    let (b0, b1, b2, a0, a1, a2) = match band_type {
        EqBandType::Lpf => (
            (1.0 - cos_w0) * 0.5,
            1.0 - cos_w0,
            (1.0 - cos_w0) * 0.5,
            1.0 + alpha,
            -2.0 * cos_w0,
            1.0 - alpha,
        ),
        EqBandType::Hpf => (
            (1.0 + cos_w0) * 0.5,
            -(1.0 + cos_w0),
            (1.0 + cos_w0) * 0.5,
            1.0 + alpha,
            -2.0 * cos_w0,
            1.0 - alpha,
        ),
        EqBandType::Bandpass => (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos_w0, 1.0 - alpha),
        EqBandType::Notch => (
            1.0,
            -2.0 * cos_w0,
            1.0,
            1.0 + alpha,
            -2.0 * cos_w0,
            1.0 - alpha,
        ),
        EqBandType::Peaking => (
            1.0 + alpha * amp,
            -2.0 * cos_w0,
            1.0 - alpha * amp,
            1.0 + alpha / amp,
            -2.0 * cos_w0,
            1.0 - alpha / amp,
        ),
        EqBandType::LowShelf => {
            let two_sqrt_a_alpha = 2.0 * amp.sqrt() * alpha;
            (
                amp * ((amp + 1.0) - (amp - 1.0) * cos_w0 + two_sqrt_a_alpha),
                2.0 * amp * ((amp - 1.0) - (amp + 1.0) * cos_w0),
                amp * ((amp + 1.0) - (amp - 1.0) * cos_w0 - two_sqrt_a_alpha),
                (amp + 1.0) + (amp - 1.0) * cos_w0 + two_sqrt_a_alpha,
                -2.0 * ((amp - 1.0) + (amp + 1.0) * cos_w0),
                (amp + 1.0) + (amp - 1.0) * cos_w0 - two_sqrt_a_alpha,
            )
        }
        EqBandType::HighShelf => {
            let two_sqrt_a_alpha = 2.0 * amp.sqrt() * alpha;
            (
                amp * ((amp + 1.0) + (amp - 1.0) * cos_w0 + two_sqrt_a_alpha),
                -2.0 * amp * ((amp - 1.0) + (amp + 1.0) * cos_w0),
                amp * ((amp + 1.0) + (amp - 1.0) * cos_w0 - two_sqrt_a_alpha),
                (amp + 1.0) - (amp - 1.0) * cos_w0 + two_sqrt_a_alpha,
                2.0 * ((amp - 1.0) - (amp + 1.0) * cos_w0),
                (amp + 1.0) - (amp - 1.0) * cos_w0 - two_sqrt_a_alpha,
            )
        }
    };

    if !a0.is_finite() || a0 == 0.0 {
        return Err(EqDynamicsError::ZeroDivision { field: "a0" });
    }
    let inv_a0 = 1.0 / a0;
    let b0n = b0 * inv_a0;
    let b1n = b1 * inv_a0;
    let b2n = b2 * inv_a0;
    let a1n = a1 * inv_a0;
    let a2n = a2 * inv_a0;
    if !b0n.is_finite() || !b1n.is_finite() || !b2n.is_finite() {
        return Err(EqDynamicsError::UnstableFilter {
            detail: "non-finite biquad numerator coefficients".to_string(),
        });
    }
    let max_pole_radius = verify_biquad_poles(a1n, a2n)?;
    Ok(DesignedCoeffs::Biquad(BiquadCoeffs {
        b0: b0n,
        b1: b1n,
        b2: b2n,
        a1: a1n,
        a2: a2n,
        max_pole_radius,
    }))
}
