//! Uniformly Partitioned FFT Overlap-Save Convolution Reverb (`AUD05`).
//!
//! Uses `dsp_fft::{rfft_scalar, irfft_scalar}` (`N_fft = 2 * block_size`) for
//! `O(N log N)` partitioned frequency-domain convolution with zero naive
//! `O(N^2)` inner time-domain loops:
//!
//! - `MAX_IR_SAMPLES = 960_000`
//! - `MAX_PARTITIONS = 512`
//! - `block_size` power of two in `[64, 4096]`
//! - `wet_dry in [0.0, 1.0]`
//! - `ir_gain_norm: bool` (L2 energy normalization when enabled)
//!
//! Supports arbitrary frame lengths (including non-multiples of `block_size`)
//! with zero algorithmic latency via non-destructive tail evaluation, and
//! commits state atomically on `process_block`.

use std::sync::Arc;

use dsp_fft::{irfft_scalar, rfft_scalar};

use crate::error::{
    begin_block_budget, canonicalize_sample, flush_denormal_unchecked, validate_channels,
    validate_mutable_block_samples, validate_mutable_block_shape, validate_range, validate_sample,
    validate_sample_rate, MasteringError, WorkBudget, MAX_WORK_BUDGET,
};

/// Maximum supported impulse-response length in samples (`960,000` = 20 s at 48 kHz) (**CWE-400**).
pub const MAX_IR_SAMPLES: usize = 960_000;

/// Maximum number of uniform FFT partitions (**CWE-400**).
pub const MAX_PARTITIONS: usize = 512;

/// Minimum convolution block size in samples (power of two).
pub const MIN_CONVOLVER_BLOCK_SIZE: usize = 64;

/// Maximum convolution block size in samples (power of two).
pub const MAX_CONVOLVER_BLOCK_SIZE: usize = 4_096;

/// Configuration for [`ConvolutionReverb`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConvolutionConfig {
    /// Partition block size (must be a power of two in `[64, 4096]`).
    pub block_size: usize,
    /// Wet/dry mix in `[0.0, 1.0]` (`0.0` = dry only, `1.0` = 100% wet).
    pub wet_dry: f64,
    /// When `true`, scales each IR channel by `1 / sqrt(sum(h^2))` when non-zero.
    pub ir_gain_norm: bool,
}

impl Default for ConvolutionConfig {
    fn default() -> Self {
        Self {
            block_size: 1_024,
            wet_dry: 0.35,
            ir_gain_norm: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct IrBank {
    block_size: usize,
    fft_size: usize,
    half_len: usize,
    num_partitions: usize,
    ir_len: usize,
    /// `[ir_channel][partition][2 * (block_size + 1)]`
    spectra: Vec<Vec<Vec<f32>>>,
    /// Per-IR-channel L2 scale factor applied during partitioning.
    scales: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq)]
struct ChannelConvolverState {
    /// Sliding 2B input buffer (`[prev_B, cur_B]`).
    input_buf: Vec<f32>,
    /// Number of new samples currently filled in `input_buf[block_size..2*block_size]`.
    fill_pos: usize,
    /// Frequency-domain delay line (`num_partitions` spectra of length `2 * (block_size + 1)`).
    fdl: Vec<Vec<f32>>,
    /// Current write cursor into `fdl`.
    fdl_head: usize,
}

impl ChannelConvolverState {
    fn new(block_size: usize, half_len: usize, num_partitions: usize) -> Self {
        Self {
            input_buf: vec![0.0_f32; block_size * 2],
            fill_pos: 0,
            fdl: vec![vec![0.0_f32; half_len]; num_partitions],
            fdl_head: 0,
        }
    }

    fn reset(&mut self) {
        self.input_buf.fill(0.0);
        self.fill_pos = 0;
        for slot in &mut self.fdl {
            slot.fill(0.0);
        }
        self.fdl_head = 0;
    }
}

type FdlSlotBackup = Vec<Vec<(usize, Vec<f32>)>>;

/// Uniformly Partitioned FFT Overlap-Save Convolution Reverb (`AUD05`).
#[derive(Debug, Clone, PartialEq)]
pub struct ConvolutionReverb {
    sample_rate_hz: f64,
    channels: usize,
    config: ConvolutionConfig,
    ir_bank: Arc<IrBank>,
    channel_states: Vec<ChannelConvolverState>,
}

impl ConvolutionReverb {
    /// Construct a validated [`ConvolutionReverb`] from a 1-channel (mono, broadcast
    /// to all `channels`) or `channels`-channel impulse response, enforcing [`WorkBudget::default_max()`].
    pub fn new(
        sample_rate_hz: f64,
        channels: usize,
        impulse_response: &[&[f64]],
        config: ConvolutionConfig,
    ) -> Result<Self, MasteringError> {
        let mut budget = WorkBudget::default_max();
        Self::new_with_budget(sample_rate_hz, channels, impulse_response, config, &mut budget)
    }

    /// Construct a validated [`ConvolutionReverb`] against an explicit [`WorkBudget`],
    /// checking IR FFT initialization work upfront before scanning samples or allocating spectra.
    pub fn new_with_budget(
        sample_rate_hz: f64,
        channels: usize,
        impulse_response: &[&[f64]],
        config: ConvolutionConfig,
        budget: &mut WorkBudget,
    ) -> Result<Self, MasteringError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        let ch = validate_channels(channels)?;
        let valid_cfg = validate_convolution_config(config)?;

        if impulse_response.is_empty() {
            return Err(MasteringError::ZeroDimension {
                field: "impulse_response",
            });
        }
        if impulse_response.len() != 1 && impulse_response.len() != ch {
            return Err(MasteringError::ShapeMismatch {
                detail: format!(
                    "expected 1 (mono) or {ch} IR channels, got {}",
                    impulse_response.len()
                ),
            });
        }

        let ir_len = impulse_response[0].len();
        if ir_len == 0 {
            return Err(MasteringError::ZeroDimension { field: "ir_len" });
        }
        if ir_len > MAX_IR_SAMPLES {
            return Err(MasteringError::LimitExceeded {
                limit: "MAX_IR_SAMPLES",
                actual: ir_len,
                max: MAX_IR_SAMPLES,
            });
        }
        for (idx, ir_ch) in impulse_response.iter().enumerate() {
            if ir_ch.len() != ir_len {
                return Err(MasteringError::ShapeMismatch {
                    detail: format!(
                        "IR channel {idx} length {} does not match channel 0 length {ir_len}",
                        ir_ch.len()
                    ),
                });
            }
        }

        let b = valid_cfg.block_size;
        let num_partitions = ir_len.div_ceil(b);
        if num_partitions > MAX_PARTITIONS {
            return Err(MasteringError::LimitExceeded {
                limit: "MAX_PARTITIONS",
                actual: num_partitions,
                max: MAX_PARTITIONS,
            });
        }

        let fft_size = b * 2;
        let ir_ch_count = impulse_response.len() as u64;
        let init_fft_per_part = (fft_size as u64) * (fft_size.ilog2() as u64);
        let init_sample_scan = ir_ch_count
            .checked_mul(ir_len as u64)
            .ok_or(MasteringError::CheckedOverflow {
                field: "ir_ch * ir_len",
            })?;
        let init_fft_work = ir_ch_count
            .checked_mul(num_partitions as u64)
            .and_then(|v| v.checked_mul(init_fft_per_part))
            .ok_or(MasteringError::CheckedOverflow {
                field: "ir fft init work",
            })?;
        let total_init_est = init_sample_scan
            .checked_add(init_fft_work)
            .ok_or(MasteringError::CheckedOverflow {
                field: "convolver init total work",
            })?;
        if total_init_est > MAX_WORK_BUDGET || total_init_est > budget.remaining() {
            let cap = budget.remaining().min(MAX_WORK_BUDGET);
            return Err(MasteringError::WorkBudgetExceeded {
                requested: total_init_est,
                remaining: cap,
                limit: budget.limit(),
            });
        }
        let mut local_budget = *budget;
        local_budget.charge(init_sample_scan)?;

        for ir_ch in impulse_response {
            for &s in *ir_ch {
                let _ = validate_sample(s)?;
            }
        }

        let half_bins = fft_size / 2 + 1;
        let half_len = half_bins * 2;

        let mut spectra = Vec::with_capacity(impulse_response.len());
        let mut scales = Vec::with_capacity(impulse_response.len());
        let mut time_pad = vec![0.0_f32; fft_size];

        for ir_ch in impulse_response {
            let scale = if valid_cfg.ir_gain_norm {
                let mut energy = 0.0_f64;
                for &s in *ir_ch {
                    let clean = flush_denormal_unchecked(s);
                    energy += clean * clean;
                }
                if energy > 0.0 && energy.is_finite() {
                    1.0 / energy.sqrt()
                } else {
                    0.0
                }
            } else {
                1.0
            };
            if !scale.is_finite() {
                return Err(MasteringError::NonFiniteOutput);
            }
            scales.push(scale);

            let mut ch_parts = Vec::with_capacity(num_partitions);
            for p in 0..num_partitions {
                local_budget.charge(init_fft_per_part)?;
                time_pad.fill(0.0);
                let start = p * b;
                let end = (start + b).min(ir_len);
                for (dst, &src) in time_pad.iter_mut().zip(&ir_ch[start..end]) {
                    *dst = (flush_denormal_unchecked(src) * scale) as f32;
                }
                let spec = rfft_scalar(&time_pad).map_err(|e| MasteringError::UpstreamError {
                    source: e.to_string(),
                })?;
                ch_parts.push(spec);
            }
            spectra.push(ch_parts);
        }

        let ir_bank = Arc::new(IrBank {
            block_size: b,
            fft_size,
            half_len,
            num_partitions,
            ir_len,
            spectra,
            scales,
        });
        let channel_states = (0..ch)
            .map(|_| ChannelConvolverState::new(b, half_len, num_partitions))
            .collect();

        *budget = local_budget;
        Ok(Self {
            sample_rate_hz: sr,
            channels: ch,
            config: valid_cfg,
            ir_bank,
            channel_states,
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

    /// Current validated configuration.
    #[inline]
    pub fn config(&self) -> ConvolutionConfig {
        self.config
    }

    /// Number of uniform FFT partitions (`1..=MAX_PARTITIONS`).
    #[inline]
    pub fn num_partitions(&self) -> usize {
        self.ir_bank.num_partitions
    }

    /// Impulse-response length in samples (`1..=MAX_IR_SAMPLES`).
    #[inline]
    pub fn ir_len(&self) -> usize {
        self.ir_bank.ir_len
    }

    /// Applied IR gain normalization factor for IR channel `idx`.
    pub fn ir_scale(&self, idx: usize) -> Option<f64> {
        self.ir_bank.scales.get(idx).copied()
    }

    /// Atomically update `wet_dry` mix (`[0.0, 1.0]`).
    pub fn set_wet_dry(&mut self, wet_dry: f64) -> Result<(), MasteringError> {
        self.config.wet_dry = validate_range("wet_dry", wet_dry, 0.0, 1.0)?;
        Ok(())
    }

    /// Reset all frequency delay lines and overlap buffers without reallocating.
    pub fn reset(&mut self) {
        for st in &mut self.channel_states {
            st.reset();
        }
    }

    /// Convolve planar audio slices in-place using `O(N log N)` uniformly
    /// partitioned overlap-save FFTs, with upfront work-budget accounting and
    /// atomic error rollback.
    pub fn process_block(&mut self, channels: &mut [&mut [f64]]) -> Result<(), MasteringError> {
        let mut budget = WorkBudget::default_max();
        self.process_block_with_budget(channels, &mut budget)
    }

    /// Convolve planar audio slices in-place against an explicit [`WorkBudget`].
    pub fn process_block_with_budget(
        &mut self,
        channels: &mut [&mut [f64]],
        budget: &mut WorkBudget,
    ) -> Result<(), MasteringError> {
        let frames = validate_mutable_block_shape(self.channels, channels)?;
        if frames == 0 {
            return Ok(());
        }

        let b = self.ir_bank.block_size;
        let fft_size = self.ir_bank.fft_size;
        let bins = (b + 1) as u64;
        let fft_work = 2 * (fft_size as u64) * (fft_size.ilog2() as u64);
        let num_parts = self.ir_bank.num_partitions;
        let num_ch = self.channels;

        let mut total_passes: u64 = 0;
        let mut max_ch_passes: u64 = 0;
        for st in &self.channel_states {
            let total_fill = st
                .fill_pos
                .checked_add(frames)
                .ok_or(MasteringError::CheckedOverflow {
                    field: "fill_pos + frames",
                })?;
            let passes = ((total_fill / b) + usize::from(!total_fill.is_multiple_of(b))) as u64;
            max_ch_passes = max_ch_passes.max(passes);
            total_passes = total_passes
                .checked_add(passes)
                .ok_or(MasteringError::CheckedOverflow {
                    field: "convolver passes",
                })?;
        }

        let upfront = (num_ch as u64)
            .checked_mul(frames as u64)
            .ok_or(MasteringError::CheckedOverflow {
                field: "channels * frames",
            })?;
        let per_pass = (num_parts as u64)
            .checked_mul(bins)
            .and_then(|v| v.checked_add(fft_work))
            .ok_or(MasteringError::CheckedOverflow {
                field: "convolver pass work",
            })?;
        let inner_work_est = total_passes
            .checked_mul(per_pass)
            .ok_or(MasteringError::CheckedOverflow {
                field: "convolver inner work",
            })?;
        let total_est = upfront
            .checked_add(inner_work_est)
            .ok_or(MasteringError::CheckedOverflow {
                field: "convolver total work",
            })?;
        if total_est > budget.remaining() {
            return Err(MasteringError::WorkBudgetExceeded {
                requested: total_est,
                remaining: budget.remaining(),
                limit: budget.limit(),
            });
        }

        let mut local_budget = *budget;
        let _ = begin_block_budget(num_ch, frames, inner_work_est)?;
        local_budget.charge(upfront)?;
        validate_mutable_block_samples(channels)?;

        // Snapshot mutable channel states for atomic rollback without cloning IrBank.
        // For small single-block calls only the touched FDL slots are backed up; for
        // multi-block calls covering >= num_parts passes we snapshot channel_states once.
        let snapshot_full = max_ch_passes >= num_parts as u64;
        let full_backup = if snapshot_full {
            Some(self.channel_states.clone())
        } else {
            None
        };
        let mut slot_backups: FdlSlotBackup = if snapshot_full {
            Vec::new()
        } else {
            vec![Vec::with_capacity(max_ch_passes as usize); num_ch]
        };
        let meta_backups: Vec<(Vec<f32>, usize, usize)> = if snapshot_full {
            Vec::new()
        } else {
            self.channel_states
                .iter()
                .map(|s| (s.input_buf.clone(), s.fill_pos, s.fdl_head))
                .collect()
        };

        let mut staged_out: Vec<Vec<f64>> = vec![vec![0.0_f64; frames]; num_ch];
        let result = self.run_convolution_staged(
            channels,
            &mut staged_out,
            frames,
            &mut local_budget,
            if snapshot_full {
                None
            } else {
                Some(&mut slot_backups)
            },
        );

        match result {
            Ok(()) => {
                *budget = local_budget;
                for (dst, src) in channels.iter_mut().zip(staged_out.iter()) {
                    dst.copy_from_slice(src);
                }
                Ok(())
            }
            Err(e) => {
                if let Some(backup) = full_backup {
                    self.channel_states = backup;
                } else {
                    for (ch, (in_buf, fill_pos, fdl_head)) in meta_backups.into_iter().enumerate() {
                        let st = &mut self.channel_states[ch];
                        st.input_buf = in_buf;
                        st.fill_pos = fill_pos;
                        st.fdl_head = fdl_head;
                        for (slot_idx, old_vec) in slot_backups[ch].drain(..).rev() {
                            st.fdl[slot_idx] = old_vec;
                        }
                    }
                }
                Err(e)
            }
        }
    }

    fn run_convolution_staged(
        &mut self,
        dry_channels: &[&mut [f64]],
        staged_out: &mut [Vec<f64>],
        frames: usize,
        budget: &mut WorkBudget,
        mut slot_backups: Option<&mut FdlSlotBackup>,
    ) -> Result<(), MasteringError> {
        let b = self.ir_bank.block_size;
        let fft_size = self.ir_bank.fft_size;
        let bins = (b + 1) as u64;
        let fft_work = 2 * (fft_size as u64) * (fft_size.ilog2() as u64);
        let half_len = self.ir_bank.half_len;
        let num_parts = self.ir_bank.num_partitions;
        let wet_mix = self.config.wet_dry;
        let dry_mix = 1.0 - wet_mix;
        let mut accum_spec = vec![0.0_f32; half_len];

        for ch in 0..self.channels {
            let ir_ch_idx = if self.ir_bank.spectra.len() == 1 {
                0
            } else {
                ch
            };
            let ir_parts = &self.ir_bank.spectra[ir_ch_idx];
            let st = &mut self.channel_states[ch];
            let dry = &dry_channels[ch];
            let out = &mut staged_out[ch];

            let mut frame_idx = 0_usize;
            while frame_idx < frames {
                let take = (b - st.fill_pos).min(frames - frame_idx);
                for i in 0..take {
                    st.input_buf[b + st.fill_pos + i] =
                        flush_denormal_unchecked(dry[frame_idx + i]) as f32;
                }
                let start_in_block = st.fill_pos;
                st.fill_pos += take;

                if st.fill_pos == b {
                    budget.charge(fft_work)?;
                    let cur_spec = rfft_scalar(&st.input_buf).map_err(|e| {
                        MasteringError::UpstreamError {
                            source: e.to_string(),
                        }
                    })?;
                    if let Some(backups) = slot_backups.as_deref_mut() {
                        backups[ch].push((st.fdl_head, st.fdl[st.fdl_head].clone()));
                    }
                    st.fdl[st.fdl_head].copy_from_slice(&cur_spec);

                    accum_spec.fill(0.0);
                    for (p, ir_p) in ir_parts.iter().enumerate() {
                        budget.charge(bins)?;
                        let slot = (st.fdl_head + num_parts - p) % num_parts;
                        accumulate_complex_spectrum(&mut accum_spec, &st.fdl[slot], ir_p);
                    }

                    let y_full = irfft_scalar(&accum_spec, fft_size as u32).map_err(|e| {
                        MasteringError::UpstreamError {
                            source: e.to_string(),
                        }
                    })?;

                    for i in 0..take {
                        let wet = f64::from(y_full[b + start_in_block + i]);
                        let dry_s = flush_denormal_unchecked(dry[frame_idx + i]);
                        let mixed = dry_mix * dry_s + wet_mix * wet;
                        out[frame_idx + i] = canonicalize_sample(mixed)?;
                    }

                    // Shift overlap window [B..2B] -> [0..B] and advance FDL cursor.
                    st.input_buf.copy_within(b..fft_size, 0);
                    st.fill_pos = 0;
                    st.fdl_head = (st.fdl_head + 1) % num_parts;
                } else {
                    // Partial tail (< B samples at end of call): evaluate causally
                    // with zero-padded future samples without advancing permanent FDL state.
                    budget.charge(fft_work)?;
                    st.input_buf[b + st.fill_pos..fft_size].fill(0.0);
                    let cur_spec = rfft_scalar(&st.input_buf).map_err(|e| {
                        MasteringError::UpstreamError {
                            source: e.to_string(),
                        }
                    })?;

                    accum_spec.fill(0.0);
                    budget.charge(bins)?;
                    accumulate_complex_spectrum(&mut accum_spec, &cur_spec, &ir_parts[0]);
                    for (p, ir_p) in ir_parts.iter().enumerate().skip(1) {
                        budget.charge(bins)?;
                        let slot = (st.fdl_head + num_parts - p) % num_parts;
                        accumulate_complex_spectrum(&mut accum_spec, &st.fdl[slot], ir_p);
                    }

                    let y_full = irfft_scalar(&accum_spec, fft_size as u32).map_err(|e| {
                        MasteringError::UpstreamError {
                            source: e.to_string(),
                        }
                    })?;

                    for i in 0..take {
                        let wet = f64::from(y_full[b + start_in_block + i]);
                        let dry_s = flush_denormal_unchecked(dry[frame_idx + i]);
                        let mixed = dry_mix * dry_s + wet_mix * wet;
                        out[frame_idx + i] = canonicalize_sample(mixed)?;
                    }
                }

                frame_idx += take;
            }
        }
        Ok(())
    }
}

#[inline]
fn accumulate_complex_spectrum(accum: &mut [f32], x_spec: &[f32], h_spec: &[f32]) {
    debug_assert_eq!(accum.len(), x_spec.len());
    debug_assert_eq!(accum.len(), h_spec.len());
    let bins = accum.len() / 2;
    for k in 0..bins {
        let re_idx = 2 * k;
        let im_idx = re_idx + 1;
        let xr = x_spec[re_idx];
        let xi = x_spec[im_idx];
        let hr = h_spec[re_idx];
        let hi = h_spec[im_idx];
        accum[re_idx] += xr * hr - xi * hi;
        accum[im_idx] += xr * hi + xi * hr;
    }
}

fn validate_convolution_config(
    config: ConvolutionConfig,
) -> Result<ConvolutionConfig, MasteringError> {
    let b = config.block_size;
    if !(MIN_CONVOLVER_BLOCK_SIZE..=MAX_CONVOLVER_BLOCK_SIZE).contains(&b) || !b.is_power_of_two()
    {
        return Err(MasteringError::OutOfRange {
            field: "block_size",
            detail: format!(
                "block_size must be a power of two in [{MIN_CONVOLVER_BLOCK_SIZE}, {MAX_CONVOLVER_BLOCK_SIZE}], got {b}"
            ),
        });
    }
    let wet_dry = validate_range("wet_dry", config.wet_dry, 0.0, 1.0)?;
    Ok(ConvolutionConfig {
        block_size: b,
        wet_dry,
        ir_gain_norm: config.ir_gain_norm,
    })
}
