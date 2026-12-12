//! Exact integer tempo-map and tick <-> microsecond / sample conversion (DAW03).
//!
//! All timing conversions use checked `u64` / `u128` integer arithmetic so
//! multi-segment tempo maps never accumulate floating-point rounding drift and
//! can never divide by zero (**CWE-369**) or silently overflow (**CWE-190**).

use crate::error::{
    MidiError, DEFAULT_TEMPO_US_PER_QUARTER, MAX_PPQN, MAX_SAMPLE_RATE_HZ, MAX_TEMPO_CHANGES,
    MAX_TEMPO_US_PER_QUARTER, MIN_PPQN, MIN_SAMPLE_RATE_HZ, MIN_TEMPO_US_PER_QUARTER,
};
use crate::midi::MetaEvent;
use crate::smf::{MidiFile, TimeDivision};

const MICROS_PER_SECOND: u128 = 1_000_000;

/// Validate PPQN (`1..=32_767`, rejecting zero against CWE-369).
pub fn validate_ppqn(ppqn: u16) -> Result<u16, MidiError> {
    if !(MIN_PPQN..=MAX_PPQN).contains(&ppqn) {
        return Err(MidiError::InvalidParameter {
            field: "ppqn",
            reason: format!("PPQN {ppqn} out of range {MIN_PPQN}..={MAX_PPQN}"),
        });
    }
    Ok(ppqn)
}

/// Validate `SetTempo` value in microseconds per quarter note (`1..=16_777_215`).
pub fn validate_tempo_us(us_per_quarter: u32) -> Result<u32, MidiError> {
    if !(MIN_TEMPO_US_PER_QUARTER..=MAX_TEMPO_US_PER_QUARTER).contains(&us_per_quarter) {
        return Err(MidiError::InvalidParameter {
            field: "us_per_quarter",
            reason: format!(
                "tempo {us_per_quarter} us/quarter out of range {MIN_TEMPO_US_PER_QUARTER}..={MAX_TEMPO_US_PER_QUARTER}"
            ),
        });
    }
    Ok(us_per_quarter)
}

/// Validate audio sample rate in Hertz (`1..=384_000`, rejecting zero against CWE-369).
pub fn validate_sample_rate(sample_rate_hz: u32) -> Result<u32, MidiError> {
    if !(MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&sample_rate_hz) {
        return Err(MidiError::InvalidParameter {
            field: "sample_rate_hz",
            reason: format!(
                "sample rate {sample_rate_hz} Hz out of range {MIN_SAMPLE_RATE_HZ}..={MAX_SAMPLE_RATE_HZ}"
            ),
        });
    }
    Ok(sample_rate_hz)
}

/// Convert a finite BPM (`beats per minute`) to microseconds per quarter note (`1..=16_777_215`).
pub fn bpm_to_us_per_quarter(bpm: f64) -> Result<u32, MidiError> {
    if !bpm.is_finite() || bpm <= 0.0 {
        return Err(MidiError::InvalidParameter {
            field: "bpm",
            reason: format!("BPM must be finite and positive, got {bpm}"),
        });
    }
    let us_f64 = (60_000_000.0 / bpm).round();
    if !us_f64.is_finite()
        || us_f64 < f64::from(MIN_TEMPO_US_PER_QUARTER)
        || us_f64 > f64::from(MAX_TEMPO_US_PER_QUARTER)
    {
        return Err(MidiError::InvalidParameter {
            field: "bpm",
            reason: format!("BPM {bpm} yields out-of-range MIDI tempo {us_f64} us/quarter"),
        });
    }
    Ok(us_f64 as u32)
}

/// Validated elapsed microseconds returned by [`ticks_to_micros_count`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MicrosCount {
    /// Elapsed microseconds.
    pub micros: u64,
}

/// Validated discrete sample frame count returned by [`ticks_to_sample_count`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SampleCount {
    /// Discrete audio sample frame count.
    pub samples: u64,
}

/// Exact integer conversion of `delta_ticks` to microseconds at constant tempo (CWE-190 / CWE-369).
pub fn ticks_to_micros_checked(
    delta_ticks: u64,
    ppqn: u16,
    us_per_quarter: u32,
) -> Result<u64, MidiError> {
    validate_ppqn(ppqn)?;
    validate_tempo_us(us_per_quarter)?;
    let num = u128::from(delta_ticks)
        .checked_mul(u128::from(us_per_quarter))
        .ok_or(MidiError::ArithmeticOverflow {
            context: "ticks_to_micros numerator",
        })?;
    let micros = num / u128::from(ppqn);
    u64::try_from(micros).map_err(|_| MidiError::ArithmeticOverflow {
        context: "ticks_to_micros result",
    })
}

/// Checked wrapper returning [`MicrosCount`] for Warrant composite binding.
pub fn ticks_to_micros_count(
    delta_ticks: u64,
    ppqn: u16,
    us_per_quarter: u32,
) -> Result<MicrosCount, MidiError> {
    Ok(MicrosCount {
        micros: ticks_to_micros_checked(delta_ticks, ppqn, us_per_quarter)?,
    })
}

/// Exact integer conversion of `delta_ticks` to discrete audio sample frames at constant tempo (CWE-190 / CWE-369).
pub fn ticks_to_samples_checked(
    delta_ticks: u64,
    ppqn: u16,
    us_per_quarter: u32,
    sample_rate_hz: u32,
) -> Result<u64, MidiError> {
    validate_ppqn(ppqn)?;
    validate_tempo_us(us_per_quarter)?;
    validate_sample_rate(sample_rate_hz)?;
    let num = u128::from(delta_ticks)
        .checked_mul(u128::from(us_per_quarter))
        .and_then(|v| v.checked_mul(u128::from(sample_rate_hz)))
        .ok_or(MidiError::ArithmeticOverflow {
            context: "ticks_to_samples numerator",
        })?;
    let den = u128::from(ppqn) * MICROS_PER_SECOND;
    let samples = num / den;
    u64::try_from(samples).map_err(|_| MidiError::ArithmeticOverflow {
        context: "ticks_to_samples result",
    })
}

/// Checked wrapper returning [`SampleCount`] for Warrant composite binding.
pub fn ticks_to_sample_count(
    delta_ticks: u64,
    ppqn: u16,
    us_per_quarter: u32,
    sample_rate_hz: u32,
) -> Result<SampleCount, MidiError> {
    Ok(SampleCount {
        samples: ticks_to_samples_checked(delta_ticks, ppqn, us_per_quarter, sample_rate_hz)?,
    })
}

/// Exact integer conversion of `micros` to MIDI ticks at constant tempo (CWE-190 / CWE-369).
pub fn micros_to_ticks_checked(
    micros: u64,
    ppqn: u16,
    us_per_quarter: u32,
) -> Result<u64, MidiError> {
    validate_ppqn(ppqn)?;
    validate_tempo_us(us_per_quarter)?;
    let num = u128::from(micros)
        .checked_mul(u128::from(ppqn))
        .ok_or(MidiError::ArithmeticOverflow {
            context: "micros_to_ticks numerator",
        })?;
    let ticks = num / u128::from(us_per_quarter);
    u64::try_from(ticks).map_err(|_| MidiError::ArithmeticOverflow {
        context: "micros_to_ticks result",
    })
}

/// Exact integer conversion of discrete audio `samples` to MIDI ticks at constant tempo (CWE-190 / CWE-369).
pub fn samples_to_ticks_checked(
    samples: u64,
    ppqn: u16,
    us_per_quarter: u32,
    sample_rate_hz: u32,
) -> Result<u64, MidiError> {
    validate_ppqn(ppqn)?;
    validate_tempo_us(us_per_quarter)?;
    validate_sample_rate(sample_rate_hz)?;
    let num = u128::from(samples)
        .checked_mul(u128::from(ppqn))
        .and_then(|v| v.checked_mul(MICROS_PER_SECOND))
        .ok_or(MidiError::ArithmeticOverflow {
            context: "samples_to_ticks numerator",
        })?;
    let den = u128::from(us_per_quarter) * u128::from(sample_rate_hz);
    let ticks = num / den;
    u64::try_from(ticks).map_err(|_| MidiError::ArithmeticOverflow {
        context: "samples_to_ticks result",
    })
}

/// A single `SetTempo` breakpoint at an absolute MIDI tick position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TempoChange {
    /// Absolute tick position where this tempo takes effect.
    pub tick: u64,
    /// Quarter-note duration in microseconds (`1..=16_777_215`).
    pub microseconds_per_quarter: u32,
}

/// Piecewise-constant SMF tempo map with exact `u128` rational timing conversions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TempoMap {
    ticks_per_quarter: u16,
    changes: Vec<TempoChange>,
}

impl TempoMap {
    /// Construct a [`TempoMap`] from `ticks_per_quarter` and monotonic [`TempoChange`] entries.
    ///
    /// Coalesces multiple entries sharing the same tick (keeping the latest) and ensures
    /// tick `0` always has a valid tempo (defaulting to `500_000` us/quarter = 120 BPM).
    pub fn new(ticks_per_quarter: u16, changes: Vec<TempoChange>) -> Result<Self, MidiError> {
        validate_ppqn(ticks_per_quarter)?;
        if changes.len() > MAX_TEMPO_CHANGES {
            return Err(MidiError::LimitExceeded {
                limit: "MAX_TEMPO_CHANGES",
                actual: changes.len(),
                max: MAX_TEMPO_CHANGES,
            });
        }
        let mut normalized: Vec<TempoChange> = Vec::with_capacity(changes.len().saturating_add(1));
        for entry in changes {
            validate_tempo_us(entry.microseconds_per_quarter)?;
            if let Some(last) = normalized.last_mut() {
                if entry.tick < last.tick {
                    return Err(MidiError::InvalidParameter {
                        field: "tempo_changes",
                        reason: format!(
                            "tempo map ticks must be non-decreasing: {} < {}",
                            entry.tick, last.tick
                        ),
                    });
                }
                if entry.tick == last.tick {
                    last.microseconds_per_quarter = entry.microseconds_per_quarter;
                    continue;
                }
            } else if entry.tick > 0 {
                normalized.push(TempoChange {
                    tick: 0,
                    microseconds_per_quarter: DEFAULT_TEMPO_US_PER_QUARTER,
                });
            }
            normalized.push(entry);
        }
        if normalized.is_empty() {
            normalized.push(TempoChange {
                tick: 0,
                microseconds_per_quarter: DEFAULT_TEMPO_US_PER_QUARTER,
            });
        }
        if normalized.len() > MAX_TEMPO_CHANGES {
            return Err(MidiError::LimitExceeded {
                limit: "MAX_TEMPO_CHANGES",
                actual: normalized.len(),
                max: MAX_TEMPO_CHANGES,
            });
        }
        Ok(Self {
            ticks_per_quarter,
            changes: normalized,
        })
    }

    /// Extract a [`TempoMap`] from all `SetTempo` (`FF 51 03`) Meta events in a [`MidiFile`].
    pub fn from_midi_file(file: &MidiFile) -> Result<Self, MidiError> {
        let ppqn = match file.division {
            TimeDivision::TicksPerQuarter(p) => validate_ppqn(p)?,
            TimeDivision::Smpte { .. } => {
                return Err(MidiError::InvalidParameter {
                    field: "division",
                    reason: "TempoMap requires TicksPerQuarter (PPQN) time division".to_string(),
                });
            }
        };
        let mut raw_changes: Vec<TempoChange> = Vec::new();
        for track in &file.tracks {
            let mut abs_tick: u64 = 0;
            for event in &track.events {
                abs_tick = abs_tick.checked_add(u64::from(event.delta_ticks)).ok_or(
                    MidiError::ArithmeticOverflow {
                        context: "tempo extraction tick sum",
                    },
                )?;
                if let Some(MetaEvent::SetTempo {
                    microseconds_per_quarter,
                }) = event.kind.as_meta()?
                {
                    if raw_changes.len() >= MAX_TEMPO_CHANGES {
                        return Err(MidiError::LimitExceeded {
                            limit: "MAX_TEMPO_CHANGES",
                            actual: raw_changes.len() + 1,
                            max: MAX_TEMPO_CHANGES,
                        });
                    }
                    raw_changes.push(TempoChange {
                        tick: abs_tick,
                        microseconds_per_quarter,
                    });
                }
            }
        }
        raw_changes.sort_by_key(|c| c.tick);
        Self::new(ppqn, raw_changes)
    }

    /// Return the PPQN resolution of this tempo map.
    pub const fn ticks_per_quarter(&self) -> u16 {
        self.ticks_per_quarter
    }

    /// Return the normalized strictly increasing tempo-change entries.
    pub fn changes(&self) -> &[TempoChange] {
        &self.changes
    }

    /// Compute the exact rational numerator `sum_i (seg_ticks_i * us_per_quarter_i)` up to `tick`.
    fn integrated_tick_us_num(&self, tick: u64) -> Result<u128, MidiError> {
        let mut acc: u128 = 0;
        for i in 0..self.changes.len() {
            let seg_start = self.changes[i].tick;
            if tick <= seg_start {
                break;
            }
            let seg_end = self
                .changes
                .get(i + 1)
                .map_or(tick, |next| next.tick.min(tick));
            let seg_ticks = seg_end - seg_start;
            let term = u128::from(seg_ticks)
                .checked_mul(u128::from(self.changes[i].microseconds_per_quarter))
                .ok_or(MidiError::ArithmeticOverflow {
                    context: "tempo map segment numerator",
                })?;
            acc = acc.checked_add(term).ok_or(MidiError::ArithmeticOverflow {
                context: "tempo map accumulated numerator",
            })?;
        }
        Ok(acc)
    }

    /// Convert an absolute MIDI `tick` into elapsed microseconds along this tempo map.
    pub fn tick_to_micros(&self, tick: u64) -> Result<u64, MidiError> {
        let num = self.integrated_tick_us_num(tick)?;
        let micros = num / u128::from(self.ticks_per_quarter);
        u64::try_from(micros).map_err(|_| MidiError::ArithmeticOverflow {
            context: "TempoMap::tick_to_micros result",
        })
    }

    /// Convert an absolute MIDI `tick` into elapsed audio sample frames at `sample_rate_hz`.
    pub fn tick_to_samples(&self, tick: u64, sample_rate_hz: u32) -> Result<u64, MidiError> {
        validate_sample_rate(sample_rate_hz)?;
        let num = self
            .integrated_tick_us_num(tick)?
            .checked_mul(u128::from(sample_rate_hz))
            .ok_or(MidiError::ArithmeticOverflow {
                context: "TempoMap::tick_to_samples numerator",
            })?;
        let den = u128::from(self.ticks_per_quarter) * MICROS_PER_SECOND;
        let samples = num / den;
        u64::try_from(samples).map_err(|_| MidiError::ArithmeticOverflow {
            context: "TempoMap::tick_to_samples result",
        })
    }

    /// Convert elapsed `micros` back into the corresponding MIDI tick along this tempo map.
    pub fn micros_to_tick(&self, micros: u64) -> Result<u64, MidiError> {
        let target_num = u128::from(micros)
            .checked_mul(u128::from(self.ticks_per_quarter))
            .ok_or(MidiError::ArithmeticOverflow {
                context: "TempoMap::micros_to_tick target",
            })?;
        let mut acc: u128 = 0;
        for i in 0..self.changes.len() {
            let cur = self.changes[i];
            let us = u128::from(cur.microseconds_per_quarter);
            if let Some(next) = self.changes.get(i + 1) {
                let seg_ticks = u128::from(next.tick - cur.tick);
                let seg_num = seg_ticks.checked_mul(us).ok_or(MidiError::ArithmeticOverflow {
                    context: "TempoMap::micros_to_tick segment",
                })?;
                let end_acc = acc.checked_add(seg_num).ok_or(MidiError::ArithmeticOverflow {
                    context: "TempoMap::micros_to_tick accumulate",
                })?;
                if end_acc > target_num {
                    let offset = u64::try_from((target_num - acc) / us).map_err(|_| {
                        MidiError::ArithmeticOverflow {
                            context: "TempoMap::micros_to_tick offset",
                        }
                    })?;
                    return cur.tick.checked_add(offset).ok_or(MidiError::ArithmeticOverflow {
                        context: "TempoMap::micros_to_tick tick",
                    });
                }
                acc = end_acc;
            } else {
                let offset = u64::try_from((target_num - acc) / us).map_err(|_| {
                    MidiError::ArithmeticOverflow {
                        context: "TempoMap::micros_to_tick tail offset",
                    }
                })?;
                return cur.tick.checked_add(offset).ok_or(MidiError::ArithmeticOverflow {
                    context: "TempoMap::micros_to_tick tail tick",
                });
            }
        }
        Ok(0)
    }

    /// Convert elapsed audio `samples` at `sample_rate_hz` back into the corresponding MIDI tick.
    pub fn samples_to_tick(&self, samples: u64, sample_rate_hz: u32) -> Result<u64, MidiError> {
        validate_sample_rate(sample_rate_hz)?;
        let sr = u128::from(sample_rate_hz);
        let target_num = u128::from(samples)
            .checked_mul(u128::from(self.ticks_per_quarter))
            .and_then(|v| v.checked_mul(MICROS_PER_SECOND))
            .ok_or(MidiError::ArithmeticOverflow {
                context: "TempoMap::samples_to_tick target",
            })?;
        let mut acc: u128 = 0;
        for i in 0..self.changes.len() {
            let cur = self.changes[i];
            let rate_factor = u128::from(cur.microseconds_per_quarter) * sr;
            if let Some(next) = self.changes.get(i + 1) {
                let seg_ticks = u128::from(next.tick - cur.tick);
                let seg_num =
                    seg_ticks
                        .checked_mul(rate_factor)
                        .ok_or(MidiError::ArithmeticOverflow {
                            context: "TempoMap::samples_to_tick segment",
                        })?;
                let end_acc = acc.checked_add(seg_num).ok_or(MidiError::ArithmeticOverflow {
                    context: "TempoMap::samples_to_tick accumulate",
                })?;
                if end_acc > target_num {
                    let offset =
                        u64::try_from((target_num - acc) / rate_factor).map_err(|_| {
                            MidiError::ArithmeticOverflow {
                                context: "TempoMap::samples_to_tick offset",
                            }
                        })?;
                    return cur.tick.checked_add(offset).ok_or(MidiError::ArithmeticOverflow {
                        context: "TempoMap::samples_to_tick tick",
                    });
                }
                acc = end_acc;
            } else {
                let offset =
                    u64::try_from((target_num - acc) / rate_factor).map_err(|_| {
                        MidiError::ArithmeticOverflow {
                            context: "TempoMap::samples_to_tick tail offset",
                        }
                    })?;
                return cur.tick.checked_add(offset).ok_or(MidiError::ArithmeticOverflow {
                    context: "TempoMap::samples_to_tick tail tick",
                });
            }
        }
        Ok(0)
    }
}
