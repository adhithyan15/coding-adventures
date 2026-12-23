//! Automatic Plugin Delay Compensation (PDC) helpers, bounded multichannel
//! [`DelayLine`] ring buffers, and [`DryWetAligner`] phase-alignment utilities
//! (`AUD08`).
//!
//! ```text
//!   Dry branch (latency = D_dry) ──► DelayLine(max - D_dry) ──┐
//!                                                             ├──► (1 - mix)*dry + mix*wet
//!   Wet branch (latency = D_wet) ──► DelayLine(max - D_wet) ──┘
//!                                      all branches arrive at max(D_dry, D_wet)
//! ```
//!
//! Every buffer size is computed with checked `u64` / `usize` arithmetic,
//! enforced against [`MAX_LATENCY_SAMPLES`] and [`MAX_ALLOC_BYTES`], and every
//! block pass charges `&mut WorkBudget` upfront and per sample.

use crate::budget::WorkBudget;
use crate::error::{
    canonicalize_f64, checked_alloc_bytes, validate_channel_count, AllocTracker, RoutingError,
    MAX_GAIN, MAX_LATENCY_SAMPLES, MAX_RENDER_BLOCK_FRAMES, MAX_SAMPLE_AMPLITUDE,
};
use crate::warrant_ops::compute_branch_delay_u64;

/// Compute a safe staging/ring buffer frame capacity (`delay_samples + block_frames`)
/// with checked `u64` -> `usize` conversion (**CWE-190 / CWE-400**).
pub fn compute_delay_buffer_frames(
    delay_samples: u64,
    block_frames: u64,
) -> Result<usize, RoutingError> {
    if delay_samples > MAX_LATENCY_SAMPLES {
        return Err(RoutingError::LimitExceeded {
            limit: "MAX_LATENCY_SAMPLES",
            actual: delay_samples,
            max: MAX_LATENCY_SAMPLES,
        });
    }
    if block_frames > MAX_RENDER_BLOCK_FRAMES as u64 {
        return Err(RoutingError::LimitExceeded {
            limit: "MAX_RENDER_BLOCK_FRAMES",
            actual: block_frames,
            max: MAX_RENDER_BLOCK_FRAMES as u64,
        });
    }
    let total = delay_samples
        .checked_add(block_frames)
        .ok_or(RoutingError::ArithmeticOverflow {
            context: "delay buffer frames",
        })?;
    usize::try_from(total).map_err(|_| RoutingError::ArithmeticOverflow {
        context: "delay buffer frames usize",
    })
}

/// Multichannel sample-accurate delay compensation ring buffer.
///
/// When `delay_samples == 0`, the delay line allocates zero heap memory and acts
/// as an exact pass-through (still validating and FTZ-canonicalizing samples).
#[derive(Debug, Clone, PartialEq)]
pub struct DelayLine {
    channels: usize,
    delay_samples: usize,
    write_pos: usize,
    /// Interleaved-by-channel planar ring buffer `[channel * delay_samples + frame]`.
    buffer: Vec<f64>,
    allocated_bytes: usize,
}

impl DelayLine {
    /// Construct a [`DelayLine`] without an external [`AllocTracker`].
    pub fn new(channels: usize, delay_samples: u64) -> Result<Self, RoutingError> {
        Self::build(channels, delay_samples, None)
    }

    /// Construct a [`DelayLine`], reserving its buffer bytes in `alloc`.
    pub fn new_tracked(
        channels: usize,
        delay_samples: u64,
        alloc: &mut AllocTracker,
    ) -> Result<Self, RoutingError> {
        Self::build(channels, delay_samples, Some(alloc))
    }

    fn build(
        channels: usize,
        delay_samples: u64,
        alloc: Option<&mut AllocTracker>,
    ) -> Result<Self, RoutingError> {
        let channels = validate_channel_count(channels)?;
        if delay_samples > MAX_LATENCY_SAMPLES {
            return Err(RoutingError::LimitExceeded {
                limit: "MAX_LATENCY_SAMPLES",
                actual: delay_samples,
                max: MAX_LATENCY_SAMPLES,
            });
        }
        let delay_usize =
            usize::try_from(delay_samples).map_err(|_| RoutingError::ArithmeticOverflow {
                context: "delay_samples usize",
            })?;
        let elem_count =
            channels
                .checked_mul(delay_usize)
                .ok_or(RoutingError::ArithmeticOverflow {
                    context: "delay line sample count",
                })?;
        let bytes = checked_alloc_bytes(
            elem_count,
            std::mem::size_of::<f64>(),
            "delay line buffer",
        )?;
        if let Some(tracker) = alloc {
            tracker.reserve(bytes)?;
        }
        Ok(Self {
            channels,
            delay_samples: delay_usize,
            write_pos: 0,
            buffer: vec![0.0; elem_count],
            allocated_bytes: bytes,
        })
    }

    /// Configured audio channel count (`1..=MAX_CHANNELS`).
    #[inline]
    pub const fn channels(&self) -> usize {
        self.channels
    }

    /// Configured delay compensation length in samples (`0..=MAX_LATENCY_SAMPLES`).
    #[inline]
    pub const fn delay_samples(&self) -> usize {
        self.delay_samples
    }

    /// Heap bytes owned by this delay line's ring buffer.
    #[inline]
    pub const fn allocated_bytes(&self) -> usize {
        self.allocated_bytes
    }

    /// Release tracked allocation bytes when discarding a tracked [`DelayLine`].
    pub fn release_tracked(&mut self, alloc: &mut AllocTracker) {
        alloc.release(self.allocated_bytes);
        self.allocated_bytes = 0;
        self.delay_samples = 0;
        self.write_pos = 0;
        self.buffer = Vec::new();
    }

    /// Zero the delay buffer and reset the ring cursor to `0`.
    pub fn reset(&mut self) {
        self.buffer.fill(0.0);
        self.write_pos = 0;
    }

    /// Process a multichannel block through the delay line atomically.
    ///
    /// - Validates frame count `<= MAX_RENDER_BLOCK_FRAMES`, channel counts,
    ///   and slice lengths upfront.
    /// - Checks upfront `WorkBudget` availability before scanning samples.
    /// - Rejects `NaN` / `±Inf` / `|x| > MAX_SAMPLE_AMPLITUDE` before mutating
    ///   the ring buffer or caller `output` slices, while keeping spent
    ///   `WorkBudget` permanently deducted.
    pub fn process_block(
        &mut self,
        input: &[&[f64]],
        output: &mut [&mut [f64]],
        budget: &mut WorkBudget,
    ) -> Result<(), RoutingError> {
        if input.len() != self.channels || output.len() != self.channels {
            return Err(RoutingError::InvalidParameter {
                field: "channels",
                reason: format!(
                    "expected {} channels, got input={} output={}",
                    self.channels,
                    input.len(),
                    output.len()
                ),
            });
        }
        let frames = input[0].len();
        if frames > MAX_RENDER_BLOCK_FRAMES {
            return Err(RoutingError::LimitExceeded {
                limit: "MAX_RENDER_BLOCK_FRAMES",
                actual: frames as u64,
                max: MAX_RENDER_BLOCK_FRAMES as u64,
            });
        }
        for ch in 0..self.channels {
            if input[ch].len() != frames || output[ch].len() != frames {
                return Err(RoutingError::InvalidParameter {
                    field: "frames",
                    reason: format!("channel {ch} slice length mismatch (expected {frames})"),
                });
            }
        }

        let work_units = ((frames as u64)
            .checked_mul(self.channels as u64)
            .ok_or(RoutingError::ArithmeticOverflow {
                context: "delay block work units",
            })?)
        .max(1);
        budget.check_available(work_units)?;

        if frames == 0 {
            budget.charge(1)?;
            return Ok(());
        }

        // Pass 1: validate every sample and permanently charge WorkBudget
        // before mutating ring state or caller output buffers.
        for ch_slice in input.iter().take(self.channels) {
            for &s in *ch_slice {
                budget.charge(1)?;
                let _ = canonicalize_f64("sample", s, MAX_SAMPLE_AMPLITUDE)?;
            }
        }

        // Pass 2: all samples are verified finite and bounded; apply delay.
        if self.delay_samples == 0 {
            for ch in 0..self.channels {
                for f in 0..frames {
                    let s = canonicalize_f64("sample", input[ch][f], MAX_SAMPLE_AMPLITUDE)?;
                    output[ch][f] = s;
                }
            }
            return Ok(());
        }

        let d = self.delay_samples;
        let mut pos = self.write_pos;
        for f in 0..frames {
            for ch in 0..self.channels {
                let idx = ch * d + pos;
                let delayed = self.buffer[idx];
                let clean = canonicalize_f64("sample", input[ch][f], MAX_SAMPLE_AMPLITUDE)?;
                self.buffer[idx] = clean;
                output[ch][f] = delayed;
            }
            pos += 1;
            if pos == d {
                pos = 0;
            }
        }
        self.write_pos = pos;
        Ok(())
    }
}

/// Exact dry/wet latency compensation parameters in samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DryWetAlignment {
    /// Delay samples required on the dry path (`aligned_latency - dry_latency`).
    pub dry_delay_samples: u64,
    /// Delay samples required on the wet path (`aligned_latency - wet_latency`).
    pub wet_delay_samples: u64,
    /// Common aligned output latency (`max(dry_latency, wet_latency)`).
    pub aligned_latency_samples: u64,
}

/// Compute exact phase-alignment delay lengths for parallel dry and wet paths.
pub fn compute_dry_wet_alignment(
    dry_latency_samples: u64,
    wet_latency_samples: u64,
) -> Result<DryWetAlignment, RoutingError> {
    if dry_latency_samples > MAX_LATENCY_SAMPLES {
        return Err(RoutingError::LimitExceeded {
            limit: "MAX_LATENCY_SAMPLES",
            actual: dry_latency_samples,
            max: MAX_LATENCY_SAMPLES,
        });
    }
    if wet_latency_samples > MAX_LATENCY_SAMPLES {
        return Err(RoutingError::LimitExceeded {
            limit: "MAX_LATENCY_SAMPLES",
            actual: wet_latency_samples,
            max: MAX_LATENCY_SAMPLES,
        });
    }
    let aligned = dry_latency_samples.max(wet_latency_samples);
    let dry_comp = compute_branch_delay_u64(aligned, dry_latency_samples, 0)?;
    let wet_comp = compute_branch_delay_u64(aligned, wet_latency_samples, 0)?;
    Ok(DryWetAlignment {
        dry_delay_samples: dry_comp.branch_delay,
        wet_delay_samples: wet_comp.branch_delay,
        aligned_latency_samples: aligned,
    })
}

/// Stateful phase-aligned dry/wet parallel mixer using bounded [`DelayLine`]s.
#[derive(Debug, Clone, PartialEq)]
pub struct DryWetAligner {
    alignment: DryWetAlignment,
    dry_line: DelayLine,
    wet_line: DelayLine,
}

impl DryWetAligner {
    /// Construct a [`DryWetAligner`] for `channels` and given dry/wet latencies.
    pub fn new(
        channels: usize,
        dry_latency_samples: u64,
        wet_latency_samples: u64,
    ) -> Result<Self, RoutingError> {
        let alignment = compute_dry_wet_alignment(dry_latency_samples, wet_latency_samples)?;
        let dry_line = DelayLine::new(channels, alignment.dry_delay_samples)?;
        let wet_line = DelayLine::new(channels, alignment.wet_delay_samples)?;
        Ok(Self {
            alignment,
            dry_line,
            wet_line,
        })
    }

    /// Construct a [`DryWetAligner`] whose delay buffers are tracked in `alloc`.
    pub fn new_tracked(
        channels: usize,
        dry_latency_samples: u64,
        wet_latency_samples: u64,
        alloc: &mut AllocTracker,
    ) -> Result<Self, RoutingError> {
        let alignment = compute_dry_wet_alignment(dry_latency_samples, wet_latency_samples)?;
        let mut dry_line = DelayLine::new_tracked(channels, alignment.dry_delay_samples, alloc)?;
        let wet_line = match DelayLine::new_tracked(channels, alignment.wet_delay_samples, alloc) {
            Ok(line) => line,
            Err(err) => {
                dry_line.release_tracked(alloc);
                return Err(err);
            }
        };
        Ok(Self {
            alignment,
            dry_line,
            wet_line,
        })
    }

    /// Computed [`DryWetAlignment`] parameters.
    #[inline]
    pub const fn alignment(&self) -> DryWetAlignment {
        self.alignment
    }

    /// Reset both internal delay lines to silence.
    pub fn reset(&mut self) {
        self.dry_line.reset();
        self.wet_line.reset();
    }

    /// Align `dry` and `wet` multichannel blocks and blend with `wet_mix` in `[0.0, 1.0]`.
    pub fn mix_blocks(
        &mut self,
        dry: &[&[f64]],
        wet: &[&[f64]],
        wet_mix: f64,
        output: &mut [&mut [f64]],
        budget: &mut WorkBudget,
    ) -> Result<(), RoutingError> {
        let mix = canonicalize_f64("wet_mix", wet_mix, MAX_GAIN)?;
        if !(0.0..=1.0).contains(&mix) {
            return Err(RoutingError::InvalidParameter {
                field: "wet_mix",
                reason: format!("wet_mix must lie in [0.0, 1.0], got {wet_mix}"),
            });
        }
        let channels = self.dry_line.channels();
        if dry.len() != channels || wet.len() != channels || output.len() != channels {
            return Err(RoutingError::InvalidParameter {
                field: "channels",
                reason: format!("expected {channels} channels across dry/wet/output"),
            });
        }
        let frames = dry[0].len();
        if frames > MAX_RENDER_BLOCK_FRAMES {
            return Err(RoutingError::LimitExceeded {
                limit: "MAX_RENDER_BLOCK_FRAMES",
                actual: frames as u64,
                max: MAX_RENDER_BLOCK_FRAMES as u64,
            });
        }
        for ch in 0..channels {
            if dry[ch].len() != frames || wet[ch].len() != frames || output[ch].len() != frames {
                return Err(RoutingError::InvalidParameter {
                    field: "frames",
                    reason: format!("channel {ch} slice length mismatch (expected {frames})"),
                });
            }
        }

        let per_pass_work = ((frames as u64)
            .checked_mul(channels as u64)
            .ok_or(RoutingError::ArithmeticOverflow {
                context: "dry/wet mix work units",
            })?)
        .max(1);
        let total_work = per_pass_work
            .checked_mul(3)
            .ok_or(RoutingError::ArithmeticOverflow {
                context: "dry/wet total work units",
            })?;
        budget.check_available(total_work)?;

        if frames == 0 {
            budget.charge(total_work)?;
            return Ok(());
        }

        // Validate all dry and wet inputs first so any NaN/Inf error leaves
        // internal ring state and caller `output` completely unmodified.
        for ch in 0..channels {
            for f in 0..frames {
                budget.charge(1)?;
                let _ = canonicalize_f64("dry_sample", dry[ch][f], MAX_SAMPLE_AMPLITUDE)?;
                let _ = canonicalize_f64("wet_sample", wet[ch][f], MAX_SAMPLE_AMPLITUDE)?;
            }
        }

        let mut dry_tmp = vec![vec![0.0_f64; frames]; channels];
        let mut wet_tmp = vec![vec![0.0_f64; frames]; channels];
        {
            let mut dry_refs: Vec<&mut [f64]> = dry_tmp.iter_mut().map(Vec::as_mut_slice).collect();
            self.dry_line.process_block(dry, &mut dry_refs, budget)?;
        }
        {
            let mut wet_refs: Vec<&mut [f64]> = wet_tmp.iter_mut().map(Vec::as_mut_slice).collect();
            self.wet_line.process_block(wet, &mut wet_refs, budget)?;
        }

        let dry_mix = 1.0 - mix;
        for ch in 0..channels {
            for f in 0..frames {
                let mixed = dry_mix * dry_tmp[ch][f] + mix * wet_tmp[ch][f];
                if !mixed.is_finite() {
                    return Err(RoutingError::InvalidParameter {
                        field: "mixed_sample",
                        reason: format!("non-finite mixed output: {mixed}"),
                    });
                }
                let clamped = mixed.clamp(-MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE);
                output[ch][f] =
                    canonicalize_f64("mixed_sample", clamped, MAX_SAMPLE_AMPLITUDE)?;
            }
        }
        Ok(())
    }
}
