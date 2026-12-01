//! Bar / Beat / Indian *Tala* transport, time signature, and piecewise-constant
//! / linear-ramp tempo map (`DAW04`).
//!
//! ## Indian *Tala* Beat-Cycle Grid
//!
//! A *Tala* divides a rhythmic cycle (*Avartan*) into `M` beats (*Matras*)
//! grouped into subdivisions (*Vibhags*), each marked as:
//! - *Sam* (`X`): primary arrival beat of the cycle (Matra 1 in Hindustani
//!   *Teental* / *Jhaptaal*, or paired with *Khali* on beat 1 in *Rupak*),
//! - *Tali* (`2`, `3`, ...): clapped stress beat starting a vibhag,
//! - *Khali* (`0`): empty/wave beat starting an unstressed vibhag.
//!
//! ```text
//! Teental (16 matras: 4 + 4 + 4 + 4):
//!   Matra:   1  2  3  4 | 5  6  7  8 | 9 10 11 12 | 13 14 15 16
//!   Marker: Sam (X)     | Tali (2)   | Khali (0)  | Tali (3)
//! ```

use crate::error::{
    validate_ppqn, validate_sample_rate, validate_sample_rate_u32, validate_tempo_bpm,
    validate_tempo_bpm_x100, TimelineError, MAX_TALA_MATRAS, MAX_TALA_VIBHAGS, MAX_TEMPO_POINTS,
    MAX_TIME_SIG_NUM,
};

/// Transport playback / recording state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportState {
    Stopped,
    Playing,
    Paused,
    Recording,
}

/// Validated time signature (`numerator in 1..=64`, power-of-two `denominator in {1,2,4,8,16,32}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeSignature {
    pub numerator: u8,
    pub denominator: u8,
}

impl TimeSignature {
    /// Construct and validate a [`TimeSignature`].
    pub fn new(numerator: u8, denominator: u8) -> Result<Self, TimelineError> {
        if numerator == 0 || numerator > MAX_TIME_SIG_NUM {
            return Err(TimelineError::InvalidParameter {
                field: "numerator",
                reason: format!("numerator {numerator} out of range 1..={MAX_TIME_SIG_NUM}"),
            });
        }
        if !matches!(denominator, 1 | 2 | 4 | 8 | 16 | 32) {
            return Err(TimelineError::InvalidParameter {
                field: "denominator",
                reason: format!("denominator {denominator} must be in {{1, 2, 4, 8, 16, 32}}"),
            });
        }
        Ok(Self {
            numerator,
            denominator,
        })
    }

    /// Ticks per beat (`(ppqn * 4) / denominator`), rejecting invalid signatures
    /// and zero-tick beats (**CWE-369**).
    pub fn ticks_per_beat(&self, ppqn: u16) -> Result<u64, TimelineError> {
        let valid = Self::new(self.numerator, self.denominator)?;
        let ppqn = validate_ppqn(ppqn)?;
        let tpb = (u64::from(ppqn) * 4) / u64::from(valid.denominator);
        if tpb == 0 {
            return Err(TimelineError::InvalidParameter {
                field: "ppqn",
                reason: format!(
                    "ppqn {ppqn} with denominator {} yields 0 ticks per beat",
                    valid.denominator
                ),
            });
        }
        Ok(tpb)
    }

    /// Ticks per bar (`ticks_per_beat * numerator`), checked against overflow.
    pub fn ticks_per_bar(&self, ppqn: u16) -> Result<u64, TimelineError> {
        let tpb = self.ticks_per_beat(ppqn)?;
        tpb.checked_mul(u64::from(self.numerator))
            .ok_or(TimelineError::ArithmeticOverflow {
                context: "TimeSignature::ticks_per_bar",
            })
    }
}

/// 1-based bar/beat and 0-based tick-in-beat coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarBeatTick {
    pub bar: u64,
    pub beat: u64,
    pub tick: u64,
}

/// Validated sample count returned by [`ticks_to_sample_count`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SampleCount {
    pub samples: u64,
}

/// Validated *Tala* cycle step returned by [`tala_position_at_tick`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TalaStep {
    pub avartan: u64,
    pub matra: u8,
    pub tick_in_matra: u64,
}

/// Exact integer conversion of `delta_ticks` to sample frames at fixed BPM (`bpm * 100`).
pub fn ticks_to_sample_count(
    delta_ticks: u64,
    ppqn: u16,
    tempo_bpm_x100: u32,
    sample_rate_hz: u32,
) -> Result<SampleCount, TimelineError> {
    let ppqn = validate_ppqn(ppqn)?;
    let bpm_x100 = validate_tempo_bpm_x100(tempo_bpm_x100)?;
    let sr = validate_sample_rate_u32(sample_rate_hz)?;

    let num = u128::from(delta_ticks)
        .checked_mul(6_000u128)
        .and_then(|v| v.checked_mul(u128::from(sr)))
        .ok_or(TimelineError::ArithmeticOverflow {
            context: "ticks_to_sample_count numerator",
        })?;
    let den = u128::from(ppqn) * u128::from(bpm_x100);
    let samples = u64::try_from(num / den).map_err(|_| TimelineError::ArithmeticOverflow {
        context: "ticks_to_sample_count result",
    })?;
    Ok(SampleCount { samples })
}

/// Decompose an absolute `tick` into 1-based `(bar, beat)` and 0-based `tick` within the beat.
pub fn tick_to_bar_beat_tick(
    tick: u64,
    ppqn: u16,
    numerator: u8,
    denominator: u8,
) -> Result<BarBeatTick, TimelineError> {
    let ppqn = validate_ppqn(ppqn)?;
    let sig = TimeSignature::new(numerator, denominator)?;
    let tpb = u128::from(sig.ticks_per_beat(ppqn)?);
    let tpbar = tpb * u128::from(sig.numerator);
    let t = u128::from(tick);
    let bar = u64::try_from(1u128 + t / tpbar).map_err(|_| TimelineError::ArithmeticOverflow {
        context: "tick_to_bar_beat_tick bar",
    })?;
    let rem_bar = t % tpbar;
    let beat =
        u64::try_from(1u128 + rem_bar / tpb).map_err(|_| TimelineError::ArithmeticOverflow {
            context: "tick_to_bar_beat_tick beat",
        })?;
    let tick_in_beat =
        u64::try_from(rem_bar % tpb).map_err(|_| TimelineError::ArithmeticOverflow {
            context: "tick_to_bar_beat_tick tick",
        })?;
    Ok(BarBeatTick {
        bar,
        beat,
        tick: tick_in_beat,
    })
}

/// Pure Warrant-bound *Tala* cycle decomposition (`avartan >= 1`, `matra in 1..=tala_matras`).
pub fn tala_position_at_tick(
    tick: u64,
    matra_ticks: u64,
    tala_matras: u8,
) -> Result<TalaStep, TimelineError> {
    if matra_ticks == 0 {
        return Err(TimelineError::InvalidParameter {
            field: "matra_ticks",
            reason: "matra_ticks must be >= 1".to_string(),
        });
    }
    if tala_matras == 0 || tala_matras > MAX_TALA_MATRAS {
        return Err(TimelineError::InvalidParameter {
            field: "tala_matras",
            reason: format!("tala_matras {tala_matras} out of range 1..={MAX_TALA_MATRAS}"),
        });
    }
    let mt = u128::from(matra_ticks);
    let cycle = mt * u128::from(tala_matras);
    let t = u128::from(tick);
    let avartan =
        u64::try_from(1u128 + t / cycle).map_err(|_| TimelineError::ArithmeticOverflow {
            context: "tala_position_at_tick avartan",
        })?;
    let rem_cycle = t % cycle;
    let matra = (1u128 + rem_cycle / mt) as u8;
    let tick_in_matra =
        u64::try_from(rem_cycle % mt).map_err(|_| TimelineError::ArithmeticOverflow {
            context: "tala_position_at_tick tick_in_matra",
        })?;
    Ok(TalaStep {
        avartan,
        matra,
        tick_in_matra,
    })
}

/// Beat-stress marker for an Indian *Tala* vibhag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VibhagMarker {
    /// First beat of the cycle (*Sam*).
    Sam,
    /// Clapped stressed subdivision (*Tali*).
    Tali,
    /// Wave / unstressed subdivision (*Khali*).
    Khali,
}

/// Classical Indian *Tala* presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TalaPreset {
    /// Hindustani *Teental*: 16 matras (`4 + 4 + 4 + 4`, Sam / Tali / Khali / Tali).
    Teental,
    /// Hindustani *Jhaptaal*: 10 matras (`2 + 3 + 2 + 3`, Sam / Tali / Khali / Tali).
    Jhaptaal,
    /// Hindustani *Rupak*: 7 matras (`3 + 2 + 2`, Khali on Sam / Tali / Tali).
    Rupak,
    /// Carnatic *Adi Tala*: 8 matras (`4 + 2 + 2`, Sam / Tali / Tali).
    Adi,
    /// Hindustani *Ektaal*: 12 matras (`2 + 2 + 2 + 2 + 2 + 2`, Sam / Khali / Tali / Khali / Tali / Tali).
    Ektaal,
    /// Hindustani *Dadra*: 6 matras (`3 + 3`, Sam / Khali).
    Dadra,
    /// Hindustani *Keherwa*: 8 matras (`4 + 4`, Sam / Khali).
    Keherwa,
}

/// Single *Vibhag* (subdivision) inside a [`TalaGrid`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TalaVibhag {
    /// 1-based starting matra index.
    pub start_matra: u8,
    /// Number of matras in this vibhag.
    pub matra_count: u8,
    /// Vibhag stress marker.
    pub marker: VibhagMarker,
}

/// Full *Tala* position including vibhag and *Sam*/*Tali*/*Khali* marker flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TalaPosition {
    /// 1-based *Avartan* (cycle) index.
    pub avartan: u64,
    /// 1-based *Matra* index within the cycle.
    pub matra: u8,
    /// 1-based *Vibhag* index within the cycle.
    pub vibhag: u8,
    /// 0-based tick offset inside the current matra.
    pub tick_in_matra: u64,
    /// True when at the *Sam* (cycle downbeat: `matra == 1 && tick_in_matra == 0`).
    pub is_sam: bool,
    /// True when at the start of any vibhag (`tick_in_matra == 0` on vibhag's first matra).
    pub is_vibhag_start: bool,
    /// Marker of the current vibhag (`Sam`, `Tali`, or `Khali`).
    pub marker: VibhagMarker,
}

/// Indian *Tala* beat-cycle grid with *Matra*, *Vibhag*, and *Sam*/*Tali*/*Khali* tracking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TalaGrid {
    matra_ticks: u64,
    total_matras: u8,
    vibhags: Vec<TalaVibhag>,
}

impl TalaGrid {
    /// Construct a [`TalaGrid`] from a standard classical preset.
    pub fn from_preset(preset: TalaPreset, matra_ticks: u64) -> Result<Self, TimelineError> {
        let spec: &[(u8, VibhagMarker)] = match preset {
            TalaPreset::Teental => &[
                (4, VibhagMarker::Sam),
                (4, VibhagMarker::Tali),
                (4, VibhagMarker::Khali),
                (4, VibhagMarker::Tali),
            ],
            TalaPreset::Jhaptaal => &[
                (2, VibhagMarker::Sam),
                (3, VibhagMarker::Tali),
                (2, VibhagMarker::Khali),
                (3, VibhagMarker::Tali),
            ],
            TalaPreset::Rupak => &[
                (3, VibhagMarker::Khali),
                (2, VibhagMarker::Tali),
                (2, VibhagMarker::Tali),
            ],
            TalaPreset::Adi => &[
                (4, VibhagMarker::Sam),
                (2, VibhagMarker::Tali),
                (2, VibhagMarker::Tali),
            ],
            TalaPreset::Ektaal => &[
                (2, VibhagMarker::Sam),
                (2, VibhagMarker::Khali),
                (2, VibhagMarker::Tali),
                (2, VibhagMarker::Khali),
                (2, VibhagMarker::Tali),
                (2, VibhagMarker::Tali),
            ],
            TalaPreset::Dadra => &[(3, VibhagMarker::Sam), (3, VibhagMarker::Khali)],
            TalaPreset::Keherwa => &[(4, VibhagMarker::Sam), (4, VibhagMarker::Khali)],
        };
        Self::custom(matra_ticks, spec)
    }

    /// Construct and validate a custom [`TalaGrid`] from `(matra_count, marker)` pairs.
    pub fn custom(matra_ticks: u64, vibhags: &[(u8, VibhagMarker)]) -> Result<Self, TimelineError> {
        if matra_ticks == 0 {
            return Err(TimelineError::InvalidParameter {
                field: "matra_ticks",
                reason: "matra_ticks must be >= 1".to_string(),
            });
        }
        if vibhags.is_empty() {
            return Err(TimelineError::InvalidParameter {
                field: "vibhags",
                reason: "TalaGrid requires at least 1 vibhag".to_string(),
            });
        }
        if vibhags.len() > MAX_TALA_VIBHAGS {
            return Err(TimelineError::LimitExceeded {
                limit: "MAX_TALA_VIBHAGS",
                actual: vibhags.len(),
                max: MAX_TALA_VIBHAGS,
            });
        }

        let mut total: u16 = 0;
        let mut built = Vec::with_capacity(vibhags.len());
        for &(count, marker) in vibhags {
            if count == 0 || count > 16 {
                return Err(TimelineError::InvalidParameter {
                    field: "vibhags",
                    reason: format!("vibhag matra count {count} out of range 1..=16"),
                });
            }
            let start_matra = (total + 1) as u8;
            total += u16::from(count);
            if total > u16::from(MAX_TALA_MATRAS) {
                return Err(TimelineError::LimitExceeded {
                    limit: "MAX_TALA_MATRAS",
                    actual: usize::from(total),
                    max: usize::from(MAX_TALA_MATRAS),
                });
            }
            built.push(TalaVibhag {
                start_matra,
                matra_count: count,
                marker,
            });
        }

        Ok(Self {
            matra_ticks,
            total_matras: total as u8,
            vibhags: built,
        })
    }

    /// Ticks per *Matra* (`>= 1`).
    #[inline]
    pub fn matra_ticks(&self) -> u64 {
        self.matra_ticks
    }

    /// Total matras per *Avartan* (`1..=128`).
    #[inline]
    pub fn total_matras(&self) -> u8 {
        self.total_matras
    }

    /// Vibhag layout.
    #[inline]
    pub fn vibhags(&self) -> &[TalaVibhag] {
        &self.vibhags
    }

    /// Resolve full [`TalaPosition`] at `tick` (allocation-free).
    pub fn position_at_tick(&self, tick: u64) -> Result<TalaPosition, TimelineError> {
        let step = tala_position_at_tick(tick, self.matra_ticks, self.total_matras)?;
        let mut vibhag_idx: u8 = 1;
        let mut marker = VibhagMarker::Sam;
        let mut vibhag_start_matra = 1u8;
        for (idx, v) in self.vibhags.iter().enumerate() {
            let end_matra = v.start_matra + v.matra_count;
            if step.matra >= v.start_matra && step.matra < end_matra {
                vibhag_idx = (idx + 1) as u8;
                marker = v.marker;
                vibhag_start_matra = v.start_matra;
                break;
            }
        }
        let is_sam = step.matra == 1 && step.tick_in_matra == 0;
        let is_vibhag_start = step.matra == vibhag_start_matra && step.tick_in_matra == 0;
        Ok(TalaPosition {
            avartan: step.avartan,
            matra: step.matra,
            vibhag: vibhag_idx,
            tick_in_matra: step.tick_in_matra,
            is_sam,
            is_vibhag_start,
            marker,
        })
    }
}

/// Segment interpolation mode for [`TempoPoint`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TempoCurve {
    /// Piecewise-constant tempo until the next [`TempoPoint`].
    Constant,
    /// Linear BPM ramp in ticks toward the next [`TempoPoint`].
    LinearRamp,
}

/// Validated tempo automation point (`bpm in [20.0, 400.0]`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TempoPoint {
    pub tick: u64,
    pub bpm: f64,
    pub curve: TempoCurve,
}

impl TempoPoint {
    /// Construct and validate a [`TempoPoint`].
    pub fn new(tick: u64, bpm: f64, curve: TempoCurve) -> Result<Self, TimelineError> {
        let bpm = validate_tempo_bpm(bpm)?;
        Ok(Self { tick, bpm, curve })
    }
}

/// Piecewise-constant / linear-ramp tempo map bounded to [`MAX_TEMPO_POINTS`].
#[derive(Debug, Clone, PartialEq)]
pub struct TempoMap {
    points: Vec<TempoPoint>,
}

impl TempoMap {
    /// Construct a single-point constant tempo map anchored at tick `0`.
    pub fn new(initial_bpm: f64) -> Result<Self, TimelineError> {
        let pt = TempoPoint::new(0, initial_bpm, TempoCurve::Constant)?;
        Ok(Self { points: vec![pt] })
    }

    /// Construct and validate a multi-point tempo map.
    ///
    /// Enforces `1 <= points.len() <= MAX_TEMPO_POINTS`, `points[0].tick == 0`,
    /// strictly increasing ticks, and `bpm in [20.0, 400.0]`.
    pub fn from_points(points: Vec<TempoPoint>) -> Result<Self, TimelineError> {
        if points.is_empty() {
            return Err(TimelineError::InvalidParameter {
                field: "points",
                reason: "TempoMap requires at least 1 tempo point at tick 0".to_string(),
            });
        }
        if points.len() > MAX_TEMPO_POINTS {
            return Err(TimelineError::LimitExceeded {
                limit: "MAX_TEMPO_POINTS",
                actual: points.len(),
                max: MAX_TEMPO_POINTS,
            });
        }
        let mut clean: Vec<TempoPoint> = Vec::with_capacity(points.len());
        for (i, pt) in points.into_iter().enumerate() {
            let p = TempoPoint::new(pt.tick, pt.bpm, pt.curve)?;
            if i == 0 {
                if p.tick != 0 {
                    return Err(TimelineError::InvalidParameter {
                        field: "points",
                        reason: format!("first tempo point must be at tick 0, got {}", p.tick),
                    });
                }
            } else if p.tick <= clean[i - 1].tick {
                return Err(TimelineError::InvalidParameter {
                    field: "points",
                    reason: format!(
                        "tempo point ticks must be strictly increasing ({} <= {})",
                        p.tick,
                        clean[i - 1].tick
                    ),
                });
            }
            clean.push(p);
        }
        Ok(Self { points: clean })
    }

    /// Transactionally insert or update a tempo point at `point.tick`.
    pub fn set_point(&mut self, point: TempoPoint) -> Result<(), TimelineError> {
        let p = TempoPoint::new(point.tick, point.bpm, point.curve)?;
        match self.points.binary_search_by_key(&p.tick, |pt| pt.tick) {
            Ok(idx) => {
                self.points[idx] = p;
                Ok(())
            }
            Err(idx) => {
                if self.points.len() >= MAX_TEMPO_POINTS {
                    return Err(TimelineError::LimitExceeded {
                        limit: "MAX_TEMPO_POINTS",
                        actual: self.points.len() + 1,
                        max: MAX_TEMPO_POINTS,
                    });
                }
                self.points.insert(idx, p);
                Ok(())
            }
        }
    }

    /// Tempo points in strictly ascending tick order.
    #[inline]
    pub fn points(&self) -> &[TempoPoint] {
        &self.points
    }

    /// Instantaneous BPM at `tick` (allocation-free).
    pub fn tempo_at_tick(&self, tick: u64) -> f64 {
        let idx = self.segment_index(tick);
        let p0 = self.points[idx];
        if p0.curve == TempoCurve::LinearRamp && idx + 1 < self.points.len() {
            let p1 = self.points[idx + 1];
            let span = (p1.tick - p0.tick) as f64;
            let dt = (tick - p0.tick) as f64;
            let frac = (dt / span).clamp(0.0, 1.0);
            p0.bpm + (p1.bpm - p0.bpm) * frac
        } else {
            p0.bpm
        }
    }

    /// Index of the active tempo segment containing `tick`.
    #[inline]
    pub fn segment_index(&self, tick: u64) -> usize {
        let pos = self.points.partition_point(|pt| pt.tick <= tick);
        pos.saturating_sub(1)
    }

    /// Exact elapsed seconds from tick `0` to `tick` across all constant and linear-ramp segments.
    pub fn tick_to_seconds(&self, tick: u64, ppqn: u16) -> Result<f64, TimelineError> {
        let ppqn = validate_ppqn(ppqn)?;
        let ppqn_f = f64::from(ppqn);
        let mut secs = 0.0f64;
        for i in 0..self.points.len() {
            let p0 = self.points[i];
            if tick <= p0.tick {
                break;
            }
            let seg_end = if i + 1 < self.points.len() {
                tick.min(self.points[i + 1].tick)
            } else {
                tick
            };
            let delta = (seg_end - p0.tick) as f64;
            if p0.curve == TempoCurve::LinearRamp && i + 1 < self.points.len() {
                let p1 = self.points[i + 1];
                let full_span = (p1.tick - p0.tick) as f64;
                let b_end = p0.bpm + (p1.bpm - p0.bpm) * (delta / full_span);
                let db = b_end - p0.bpm;
                if db.abs() <= 1.0e-6 {
                    let b_mid = 0.5 * (p0.bpm + b_end);
                    secs += (delta * 60.0) / (ppqn_f * b_mid);
                } else {
                    secs += (delta * 60.0 / (ppqn_f * db)) * (b_end / p0.bpm).ln();
                }
            } else {
                secs += (delta * 60.0) / (ppqn_f * p0.bpm);
            }
        }
        Ok(secs)
    }
}

/// Transport state, time signature, cycle loop region, tempo map, and *Tala* grid.
#[derive(Debug, Clone, PartialEq)]
pub struct Transport {
    state: TransportState,
    ppqn: u16,
    sample_rate_hz: f64,
    position_ticks: u64,
    sub_tick_phase: f64,
    position_samples: u64,
    loop_enabled: bool,
    loop_start_tick: u64,
    loop_end_tick: u64,
    time_signature: TimeSignature,
    tempo_map: TempoMap,
    tala: TalaGrid,
}

impl Transport {
    /// Construct a validated [`Transport`] in `Stopped` state at tick `0`.
    pub fn new(
        ppqn: u16,
        sample_rate_hz: f64,
        initial_bpm: f64,
    ) -> Result<Self, TimelineError> {
        let ppqn = validate_ppqn(ppqn)?;
        let sample_rate_hz = validate_sample_rate(sample_rate_hz)?;
        let tempo_map = TempoMap::new(initial_bpm)?;
        let time_signature = TimeSignature::new(4, 4)?;
        let default_loop_end = time_signature.ticks_per_bar(ppqn)?;
        let tala = TalaGrid::from_preset(TalaPreset::Teental, u64::from(ppqn))?;
        Ok(Self {
            state: TransportState::Stopped,
            ppqn,
            sample_rate_hz,
            position_ticks: 0,
            sub_tick_phase: 0.0,
            position_samples: 0,
            loop_enabled: false,
            loop_start_tick: 0,
            loop_end_tick: default_loop_end,
            time_signature,
            tempo_map,
            tala,
        })
    }

    #[inline]
    pub fn state(&self) -> TransportState {
        self.state
    }

    #[inline]
    pub fn ppqn(&self) -> u16 {
        self.ppqn
    }

    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    #[inline]
    pub fn position_ticks(&self) -> u64 {
        self.position_ticks
    }

    #[inline]
    pub fn sub_tick_phase(&self) -> f64 {
        self.sub_tick_phase
    }

    #[inline]
    pub fn position_samples(&self) -> u64 {
        self.position_samples
    }

    #[inline]
    pub fn loop_enabled(&self) -> bool {
        self.loop_enabled
    }

    #[inline]
    pub fn loop_start_tick(&self) -> u64 {
        self.loop_start_tick
    }

    #[inline]
    pub fn loop_end_tick(&self) -> u64 {
        self.loop_end_tick
    }

    #[inline]
    pub fn time_signature(&self) -> TimeSignature {
        self.time_signature
    }

    #[inline]
    pub fn tempo_map(&self) -> &TempoMap {
        &self.tempo_map
    }

    #[inline]
    pub fn tala(&self) -> &TalaGrid {
        &self.tala
    }

    /// Set transport state. Stopping resets playhead ticks/samples to `0`.
    pub fn set_state(&mut self, state: TransportState) {
        self.state = state;
        if state == TransportState::Stopped {
            self.position_ticks = 0;
            self.sub_tick_phase = 0.0;
            self.position_samples = 0;
        }
    }

    /// Seek playhead position in ticks, updating `position_samples` transactionally.
    pub fn locate_tick(&mut self, tick: u64) -> Result<(), TimelineError> {
        let secs = self.tempo_map.tick_to_seconds(tick, self.ppqn)?;
        let samples_f = (secs * self.sample_rate_hz).round();
        // `u64::MAX as f64` rounds up to 2^64 (18_446_744_073_709_551_616.0), so
        // reject >= 2^64 rather than > u64::MAX as f64 to avoid silent saturation.
        if !samples_f.is_finite() || !(0.0..18_446_744_073_709_551_616.0).contains(&samples_f) {
            return Err(TimelineError::ArithmeticOverflow {
                context: "Transport::locate_tick samples",
            });
        }
        self.position_ticks = tick;
        self.sub_tick_phase = 0.0;
        self.position_samples = samples_f as u64;
        Ok(())
    }

    /// Set cycle/loop bounds, enforcing `loop_start_tick < loop_end_tick`.
    pub fn set_loop_region(&mut self, start_tick: u64, end_tick: u64) -> Result<(), TimelineError> {
        if start_tick >= end_tick {
            return Err(TimelineError::InvalidParameter {
                field: "loop_end_tick",
                reason: format!("loop_start_tick ({start_tick}) must be < loop_end_tick ({end_tick})"),
            });
        }
        self.loop_start_tick = start_tick;
        self.loop_end_tick = end_tick;
        Ok(())
    }

    /// Enable or disable cycle looping (verifying `loop_start_tick < loop_end_tick`).
    pub fn set_loop_enabled(&mut self, enabled: bool) -> Result<(), TimelineError> {
        if enabled && self.loop_start_tick >= self.loop_end_tick {
            return Err(TimelineError::InvalidParameter {
                field: "loop_enabled",
                reason: "cannot enable loop with loop_start_tick >= loop_end_tick".to_string(),
            });
        }
        self.loop_enabled = enabled;
        Ok(())
    }

    /// Transactionally set time signature (validating `ticks_per_bar` at current PPQN).
    pub fn set_time_signature(&mut self, sig: TimeSignature) -> Result<(), TimelineError> {
        let valid = TimeSignature::new(sig.numerator, sig.denominator)?;
        let _ = valid.ticks_per_bar(self.ppqn)?;
        self.time_signature = valid;
        Ok(())
    }

    /// Transactionally replace the tempo map.
    pub fn set_tempo_map(&mut self, tempo_map: TempoMap) -> Result<(), TimelineError> {
        let validated = TempoMap::from_points(tempo_map.points().to_vec())?;
        self.tempo_map = validated;
        Ok(())
    }

    /// Transactionally replace the *Tala* grid.
    pub fn set_tala(&mut self, tala: TalaGrid) -> Result<(), TimelineError> {
        let pairs: Vec<(u8, VibhagMarker)> = tala
            .vibhags()
            .iter()
            .map(|v| (v.matra_count, v.marker))
            .collect();
        let validated = TalaGrid::custom(tala.matra_ticks(), &pairs)?;
        self.tala = validated;
        Ok(())
    }

    /// Current bar/beat/tick at `position_ticks`.
    pub fn current_bar_beat_tick(&self) -> Result<BarBeatTick, TimelineError> {
        tick_to_bar_beat_tick(
            self.position_ticks,
            self.ppqn,
            self.time_signature.numerator,
            self.time_signature.denominator,
        )
    }

    /// Current Indian *Tala* position at `position_ticks`.
    pub fn current_tala_position(&self) -> Result<TalaPosition, TimelineError> {
        self.tala.position_at_tick(self.position_ticks)
    }

    /// Internal cursor update committed only after `schedule_block` succeeds.
    pub(crate) fn commit_cursor(&mut self, position_ticks: u64, sub_tick_phase: f64, position_samples: u64) {
        self.position_ticks = position_ticks;
        self.sub_tick_phase = if sub_tick_phase == 0.0 { 0.0 } else { sub_tick_phase };
        self.position_samples = position_samples;
    }
}
