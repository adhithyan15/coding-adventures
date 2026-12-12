//! Low-Frequency Oscillator (LFO) engine with tempo sync & deterministic S&H (`DAW01`).

use std::f64::consts::TAU;

use crate::curve::SplitMix64;
use crate::error::{
    flush_denormal_unchecked, validate_block_len, validate_finite, validate_sample_rate,
    validate_unit_interval, EnvelopeLfoError, MAX_BPM, MIN_BPM,
};

/// LFO waveform shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LfoWaveform {
    #[default]
    Sine,
    Triangle,
    SawUp,
    SawDown,
    Square,
    /// Deterministic Sample-and-Hold driven by SplitMix64.
    SampleAndHold,
}

/// Musical beat divisions for tempo-synced LFO rates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TempoDivision {
    Whole,
    Half,
    #[default]
    Quarter,
    Eighth,
    Sixteenth,
    ThirtySecond,
    DottedHalf,
    DottedQuarter,
    DottedEighth,
    TripletQuarter,
    TripletEighth,
}

impl TempoDivision {
    /// Duration of one LFO cycle in quarter-note beats.
    #[inline]
    pub const fn beats_per_cycle(self) -> f64 {
        match self {
            Self::Whole => 4.0,
            Self::Half => 2.0,
            Self::Quarter => 1.0,
            Self::Eighth => 0.5,
            Self::Sixteenth => 0.25,
            Self::ThirtySecond => 0.125,
            Self::DottedHalf => 3.0,
            Self::DottedQuarter => 1.5,
            Self::DottedEighth => 0.75,
            Self::TripletQuarter => 2.0 / 3.0,
            Self::TripletEighth => 1.0 / 3.0,
        }
    }
}

/// LFO rate specification: free-running Hertz or tempo-synced beats.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LfoRate {
    Hz(f64),
    TempoSync { bpm: f64, division: TempoDivision },
}

/// LFO output range mapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LfoPolarity {
    /// Output spans `[-1.0, 1.0]`.
    #[default]
    Bipolar,
    /// Output spans `[0.0, 1.0]`.
    Unipolar,
}

/// Configuration for [`LfoEngine`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LfoConfig {
    pub waveform: LfoWaveform,
    pub rate: LfoRate,
    pub phase_offset: f64,
    pub polarity: LfoPolarity,
    pub seed: u64,
}

impl Default for LfoConfig {
    fn default() -> Self {
        Self {
            waveform: LfoWaveform::Sine,
            rate: LfoRate::Hz(1.0),
            phase_offset: 0.0,
            polarity: LfoPolarity::Bipolar,
            seed: 0x4441_5730_315F_4C46,
        }
    }
}

/// Sample-accurate LFO generator.
#[derive(Debug, Clone)]
pub struct LfoEngine {
    sample_rate_hz: f64,
    config: LfoConfig,
    frequency_hz: f64,
    phase_inc: f64,
    phase: f64,
    rng: SplitMix64,
    sh_value: f64,
}

impl LfoEngine {
    /// Create a validated [`LfoEngine`].
    pub fn new(sample_rate_hz: f64, config: LfoConfig) -> Result<Self, EnvelopeLfoError> {
        let rate_hz = validate_sample_rate(sample_rate_hz)?;
        let phase_offset = validate_unit_interval("phase_offset", config.phase_offset)?;
        let freq = Self::resolve_frequency(rate_hz, config.rate)?;
        let clean_config = LfoConfig {
            phase_offset,
            ..config
        };
        let mut rng = SplitMix64::new(config.seed);
        let sh_value = rng.next_bipolar_f64();
        let initial_phase = if phase_offset >= 1.0 { 0.0 } else { phase_offset };
        Ok(Self {
            sample_rate_hz: rate_hz,
            config: clean_config,
            frequency_hz: freq,
            phase_inc: freq / rate_hz,
            phase: initial_phase,
            rng,
            sh_value,
        })
    }

    fn resolve_frequency(sample_rate_hz: f64, rate: LfoRate) -> Result<f64, EnvelopeLfoError> {
        let nyquist = sample_rate_hz * 0.5;
        let freq = match rate {
            LfoRate::Hz(hz) => {
                let h = validate_finite("frequency_hz", hz)?;
                if h < 0.0 || h > nyquist {
                    return Err(EnvelopeLfoError::OutOfRange {
                        field: "frequency_hz",
                        detail: format!("must be in [0.0, {nyquist}], got {h}"),
                    });
                }
                flush_denormal_unchecked(h)
            }
            LfoRate::TempoSync { bpm, division } => {
                let b = validate_finite("bpm", bpm)?;
                if b == 0.0 {
                    return Err(EnvelopeLfoError::ZeroDivision { field: "bpm" });
                }
                if !(MIN_BPM..=MAX_BPM).contains(&b) {
                    return Err(EnvelopeLfoError::OutOfRange {
                        field: "bpm",
                        detail: format!("must be in [{MIN_BPM}, {MAX_BPM}], got {b}"),
                    });
                }
                let beats = division.beats_per_cycle();
                let f = (b / 60.0) / beats;
                if !f.is_finite() || f > nyquist {
                    return Err(EnvelopeLfoError::OutOfRange {
                        field: "bpm",
                        detail: format!("derived LFO frequency {f} Hz exceeds Nyquist {nyquist} Hz"),
                    });
                }
                f
            }
        };
        Ok(freq)
    }

    /// Update the LFO rate (Hz or tempo-synced).
    pub fn set_rate(&mut self, rate: LfoRate) -> Result<(), EnvelopeLfoError> {
        let freq = Self::resolve_frequency(self.sample_rate_hz, rate)?;
        self.config.rate = rate;
        self.frequency_hz = freq;
        self.phase_inc = freq / self.sample_rate_hz;
        Ok(())
    }

    /// Update the sample rate and recompute phase increment.
    pub fn set_sample_rate(&mut self, sample_rate_hz: f64) -> Result<(), EnvelopeLfoError> {
        let rate_hz = validate_sample_rate(sample_rate_hz)?;
        let freq = Self::resolve_frequency(rate_hz, self.config.rate)?;
        self.sample_rate_hz = rate_hz;
        self.frequency_hz = freq;
        self.phase_inc = freq / rate_hz;
        Ok(())
    }

    /// Reset phase to `phase_offset` and re-seed the deterministic Sample-and-Hold state.
    pub fn reset_phase(&mut self) {
        self.phase = if self.config.phase_offset >= 1.0 {
            0.0
        } else {
            self.config.phase_offset
        };
        self.rng = SplitMix64::new(self.config.seed);
        self.sh_value = self.rng.next_bipolar_f64();
    }

    /// Current normalized phase in `[0.0, 1.0)`.
    #[inline]
    pub fn phase(&self) -> f64 {
        self.phase
    }

    /// Effective LFO frequency in Hertz.
    #[inline]
    pub fn frequency_hz(&self) -> f64 {
        self.frequency_hz
    }

    /// Evaluate the current sample and advance phase by one sample interval.
    pub fn next_sample(&mut self) -> f64 {
        let p = self.phase;
        let bipolar = match self.config.waveform {
            LfoWaveform::Sine => (TAU * p).sin(),
            LfoWaveform::Triangle => {
                if p < 0.25 {
                    4.0 * p
                } else if p < 0.75 {
                    2.0 - 4.0 * p
                } else {
                    4.0 * p - 4.0
                }
            }
            LfoWaveform::SawUp => 2.0 * p - 1.0,
            LfoWaveform::SawDown => 1.0 - 2.0 * p,
            LfoWaveform::Square => {
                if p < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            LfoWaveform::SampleAndHold => self.sh_value,
        };

        let out = match self.config.polarity {
            LfoPolarity::Bipolar => bipolar.clamp(-1.0, 1.0),
            LfoPolarity::Unipolar => (0.5 * (bipolar + 1.0)).clamp(0.0, 1.0),
        };

        let next_p = self.phase + self.phase_inc;
        if next_p >= 1.0 {
            self.phase = next_p - next_p.floor();
            if self.config.waveform == LfoWaveform::SampleAndHold {
                self.sh_value = self.rng.next_bipolar_f64();
            }
        } else {
            self.phase = next_p;
        }

        flush_denormal_unchecked(out)
    }

    /// Fill `output` with LFO samples, bounded by [`crate::MAX_BLOCK_FRAMES`].
    pub fn process_block(&mut self, output: &mut [f64]) -> Result<(), EnvelopeLfoError> {
        validate_block_len(output.len())?;
        for slot in output.iter_mut() {
            *slot = self.next_sample();
        }
        Ok(())
    }
}
