//! 6-Operator Phase Modulation (DX7-style FM) Synthesis Engine.
//!
//! Implements:
//! - All 32 classic DX7 routing algorithms (`1..=32`) as strict DAGs (`src > dst`),
//! - Validated custom `6x6` modulation matrix with per-operator self-feedback,
//! - Per-operator Ratio or Fixed-Hz tuning, cents detune, output level, modulation index,
//!   velocity sensitivity, key-rate scaling, and 5-stage/ADSR envelope,
//! - Self-feedback with clamped `|fb| <= 1.0` and 2-sample averaging filter
//!   `0.5 * (y[n-1] + y[n-2])` placing a spectral zero at Nyquist to suppress hunting,
//! - Finite `rem_euclid(TAU)` phase wrapping with zero `NaN` / `±Inf` / allocation.

use std::f64::consts::TAU;

use crate::envelope::{OperatorEnvelope, OperatorEnvelopeConfig};
use crate::error::{
    flush_denormal, validate_bipolar, validate_range, validate_sample_rate, validate_unit,
    SynthError, MAX_DETUNE_CENTS, MAX_DX7_ALGORITHMS, MAX_FEEDBACK, MAX_MOD_INDEX, MAX_OP_FIXED_HZ,
    MAX_OP_RATIO, NUM_OPERATORS,
};

/// Operator frequency tuning mode.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FreqMode {
    /// Harmonic/inharmonic multiplier relative to voice pitch (`0.0..=64.0`).
    Ratio(f64),
    /// Fixed frequency in Hz independent of MIDI note (`0.0..=190000.0`).
    FixedHz(f64),
}

impl Default for FreqMode {
    fn default() -> Self {
        Self::Ratio(1.0)
    }
}

impl FreqMode {
    /// Validate frequency mode parameters.
    pub fn validate(&self) -> Result<(), SynthError> {
        match *self {
            Self::Ratio(r) => {
                validate_range("op_ratio", r, 0.0, MAX_OP_RATIO)?;
            }
            Self::FixedHz(hz) => {
                validate_range("op_fixed_hz", hz, 0.0, MAX_OP_FIXED_HZ)?;
            }
        }
        Ok(())
    }
}

/// Configuration for one FM operator (`OP1..OP6`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FmOperatorConfig {
    /// Ratio or fixed-Hz frequency tuning.
    pub freq_mode: FreqMode,
    /// Fine detune in cents (`-1200.0..=1200.0`).
    pub detune_cents: f64,
    /// Operator output level (`0.0..=1.0`).
    pub level: f64,
    /// Phase modulation depth in radians when acting as a modulator (`0.0..=16.0`).
    pub mod_index: f64,
    /// Velocity sensitivity (`0.0..=1.0`; `0.0` = fixed, `1.0` = linear velocity scaling).
    pub velocity_sensitivity: f64,
    /// Key-rate scaling (`0.0..=1.0`; scales envelope rates with MIDI note height).
    pub key_rate_scaling: f64,
    /// 5-stage or ADSR operator amplitude envelope.
    pub envelope: OperatorEnvelopeConfig,
}

impl Default for FmOperatorConfig {
    fn default() -> Self {
        Self {
            freq_mode: FreqMode::Ratio(1.0),
            detune_cents: 0.0,
            level: 1.0,
            mod_index: 2.5,
            velocity_sensitivity: 0.5,
            key_rate_scaling: 0.25,
            envelope: OperatorEnvelopeConfig::default(),
        }
    }
}

impl FmOperatorConfig {
    /// Validate all operator parameters.
    pub fn validate(&self) -> Result<(), SynthError> {
        self.freq_mode.validate()?;
        validate_range(
            "detune_cents",
            self.detune_cents,
            -MAX_DETUNE_CENTS,
            MAX_DETUNE_CENTS,
        )?;
        validate_unit("op_level", self.level)?;
        validate_range("mod_index", self.mod_index, 0.0, MAX_MOD_INDEX)?;
        validate_unit("velocity_sensitivity", self.velocity_sensitivity)?;
        validate_unit("key_rate_scaling", self.key_rate_scaling)?;
        self.envelope.validate()?;
        Ok(())
    }
}

/// Custom `6x6` FM routing matrix (`matrix[dst][src]` in radians) and carrier output weights.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CustomFmRouting {
    /// Modulation weights `matrix[dst][src]` in `[-16.0, 16.0]` radians (`src -> dst`, `src != dst`).
    /// Diagonal entries `matrix[i][i]` are ignored in favor of `feedback[i]`.
    pub matrix: [[f64; NUM_OPERATORS]; NUM_OPERATORS],
    /// Carrier output mix weight per operator (`0.0..=1.0`).
    pub carrier_weights: [f64; NUM_OPERATORS],
    /// Per-operator self-feedback coefficient (`-1.0..=1.0`).
    pub feedback: [f64; NUM_OPERATORS],
}

impl Default for CustomFmRouting {
    fn default() -> Self {
        let mut matrix = [[0.0; NUM_OPERATORS]; NUM_OPERATORS];
        matrix[0][1] = 2.5;
        Self {
            matrix,
            carrier_weights: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            feedback: [0.0; NUM_OPERATORS],
        }
    }
}

impl CustomFmRouting {
    /// Validate custom matrix entries, carrier weights, and feedback bounds.
    pub fn validate(&self) -> Result<(), SynthError> {
        for (dst, row) in self.matrix.iter().enumerate() {
            for (src, &w) in row.iter().enumerate() {
                if dst != src {
                    validate_range("custom_mod_matrix", w, -MAX_MOD_INDEX, MAX_MOD_INDEX)?;
                } else {
                    validate_range("custom_mod_diag", w, -MAX_MOD_INDEX, MAX_MOD_INDEX)?;
                }
            }
        }
        for &cw in &self.carrier_weights {
            validate_unit("carrier_weight", cw)?;
        }
        for &fb in &self.feedback {
            validate_bipolar("custom_feedback", fb)?;
        }
        Ok(())
    }
}

/// FM routing selection: either a classic DX7 algorithm (`1..=32`) or a custom `6x6` matrix.
///
/// Kept unboxed so `FmPatchConfig` and `SynthConfig` remain `Copy` and stack-allocatable.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FmRouting {
    /// Classic DX7 routing algorithm (`1..=32`).
    Dx7(u8),
    /// User-defined `6x6` modulation matrix with per-operator feedback and carrier weights.
    Custom(CustomFmRouting),
}

impl Default for FmRouting {
    fn default() -> Self {
        Self::Dx7(1)
    }
}

impl FmRouting {
    /// Validate routing selection.
    pub fn validate(&self) -> Result<(), SynthError> {
        match self {
            Self::Dx7(id) => {
                if *id < 1 || *id > MAX_DX7_ALGORITHMS {
                    Err(SynthError::InvalidAlgorithm)
                } else {
                    Ok(())
                }
            }
            Self::Custom(custom) => custom.validate(),
        }
    }
}

/// Complete 6-operator FM patch configuration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FmPatchConfig {
    pub routing: FmRouting,
    /// Self-feedback coefficient for the active DX7 algorithm's feedback operator (`-1.0..=1.0`).
    pub feedback: f64,
    pub operators: [FmOperatorConfig; NUM_OPERATORS],
}

impl Default for FmPatchConfig {
    fn default() -> Self {
        let mut operators = [FmOperatorConfig::default(); NUM_OPERATORS];
        // Musical electric-piano / bell default on Algorithm 1:
        // Carriers: OP1 (idx 0) and OP3 (idx 2). Modulators: OP2->OP1, OP6->OP5->OP4->OP3.
        operators[0].level = 0.9;
        operators[1].freq_mode = FreqMode::Ratio(1.0);
        operators[1].mod_index = 2.2;
        operators[1].envelope = OperatorEnvelopeConfig::adsr(0.002, 0.35, 0.2, 0.25);

        operators[2].level = 0.7;
        operators[3].freq_mode = FreqMode::Ratio(2.0);
        operators[3].mod_index = 1.8;
        operators[3].envelope = OperatorEnvelopeConfig::adsr(0.002, 0.2, 0.1, 0.2);

        operators[4].freq_mode = FreqMode::Ratio(3.0);
        operators[4].level = 0.5;
        operators[4].mod_index = 1.2;
        operators[5].freq_mode = FreqMode::Ratio(7.0);
        operators[5].level = 0.4;
        operators[5].mod_index = 1.0;

        Self {
            routing: FmRouting::Dx7(1),
            feedback: 0.2,
            operators,
        }
    }
}

impl FmPatchConfig {
    /// Validate routing, feedback, and all 6 operators.
    pub fn validate(&self) -> Result<(), SynthError> {
        self.routing.validate()?;
        validate_range("fm_feedback", self.feedback, -MAX_FEEDBACK, MAX_FEEDBACK)?;
        for op in &self.operators {
            op.validate()?;
        }
        Ok(())
    }
}

/// Static topology descriptor for one classic DX7 algorithm (`0..32`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dx7Topology {
    /// Bitmask of carrier operators (`bit i = 1` => operator `i` sums to output).
    pub carriers_mask: u8,
    /// Bitmask of modulators feeding operator `dst`: `(mod_masks[dst] >> src) & 1`.
    pub mod_masks: [u8; NUM_OPERATORS],
    /// 0-indexed self-feedback operator (`0..6`).
    pub feedback_op: usize,
}

const fn op_bit(op_1_based: u8) -> u8 {
    1_u8 << (op_1_based - 1)
}

const fn build_dx7_topology(
    carriers: &[u8],
    edges: &[(u8, u8)],
    feedback_op_1_based: u8,
) -> Dx7Topology {
    let mut carriers_mask = 0_u8;
    let mut i = 0;
    while i < carriers.len() {
        carriers_mask |= op_bit(carriers[i]);
        i += 1;
    }

    let mut mod_masks = [0_u8; NUM_OPERATORS];
    let mut e = 0;
    while e < edges.len() {
        let (src, dst) = edges[e];
        mod_masks[(dst - 1) as usize] |= op_bit(src);
        e += 1;
    }

    Dx7Topology {
        carriers_mask,
        mod_masks,
        feedback_op: (feedback_op_1_based - 1) as usize,
    }
}

/// All 32 classic DX7 routing topologies (1-indexed via `dx7_topology(1..=32)`).
pub static DX7_TOPOLOGIES: [Dx7Topology; MAX_DX7_ALGORITHMS as usize] = [
    // 1: Carriers {1,3}, 6->5->4->3, 2->1, fb=6
    build_dx7_topology(&[1, 3], &[(6, 5), (5, 4), (4, 3), (2, 1)], 6),
    // 2: Carriers {1,3}, 6->5->4->3, 2->1, fb=2
    build_dx7_topology(&[1, 3], &[(6, 5), (5, 4), (4, 3), (2, 1)], 2),
    // 3: Carriers {1,4}, 6->5->4, 3->2->1, fb=6
    build_dx7_topology(&[1, 4], &[(6, 5), (5, 4), (3, 2), (2, 1)], 6),
    // 4: Carriers {1,4}, 6->5->4, 3->2->1, fb=4
    build_dx7_topology(&[1, 4], &[(6, 5), (5, 4), (3, 2), (2, 1)], 4),
    // 5: Carriers {1,3,5}, 6->5, 4->3, 2->1, fb=6
    build_dx7_topology(&[1, 3, 5], &[(6, 5), (4, 3), (2, 1)], 6),
    // 6: Carriers {1,3,5}, 6->5, 4->3, 2->1, fb=5
    build_dx7_topology(&[1, 3, 5], &[(6, 5), (4, 3), (2, 1)], 5),
    // 7: Carriers {1,3}, 6->5, 5->3, 4->3, 2->1, fb=6
    build_dx7_topology(&[1, 3], &[(6, 5), (5, 3), (4, 3), (2, 1)], 6),
    // 8: Carriers {1,3}, 6->5, 5->3, 4->3, 2->1, fb=4
    build_dx7_topology(&[1, 3], &[(6, 5), (5, 3), (4, 3), (2, 1)], 4),
    // 9: Carriers {1,3}, 6->5, 5->3, 4->3, 2->1, fb=2
    build_dx7_topology(&[1, 3], &[(6, 5), (5, 3), (4, 3), (2, 1)], 2),
    // 10: Carriers {1,4}, 6->4, 5->4, 3->2->1, fb=3
    build_dx7_topology(&[1, 4], &[(6, 4), (5, 4), (3, 2), (2, 1)], 3),
    // 11: Carriers {1,4}, 6->4, 5->4, 3->2->1, fb=6
    build_dx7_topology(&[1, 4], &[(6, 4), (5, 4), (3, 2), (2, 1)], 6),
    // 12: Carriers {1,3}, 6->3, 5->3, 4->3, 2->1, fb=2
    build_dx7_topology(&[1, 3], &[(6, 3), (5, 3), (4, 3), (2, 1)], 2),
    // 13: Carriers {1,3}, 6->3, 5->3, 4->3, 2->1, fb=6
    build_dx7_topology(&[1, 3], &[(6, 3), (5, 3), (4, 3), (2, 1)], 6),
    // 14: Carriers {1,3}, 6->4, 5->4, 4->3, 2->1, fb=6
    build_dx7_topology(&[1, 3], &[(6, 4), (5, 4), (4, 3), (2, 1)], 6),
    // 15: Carriers {1,3}, 6->4, 5->4, 4->3, 2->1, fb=2
    build_dx7_topology(&[1, 3], &[(6, 4), (5, 4), (4, 3), (2, 1)], 2),
    // 16: Carriers {1}, 6->5, 5->3, 4->3, 3->1, 2->1, fb=6
    build_dx7_topology(&[1], &[(6, 5), (5, 3), (4, 3), (3, 1), (2, 1)], 6),
    // 17: Carriers {1}, 6->5, 5->3, 4->3, 3->1, 2->1, fb=2
    build_dx7_topology(&[1], &[(6, 5), (5, 3), (4, 3), (3, 1), (2, 1)], 2),
    // 18: Carriers {1}, 6->5, 5->4, 4->3, 3->1, 2->1, fb=3
    build_dx7_topology(&[1], &[(6, 5), (5, 4), (4, 3), (3, 1), (2, 1)], 3),
    // 19: Carriers {1,4,5}, 6->5, 6->4, 3->2->1, fb=6
    build_dx7_topology(&[1, 4, 5], &[(6, 5), (6, 4), (3, 2), (2, 1)], 6),
    // 20: Carriers {1,2,4}, 6->4, 5->4, 3->2, 3->1, fb=3
    build_dx7_topology(&[1, 2, 4], &[(6, 4), (5, 4), (3, 2), (3, 1)], 3),
    // 21: Carriers {1,2,4,5}, 6->5, 6->4, 3->2, 3->1, fb=3
    build_dx7_topology(&[1, 2, 4, 5], &[(6, 5), (6, 4), (3, 2), (3, 1)], 3),
    // 22: Carriers {1,3,4,5}, 6->5, 6->4, 6->3, 2->1, fb=6
    build_dx7_topology(&[1, 3, 4, 5], &[(6, 5), (6, 4), (6, 3), (2, 1)], 6),
    // 23: Carriers {1,2,4,5}, 6->5, 6->4, 3->2, fb=6
    build_dx7_topology(&[1, 2, 4, 5], &[(6, 5), (6, 4), (3, 2)], 6),
    // 24: Carriers {1,2,3,4,5}, 6->5, 6->4, 6->3, fb=6
    build_dx7_topology(&[1, 2, 3, 4, 5], &[(6, 5), (6, 4), (6, 3)], 6),
    // 25: Carriers {1,2,3,4,5}, 6->5, 6->4, fb=6
    build_dx7_topology(&[1, 2, 3, 4, 5], &[(6, 5), (6, 4)], 6),
    // 26: Carriers {1,2,4}, 6->4, 5->4, 3->2, fb=6
    build_dx7_topology(&[1, 2, 4], &[(6, 4), (5, 4), (3, 2)], 6),
    // 27: Carriers {1,2,4}, 6->4, 5->4, 3->2, fb=3
    build_dx7_topology(&[1, 2, 4], &[(6, 4), (5, 4), (3, 2)], 3),
    // 28: Carriers {1,3,6}, 5->4, 4->3, 2->1, fb=5
    build_dx7_topology(&[1, 3, 6], &[(5, 4), (4, 3), (2, 1)], 5),
    // 29: Carriers {1,2,3,5}, 6->5, 4->3, fb=6
    build_dx7_topology(&[1, 2, 3, 5], &[(6, 5), (4, 3)], 6),
    // 30: Carriers {1,2,3,6}, 5->4, 4->3, fb=5
    build_dx7_topology(&[1, 2, 3, 6], &[(5, 4), (4, 3)], 5),
    // 31: Carriers {1,2,3,4,5}, 6->5, fb=6
    build_dx7_topology(&[1, 2, 3, 4, 5], &[(6, 5)], 6),
    // 32: Carriers {1,2,3,4,5,6}, additive, fb=6
    build_dx7_topology(&[1, 2, 3, 4, 5, 6], &[], 6),
];

/// Look up a validated DX7 topology (`1..=32`).
pub fn dx7_topology(algorithm_id: u8) -> Result<&'static Dx7Topology, SynthError> {
    if !(1..=MAX_DX7_ALGORITHMS).contains(&algorithm_id) {
        return Err(SynthError::InvalidAlgorithm);
    }
    Ok(&DX7_TOPOLOGIES[(algorithm_id - 1) as usize])
}

/// Runtime state of a single FM operator (zero heap allocations).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FmOperatorState {
    phase: f64,
    y_prev1: f64,
    y_prev2: f64,
    envelope: OperatorEnvelope,
}

impl FmOperatorState {
    /// Construct an idle operator state at `sample_rate_hz`.
    pub fn new(sample_rate_hz: f64, cfg: &FmOperatorConfig) -> Result<Self, SynthError> {
        Ok(Self {
            phase: 0.0,
            y_prev1: 0.0,
            y_prev2: 0.0,
            envelope: OperatorEnvelope::new(sample_rate_hz, cfg.envelope)?,
        })
    }

    fn reset(&mut self) {
        self.phase = 0.0;
        self.y_prev1 = 0.0;
        self.y_prev2 = 0.0;
        self.envelope.reset();
    }
}

/// Complete 6-operator FM / PM voice state (stack/inline friendly, zero allocations).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FmVoice {
    sample_rate_hz: f64,
    operators: [FmOperatorState; NUM_OPERATORS],
}

impl FmVoice {
    /// Construct an idle 6-operator FM voice validated against `patch` and `sample_rate_hz`.
    pub fn new(sample_rate_hz: f64, patch: &FmPatchConfig) -> Result<Self, SynthError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        patch.validate()?;
        let op0 = FmOperatorState::new(sr, &patch.operators[0])?;
        let op1 = FmOperatorState::new(sr, &patch.operators[1])?;
        let op2 = FmOperatorState::new(sr, &patch.operators[2])?;
        let op3 = FmOperatorState::new(sr, &patch.operators[3])?;
        let op4 = FmOperatorState::new(sr, &patch.operators[4])?;
        let op5 = FmOperatorState::new(sr, &patch.operators[5])?;
        Ok(Self {
            sample_rate_hz: sr,
            operators: [op0, op1, op2, op3, op4, op5],
        })
    }

    /// Update envelope configs and sample rate without reallocating.
    pub fn apply_patch(
        &mut self,
        sample_rate_hz: f64,
        patch: &FmPatchConfig,
    ) -> Result<(), SynthError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        patch.validate()?;
        self.sample_rate_hz = sr;
        for (i, op) in self.operators.iter_mut().enumerate() {
            op.envelope.set_sample_rate(sr)?;
            op.envelope.set_config(patch.operators[i].envelope)?;
        }
        Ok(())
    }

    /// Trigger note-on for all 6 operators with key-rate scaling.
    pub fn note_on(&mut self, midi_note: u8, patch: &FmPatchConfig) {
        let note = midi_note.min(127);
        for (i, op) in self.operators.iter_mut().enumerate() {
            op.phase = 0.0;
            op.y_prev1 = 0.0;
            op.y_prev2 = 0.0;
            let _ = op.envelope.set_config(patch.operators[i].envelope);
            op.envelope.trigger(note, patch.operators[i].key_rate_scaling);
        }
    }

    /// Trigger release across all 6 operator envelopes.
    pub fn note_off(&mut self) {
        for op in &mut self.operators {
            op.envelope.release();
        }
    }

    /// Reset all operator phases, feedback delays, and envelopes immediately.
    pub fn reset(&mut self) {
        for op in &mut self.operators {
            op.reset();
        }
    }

    /// Whether any carrier or operator envelope remains active.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.operators.iter().any(|op| op.envelope.is_active())
    }

    /// Maximum instantaneous weighted carrier envelope level in `[0.0, 1.0]`.
    #[must_use]
    pub fn carrier_envelope_level(&self, patch: &FmPatchConfig) -> f64 {
        let mut peak = 0.0_f64;
        match patch.routing {
            FmRouting::Dx7(alg_id) => {
                let topo = &DX7_TOPOLOGIES[(alg_id.clamp(1, MAX_DX7_ALGORITHMS) - 1) as usize];
                for (i, op) in self.operators.iter().enumerate() {
                    if (topo.carriers_mask & (1_u8 << i)) != 0 {
                        let lvl = op.envelope.current_level() * patch.operators[i].level;
                        peak = peak.max(lvl);
                    }
                }
            }
            FmRouting::Custom(ref custom) => {
                for (i, op) in self.operators.iter().enumerate() {
                    let cw = custom.carrier_weights[i].clamp(0.0, 1.0);
                    if cw > 0.0 {
                        let lvl = op.envelope.current_level() * patch.operators[i].level * cw;
                        peak = peak.max(lvl);
                    }
                }
            }
        }
        flush_denormal(peak).clamp(0.0, 1.0)
    }

    /// Render one sample of 6-operator PM/FM audio (zero heap allocations).
    ///
    /// `note_hz` is the voice fundamental in Hz; `velocity` is in `[0.0, 1.0]`;
    /// `mod_index_scale` scales modulation depth (`>= 0.0`, e.g. from mod envelope/aftertouch).
    pub fn process_sample(
        &mut self,
        note_hz: f64,
        velocity: f64,
        mod_index_scale: f64,
        patch: &FmPatchConfig,
    ) -> f64 {
        let sr = self.sample_rate_hz;
        let vel = if velocity.is_finite() {
            velocity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mod_scale = if mod_index_scale.is_finite() {
            mod_index_scale.clamp(0.0, 4.0)
        } else {
            1.0
        };
        let base_hz = if note_hz.is_finite() && note_hz > 0.0 {
            note_hz
        } else {
            0.0
        };

        let mut curr_out = [0.0_f64; NUM_OPERATORS];
        let mut op_amps = [0.0_f64; NUM_OPERATORS];

        // Compute operator instantaneous amplitudes & advance phases.
        for ((i, op_state), amp_slot) in self
            .operators
            .iter_mut()
            .enumerate()
            .zip(op_amps.iter_mut())
        {
            let cfg = &patch.operators[i];
            let env_lvl = op_state.envelope.next_sample();
            let vel_scale =
                (1.0 - cfg.velocity_sensitivity) + cfg.velocity_sensitivity * vel;
            *amp_slot = flush_denormal(cfg.level * vel_scale * env_lvl);

            let detune_mul = 2.0_f64.powf(cfg.detune_cents / 1200.0);
            let op_hz = match cfg.freq_mode {
                FreqMode::Ratio(r) => base_hz * r * detune_mul,
                FreqMode::FixedHz(f) => f * detune_mul,
            };

            let (phase_inc, nyquist_muted) =
                if !op_hz.is_finite() || op_hz <= 0.0 || op_hz >= 0.495 * sr {
                    (0.0, true)
                } else {
                    (TAU * op_hz / sr, false)
                };

            if nyquist_muted {
                *amp_slot = 0.0;
            }

            let next_phase = (op_state.phase + phase_inc).rem_euclid(TAU);
            op_state.phase = if next_phase.is_finite() {
                next_phase
            } else {
                0.0
            };
        }

        // Evaluate operators OP6 -> OP1 (`i = 5..=0`) so all DX7 DAG edges have zero extra latency.
        match patch.routing {
            FmRouting::Dx7(alg_id) => {
                let topo = &DX7_TOPOLOGIES[(alg_id.clamp(1, MAX_DX7_ALGORITHMS) - 1) as usize];
                let fb_clamped = patch.feedback.clamp(-MAX_FEEDBACK, MAX_FEEDBACK);

                for i in (0..NUM_OPERATORS).rev() {
                    let mut mod_sum = 0.0_f64;

                    if i == topo.feedback_op && fb_clamped != 0.0 {
                        let avg = 0.5 * (self.operators[i].y_prev1 + self.operators[i].y_prev2);
                        mod_sum += fb_clamped * avg;
                    }

                    let mask = topo.mod_masks[i];
                    for (j, &out_j) in curr_out.iter().enumerate() {
                        if (mask & (1_u8 << j)) != 0 {
                            let idx_j =
                                (patch.operators[j].mod_index * mod_scale).clamp(0.0, MAX_MOD_INDEX);
                            let sig = if j > i {
                                out_j
                            } else {
                                self.operators[j].y_prev1
                            };
                            mod_sum += idx_j * sig;
                        }
                    }

                    let phase = self.operators[i].phase;
                    let sample = if op_amps[i] == 0.0 {
                        0.0
                    } else {
                        flush_denormal(op_amps[i] * (phase + mod_sum).sin())
                    };
                    curr_out[i] = sample;
                }

                for (op_state, &out_i) in self.operators.iter_mut().zip(curr_out.iter()) {
                    op_state.y_prev2 = op_state.y_prev1;
                    op_state.y_prev1 = out_i;
                }

                let num_carriers = topo.carriers_mask.count_ones().max(1) as f64;
                let mut sum = 0.0_f64;
                for (i, &c) in curr_out.iter().enumerate() {
                    if (topo.carriers_mask & (1_u8 << i)) != 0 {
                        sum += c;
                    }
                }
                flush_denormal(sum / num_carriers)
            }
            FmRouting::Custom(ref custom) => {
                for i in (0..NUM_OPERATORS).rev() {
                    let mut mod_sum = 0.0_f64;
                    let fb_i = custom.feedback[i].clamp(-MAX_FEEDBACK, MAX_FEEDBACK);
                    if fb_i != 0.0 {
                        let avg = 0.5 * (self.operators[i].y_prev1 + self.operators[i].y_prev2);
                        mod_sum += fb_i * avg;
                    }
                    for (j, &out_j) in curr_out.iter().enumerate() {
                        if j == i {
                            continue;
                        }
                        let w = (custom.matrix[i][j] * mod_scale)
                            .clamp(-MAX_MOD_INDEX, MAX_MOD_INDEX);
                        if w != 0.0 {
                            let sig = if j > i {
                                out_j
                            } else {
                                self.operators[j].y_prev1
                            };
                            mod_sum += w * sig;
                        }
                    }

                    let phase = self.operators[i].phase;
                    let sample = if op_amps[i] == 0.0 {
                        0.0
                    } else {
                        flush_denormal(op_amps[i] * (phase + mod_sum).sin())
                    };
                    curr_out[i] = sample;
                }

                for (op_state, &out_i) in self.operators.iter_mut().zip(curr_out.iter()) {
                    op_state.y_prev2 = op_state.y_prev1;
                    op_state.y_prev1 = out_i;
                }

                let mut weight_sum = 0.0_f64;
                let mut out_sum = 0.0_f64;
                for (&cw_raw, &out_i) in custom.carrier_weights.iter().zip(curr_out.iter()) {
                    let cw = cw_raw.clamp(0.0, 1.0);
                    if cw > 0.0 {
                        weight_sum += cw;
                        out_sum += cw * out_i;
                    }
                }
                if weight_sum <= 0.0 {
                    0.0
                } else {
                    flush_denormal(out_sum / weight_sum.max(1.0))
                }
            }
        }
    }
}
