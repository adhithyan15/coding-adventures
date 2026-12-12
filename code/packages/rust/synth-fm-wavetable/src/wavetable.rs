//! Band-Limited Mip-Mapped Wavetable Synthesis Engine.
//!
//! Implements:
//! - Multi-frame wavetable banks (`1..=64` frames, power-of-two `64..=4096` samples),
//! - Load-time iterative radix-2 Cooley-Tukey FFT/IFFT generating an octave-band
//!   harmonic-truncated mip-map pyramid with zero runtime FFT or heap allocation,
//! - C^0 octave-continuous Nyquist-safe mip selection and 2D morphing (`wt_pos` +
//!   `Linear` or `CubicHermite` 4-point phase interpolation),
//! - Multi-voice unison (`1..=8`) with symmetric detune and constant-power stereo spread,
//! - Casio CZ-style phase distortion, O(1) sinusoidal wavefolder, and 1-pole spectral tilt.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use crate::error::{
    convex_mix, flush_denormal, validate_bipolar, validate_range, validate_sample_rate,
    validate_unit, SynthError, DEFAULT_FRAME_LEN, MAX_FRAMES, MAX_FRAME_LEN, MAX_UNISON,
    MAX_UNISON_DETUNE_CENTS, MAX_WAVEFOLD_DRIVE, MAX_WAVETABLE_SAMPLE, MIN_FRAME_LEN,
};

/// Sample-axis wavetable interpolation mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleInterpolation {
    Linear,
    CubicHermite,
}

/// Iterative in-place radix-2 Cooley-Tukey FFT (`n` must be a power of two).
fn fft_radix2(re: &mut [f64], im: &mut [f64], inverse: bool) {
    let n = re.len();
    debug_assert!(n.is_power_of_two() && im.len() == n);

    // Bit-reversal permutation
    let mut j = 0_usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while (j & bit) != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    // Iterative butterfly stages
    let sign = if inverse { 1.0 } else { -1.0 };
    let mut len = 2_usize;
    while len <= n {
        let half = len >> 1;
        let angle = sign * TAU / (len as f64);
        let wlen_re = angle.cos();
        let wlen_im = angle.sin();

        let mut start = 0_usize;
        while start < n {
            let mut w_re = 1.0_f64;
            let mut w_im = 0.0_f64;
            for k in 0..half {
                let u_idx = start + k;
                let v_idx = u_idx + half;
                let u_re = re[u_idx];
                let u_im = im[u_idx];
                let v_re = re[v_idx] * w_re - im[v_idx] * w_im;
                let v_im = re[v_idx] * w_im + im[v_idx] * w_re;

                re[u_idx] = u_re + v_re;
                im[u_idx] = u_im + v_im;
                re[v_idx] = u_re - v_re;
                im[v_idx] = u_im - v_im;

                let next_w_re = w_re * wlen_re - w_im * wlen_im;
                w_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_w_re;
            }
            start += len;
        }
        len <<= 1;
    }

    if inverse {
        let inv_n = 1.0 / (n as f64);
        for i in 0..n {
            re[i] *= inv_n;
            im[i] *= inv_n;
        }
    }
}

/// Precomputed band-limited mip-mapped wavetable bank.
#[derive(Debug, Clone, PartialEq)]
pub struct WavetableBank {
    num_frames: usize,
    frame_len: usize,
    frame_mask: usize,
    num_levels: usize,
    mip_k_max: Vec<usize>,
    /// Contiguous `[level][frame][sample]` storage (`num_levels * num_frames * frame_len`).
    mip_tables: Vec<f64>,
}

impl WavetableBank {
    /// Build a mip-mapped wavetable bank from raw time-domain frames.
    ///
    /// Enforces `1 <= frames.len() <= MAX_FRAMES (64)`, `frame_len` power-of-two in
    /// `[MIN_FRAME_LEN (64), MAX_FRAME_LEN (4096)]`, identical frame lengths, and finite samples.
    pub fn from_frames(frames: Vec<Vec<f64>>) -> Result<Self, SynthError> {
        let num_frames = frames.len();
        if num_frames == 0 || num_frames > MAX_FRAMES {
            return Err(SynthError::InvalidWavetable(
                "frame count must be in 1..=64",
            ));
        }

        let frame_len = frames[0].len();
        if !(MIN_FRAME_LEN..=MAX_FRAME_LEN).contains(&frame_len) || !frame_len.is_power_of_two() {
            return Err(SynthError::InvalidWavetable(
                "frame_len must be a power of two in 64..=4096",
            ));
        }

        for frame in &frames {
            if frame.len() != frame_len {
                return Err(SynthError::InvalidWavetable(
                    "all wavetable frames must have identical length",
                ));
            }
            for &s in frame {
                if !s.is_finite() {
                    return Err(SynthError::NonFiniteInput("wavetable_sample"));
                }
                if s.abs() > MAX_WAVETABLE_SAMPLE {
                    return Err(SynthError::InvalidWavetable(
                        "wavetable sample magnitude exceeds MAX_WAVETABLE_SAMPLE",
                    ));
                }
            }
        }

        let mut mip_k_max = Vec::new();
        let mut k = frame_len / 2;
        while k >= 1 {
            mip_k_max.push(k);
            if k == 1 {
                break;
            }
            k >>= 1;
        }
        let num_levels = mip_k_max.len();
        let total_samples = num_levels
            .checked_mul(num_frames)
            .and_then(|v| v.checked_mul(frame_len))
            .ok_or(SynthError::InvalidWavetable("wavetable storage overflow"))?;

        let mut mip_tables = vec![0.0_f64; total_samples];
        let mut base_re = vec![0.0_f64; frame_len];
        let mut base_im = vec![0.0_f64; frame_len];
        let mut work_re = vec![0.0_f64; frame_len];
        let mut work_im = vec![0.0_f64; frame_len];

        for (frame_idx, frame) in frames.iter().enumerate() {
            for i in 0..frame_len {
                base_re[i] = flush_denormal(frame[i]);
                base_im[i] = 0.0;
            }
            fft_radix2(&mut base_re, &mut base_im, false);

            for (lvl_idx, &k_max) in mip_k_max.iter().enumerate() {
                work_re.fill(0.0);
                work_im.fill(0.0);

                // Preserve DC bin (0) and Nyquist bin (only at full-bandwidth level 0).
                work_re[0] = base_re[0];
                work_im[0] = base_im[0];

                let taper_start = if k_max >= 8 { (k_max * 7) / 8 } else { k_max + 1 };
                for bin in 1..=k_max {
                    let gain = if bin >= frame_len / 2 {
                        // Nyquist bin only kept at level 0
                        if lvl_idx == 0 {
                            1.0
                        } else {
                            0.0
                        }
                    } else if bin >= taper_start {
                        let span = (k_max - taper_start + 1) as f64;
                        let pos = (bin - taper_start) as f64 / span;
                        0.5 * (1.0 + (PI * pos).cos())
                    } else {
                        1.0
                    };

                    work_re[bin] = base_re[bin] * gain;
                    work_im[bin] = base_im[bin] * gain;
                    let mirror = frame_len - bin;
                    if mirror != bin {
                        work_re[mirror] = base_re[mirror] * gain;
                        work_im[mirror] = base_im[mirror] * gain;
                    }
                }

                fft_radix2(&mut work_re, &mut work_im, true);

                let offset = (lvl_idx * num_frames + frame_idx) * frame_len;
                for i in 0..frame_len {
                    if !work_re[i].is_finite() || !work_im[i].is_finite() {
                        return Err(SynthError::NonFiniteOutput);
                    }
                    mip_tables[offset + i] = flush_denormal(work_re[i]);
                }
            }
        }

        Ok(Self {
            num_frames,
            frame_len,
            frame_mask: frame_len - 1,
            num_levels,
            mip_k_max,
            mip_tables,
        })
    }

    /// Construct the default 4-frame bank: Sine -> Triangle -> Sawtooth -> Square.
    pub fn basic_shapes(frame_len: usize) -> Result<Self, SynthError> {
        if !(MIN_FRAME_LEN..=MAX_FRAME_LEN).contains(&frame_len) || !frame_len.is_power_of_two() {
            return Err(SynthError::InvalidWavetable(
                "frame_len must be a power of two in 64..=4096",
            ));
        }
        let n = frame_len as f64;
        let mut sine = Vec::with_capacity(frame_len);
        let mut tri = Vec::with_capacity(frame_len);
        let mut saw = Vec::with_capacity(frame_len);
        let mut square = Vec::with_capacity(frame_len);

        for i in 0..frame_len {
            let p = (i as f64) / n;
            sine.push((p * TAU).sin());
            tri.push(if p < 0.25 {
                4.0 * p
            } else if p < 0.75 {
                2.0 - 4.0 * p
            } else {
                4.0 * p - 4.0
            });
            saw.push(2.0 * p - 1.0);
            square.push(if p < 0.5 { 1.0 } else { -1.0 });
        }
        Self::from_frames(vec![sine, tri, saw, square])
    }

    /// Construct a multi-frame PWM duty-cycle sweep bank (`num_frames in 1..=64`).
    pub fn pwm_sweep(num_frames: usize, frame_len: usize) -> Result<Self, SynthError> {
        if num_frames == 0 || num_frames > MAX_FRAMES {
            return Err(SynthError::InvalidWavetable(
                "frame count must be in 1..=64",
            ));
        }
        if !(MIN_FRAME_LEN..=MAX_FRAME_LEN).contains(&frame_len) || !frame_len.is_power_of_two() {
            return Err(SynthError::InvalidWavetable(
                "frame_len must be a power of two in 64..=4096",
            ));
        }
        let mut frames = Vec::with_capacity(num_frames);
        for f in 0..num_frames {
            let t = if num_frames == 1 {
                0.0
            } else {
                (f as f64) / ((num_frames - 1) as f64)
            };
            let duty = 0.5 - 0.45 * t;
            let mut frame = Vec::with_capacity(frame_len);
            for i in 0..frame_len {
                let p = (i as f64) / (frame_len as f64);
                frame.push(if p < duty { 1.0 } else { -1.0 });
            }
            frames.push(frame);
        }
        Self::from_frames(frames)
    }

    /// Construct an evolving harmonic additive morph bank (`num_frames in 1..=64`).
    pub fn harmonic_morph(num_frames: usize, frame_len: usize) -> Result<Self, SynthError> {
        if num_frames == 0 || num_frames > MAX_FRAMES {
            return Err(SynthError::InvalidWavetable(
                "frame count must be in 1..=64",
            ));
        }
        if !(MIN_FRAME_LEN..=MAX_FRAME_LEN).contains(&frame_len) || !frame_len.is_power_of_two() {
            return Err(SynthError::InvalidWavetable(
                "frame_len must be a power of two in 64..=4096",
            ));
        }
        let max_h = (frame_len / 4).min(32);
        let mut frames = Vec::with_capacity(num_frames);
        for f in 0..num_frames {
            let morph = if num_frames == 1 {
                0.0
            } else {
                (f as f64) / ((num_frames - 1) as f64)
            };
            let active_h = 1.0 + morph * ((max_h - 1) as f64);
            let mut frame = vec![0.0_f64; frame_len];
            let mut norm = 0.0_f64;
            for h in 1..=max_h {
                let weight = (active_h + 1.0 - (h as f64)).clamp(0.0, 1.0) / (h as f64);
                if weight > 0.0 {
                    norm += weight;
                    for (i, sample) in frame.iter_mut().enumerate() {
                        let p = (i as f64) / (frame_len as f64);
                        *sample += weight * (TAU * (h as f64) * p).sin();
                    }
                }
            }
            if norm > 0.0 {
                for sample in &mut frame {
                    *sample /= norm;
                }
            }
            frames.push(frame);
        }
        Self::from_frames(frames)
    }

    /// Number of wavetable frames (`1..=64`).
    #[must_use]
    pub const fn num_frames(&self) -> usize {
        self.num_frames
    }

    /// Length of each wavetable frame (`64..=4096`, power of two).
    #[must_use]
    pub const fn frame_len(&self) -> usize {
        self.frame_len
    }

    /// Number of precomputed mip levels.
    #[must_use]
    pub const fn num_levels(&self) -> usize {
        self.num_levels
    }

    /// Maximum harmonic retained in mip level `level`.
    #[must_use]
    pub fn level_max_harmonic(&self, level: usize) -> Option<usize> {
        self.mip_k_max.get(level).copied()
    }

    /// Read raw sample from precomputed mip level `level` and `frame_idx` (allocation-free).
    #[inline]
    pub fn read_mip_sample(&self, level: usize, frame_idx: usize, sample_idx: usize) -> f64 {
        let lvl = level.min(self.num_levels - 1);
        let frm = frame_idx.min(self.num_frames - 1);
        let idx = sample_idx & self.frame_mask;
        self.mip_tables[(lvl * self.num_frames + frm) * self.frame_len + idx]
    }

    #[inline]
    fn sample_frame_phase(
        &self,
        level: usize,
        frame_idx: usize,
        phase: f64,
        interp: SampleInterpolation,
    ) -> f64 {
        let pos = phase.rem_euclid(1.0) * (self.frame_len as f64);
        let i0 = (pos.floor() as usize) & self.frame_mask;
        let t = pos - pos.floor();
        let base = (level * self.num_frames + frame_idx) * self.frame_len;

        match interp {
            SampleInterpolation::Linear => {
                let i1 = (i0 + 1) & self.frame_mask;
                let y0 = self.mip_tables[base + i0];
                let y1 = self.mip_tables[base + i1];
                convex_mix(y0, y1, t)
            }
            SampleInterpolation::CubicHermite => {
                let im1 = (i0 + self.frame_len - 1) & self.frame_mask;
                let i1 = (i0 + 1) & self.frame_mask;
                let i2 = (i0 + 2) & self.frame_mask;
                let ym1 = self.mip_tables[base + im1];
                let y0 = self.mip_tables[base + i0];
                let y1 = self.mip_tables[base + i1];
                let y2 = self.mip_tables[base + i2];

                let c0 = y0;
                let c1 = 0.5 * (y1 - ym1);
                let c2 = ym1 - 2.5 * y0 + 2.0 * y1 - 0.5 * y2;
                let c3 = 0.5 * (y2 - ym1) + 1.5 * (y0 - y1);
                flush_denormal(((c3 * t + c2) * t + c1) * t + c0)
            }
        }
    }

    /// Evaluate the band-limited mip-mapped wavetable at `(wt_pos, phase)` for `freq_hz`
    /// at `sample_rate_hz` with zero heap allocations.
    pub fn sample_bandlimited(
        &self,
        wt_pos: f64,
        phase: f64,
        freq_hz: f64,
        sample_rate_hz: f64,
        interp: SampleInterpolation,
    ) -> f64 {
        if !freq_hz.is_finite()
            || !sample_rate_hz.is_finite()
            || freq_hz <= 0.0
            || sample_rate_hz <= 0.0
            || freq_hz >= 0.495 * sample_rate_hz
        {
            return 0.0;
        }

        let nyquist_k = (0.49 * sample_rate_hz / freq_hz).max(1.0);
        let mut chosen_lvl = self.num_levels - 1;
        for (lvl_idx, &k_max) in self.mip_k_max.iter().enumerate() {
            if (k_max as f64) <= nyquist_k {
                chosen_lvl = lvl_idx;
                break;
            }
        }

        let wt_clamped = if wt_pos.is_finite() {
            wt_pos.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let f_pos = wt_clamped * ((self.num_frames - 1) as f64);
        let f0 = f_pos.floor() as usize;
        let f1 = (f0 + 1).min(self.num_frames - 1);
        let f_frac = f_pos - (f0 as f64);

        let eval_level = |lvl: usize| -> f64 {
            let s0 = self.sample_frame_phase(lvl, f0, phase, interp);
            if f1 == f0 || f_frac == 0.0 {
                s0
            } else {
                let s1 = self.sample_frame_phase(lvl, f1, phase, interp);
                convex_mix(s0, s1, f_frac)
            }
        };

        let s_fine = eval_level(chosen_lvl);
        if chosen_lvl + 1 < self.num_levels {
            let k_lvl = self.mip_k_max[chosen_lvl] as f64;
            let alpha = (nyquist_k / k_lvl - 1.0).clamp(0.0, 1.0);
            let s_coarse = eval_level(chosen_lvl + 1);
            convex_mix(s_coarse, s_fine, alpha)
        } else {
            s_fine
        }
    }
}

/// Configuration for the wavetable oscillator + unison + shapers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WavetableConfig {
    /// Frame morph position (`0.0..=1.0`).
    pub wt_pos: f64,
    /// Sample interpolation kernel.
    pub interpolation: SampleInterpolation,
    /// Number of unison voices (`1..=8`).
    pub unison_voices: usize,
    /// Symmetric unison detune spread in cents (`0.0..=100.0`).
    pub unison_detune_cents: f64,
    /// Stereo spread across unison voices (`0.0..=1.0`).
    pub stereo_spread: f64,
    /// Casio CZ-style phase distortion amount (`0.0..=1.0`).
    pub phase_distortion: f64,
    /// Sinusoidal wavefolder drive (`1.0..=16.0`).
    pub wavefold_drive: f64,
    /// Wet mix of wavefolder (`0.0..=1.0`).
    pub wavefold_mix: f64,
    /// Spectral tilt (`-1.0` dark / low-pass .. `0.0` flat .. `+1.0` bright / high-pass).
    pub spectral_tilt: f64,
}

impl Default for WavetableConfig {
    fn default() -> Self {
        Self {
            wt_pos: 0.35,
            interpolation: SampleInterpolation::CubicHermite,
            unison_voices: 1,
            unison_detune_cents: 12.0,
            stereo_spread: 0.5,
            phase_distortion: 0.0,
            wavefold_drive: 1.0,
            wavefold_mix: 0.0,
            spectral_tilt: 0.0,
        }
    }
}

impl WavetableConfig {
    /// Validate all wavetable oscillator and shaper parameters.
    pub fn validate(&self) -> Result<(), SynthError> {
        validate_unit("wt_pos", self.wt_pos)?;
        if self.unison_voices == 0 || self.unison_voices > MAX_UNISON {
            return Err(SynthError::InvalidParameter("unison_voices"));
        }
        validate_range(
            "unison_detune_cents",
            self.unison_detune_cents,
            0.0,
            MAX_UNISON_DETUNE_CENTS,
        )?;
        validate_unit("stereo_spread", self.stereo_spread)?;
        validate_unit("phase_distortion", self.phase_distortion)?;
        validate_range(
            "wavefold_drive",
            self.wavefold_drive,
            1.0,
            MAX_WAVEFOLD_DRIVE,
        )?;
        validate_unit("wavefold_mix", self.wavefold_mix)?;
        validate_bipolar("spectral_tilt", self.spectral_tilt)?;
        Ok(())
    }
}

/// Apply Casio CZ-style continuous phase distortion in `[0.0, 1.0)`.
#[inline]
pub fn warp_phase_distortion(phase: f64, pd_amount: f64) -> f64 {
    let p_rem = if phase.is_finite() {
        phase.rem_euclid(1.0)
    } else {
        0.0
    };
    let p = if p_rem.is_finite() && p_rem != 0.0 {
        p_rem
    } else {
        0.0
    };
    let pd = if pd_amount.is_finite() {
        pd_amount.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if pd == 0.0 {
        return p;
    }
    let pivot = 0.5 - 0.45 * pd;
    let out = if p < pivot {
        0.5 * (p / pivot)
    } else {
        0.5 + 0.5 * ((p - pivot) / (1.0 - pivot))
    };
    if out == 0.0 {
        0.0
    } else {
        out
    }
}

/// Apply O(1) bounded sinusoidal wavefolder.
#[inline]
pub fn apply_wavefolder(x: f64, drive: f64, mix: f64) -> f64 {
    let xc = if x.is_finite() {
        x.clamp(-4.0, 4.0)
    } else {
        0.0
    };
    let m = if mix.is_finite() {
        mix.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if m == 0.0 {
        return flush_denormal(xc);
    }
    let d = if drive.is_finite() {
        drive.clamp(1.0, MAX_WAVEFOLD_DRIVE)
    } else {
        1.0
    };
    let folded = (xc * d * FRAC_PI_2).sin();
    convex_mix(xc, folded, m)
}

/// Per-voice wavetable oscillator state (zero heap allocations).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WavetableVoiceState {
    sample_rate_hz: f64,
    phases: [f64; MAX_UNISON],
    tilt_lp_l: f64,
    tilt_lp_r: f64,
    tilt_alpha: f64,
}

impl WavetableVoiceState {
    /// Construct an idle wavetable voice state at `sample_rate_hz`.
    pub fn new(sample_rate_hz: f64) -> Result<Self, SynthError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let tilt_alpha = Self::compute_tilt_alpha(sr);
        Ok(Self {
            sample_rate_hz: sr,
            phases: [0.0; MAX_UNISON],
            tilt_lp_l: 0.0,
            tilt_lp_r: 0.0,
            tilt_alpha,
        })
    }

    #[inline]
    fn compute_tilt_alpha(sr: f64) -> f64 {
        // 1 kHz crossover pole bounded strictly in (0, 1)
        let w = (TAU * 1_000.0 / sr).clamp(1.0e-4, 1.5);
        (1.0 - (-w).exp()).clamp(1.0e-6, 0.999)
    }

    /// Update sample rate without heap allocation.
    pub fn set_sample_rate(&mut self, sample_rate_hz: f64) -> Result<(), SynthError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        self.sample_rate_hz = sr;
        self.tilt_alpha = Self::compute_tilt_alpha(sr);
        Ok(())
    }

    /// Trigger note-on with deterministic spread initial phases across unison voices.
    pub fn note_on(&mut self, unison_voices: usize) {
        let n = unison_voices.clamp(1, MAX_UNISON);
        for (i, phase) in self.phases.iter_mut().enumerate() {
            *phase = if n == 1 {
                0.0
            } else {
                (i as f64) / (n as f64)
            };
        }
        self.tilt_lp_l = 0.0;
        self.tilt_lp_r = 0.0;
    }

    /// Reset all unison phases and filter states.
    pub fn reset(&mut self) {
        self.phases = [0.0; MAX_UNISON];
        self.tilt_lp_l = 0.0;
        self.tilt_lp_r = 0.0;
    }

    /// Render one stereo `(left, right)` wavetable sample with unison, phase distortion,
    /// wavefolder, and spectral tilt (zero heap allocations).
    pub fn process_sample(
        &mut self,
        bank: &WavetableBank,
        cfg: &WavetableConfig,
        note_hz: f64,
        wt_pos_offset: f64,
    ) -> (f64, f64) {
        let sr = self.sample_rate_hz;
        let base_hz = if note_hz.is_finite() && note_hz > 0.0 {
            note_hz
        } else {
            0.0
        };
        let n_uni = cfg.unison_voices.clamp(1, MAX_UNISON);
        let wt_pos = (cfg.wt_pos + if wt_pos_offset.is_finite() { wt_pos_offset } else { 0.0 })
            .clamp(0.0, 1.0);
        let spread = cfg.stereo_spread.clamp(0.0, 1.0);
        let detune_cents = cfg.unison_detune_cents.clamp(0.0, MAX_UNISON_DETUNE_CENTS);

        let mut sum_l = 0.0_f64;
        let mut sum_r = 0.0_f64;

        for (u, phase_slot) in self.phases.iter_mut().enumerate().take(n_uni) {
            let norm_offset = if n_uni == 1 {
                0.0
            } else {
                (u as f64) / ((n_uni - 1) as f64) - 0.5
            };
            let cents = norm_offset * detune_cents;
            let freq_u = base_hz * 2.0_f64.powf(cents / 1200.0);

            let phase_u = *phase_slot;
            let warped_phase = warp_phase_distortion(phase_u, cfg.phase_distortion);
            let raw = bank.sample_bandlimited(
                wt_pos,
                warped_phase,
                freq_u,
                sr,
                cfg.interpolation,
            );
            let shaped = apply_wavefolder(raw, cfg.wavefold_drive, cfg.wavefold_mix);

            let phase_inc = if freq_u.is_finite() && freq_u > 0.0 && freq_u < 0.495 * sr {
                freq_u / sr
            } else {
                0.0
            };
            let next_p = (phase_u + phase_inc).rem_euclid(1.0);
            *phase_slot = if next_p.is_finite() { next_p } else { 0.0 };

            // Equal-power stereo panning across [-1, 1] * spread
            let pan = (norm_offset * 2.0 * spread).clamp(-1.0, 1.0);
            let theta = (pan + 1.0) * 0.25 * PI;
            let gain_l = theta.cos();
            let gain_r = theta.sin();

            sum_l += shaped * gain_l;
            sum_r += shaped * gain_r;
        }

        // Normalize by unison count so coherent peaks remain strictly bounded.
        let norm_uni = 1.0 / (n_uni as f64);
        let mono_norm = if n_uni == 1 { std::f64::consts::SQRT_2 } else { 1.0 };
        let pre_l = flush_denormal(sum_l * norm_uni * mono_norm);
        let pre_r = flush_denormal(sum_r * norm_uni * mono_norm);

        let tilt = cfg.spectral_tilt.clamp(-1.0, 1.0);
        if tilt == 0.0 {
            return (pre_l, pre_r);
        }

        let a = self.tilt_alpha;
        self.tilt_lp_l = flush_denormal(self.tilt_lp_l + a * (pre_l - self.tilt_lp_l));
        self.tilt_lp_r = flush_denormal(self.tilt_lp_r + a * (pre_r - self.tilt_lp_r));

        let hp_l = pre_l - self.tilt_lp_l;
        let hp_r = pre_r - self.tilt_lp_r;

        let out_l = flush_denormal(pre_l + tilt * (hp_l - self.tilt_lp_l) * 0.5);
        let out_r = flush_denormal(pre_r + tilt * (hp_r - self.tilt_lp_r) * 0.5);
        (out_l, out_r)
    }
}

/// Default frame length re-export for convenience.
pub const fn default_frame_len() -> usize {
    DEFAULT_FRAME_LEN
}
