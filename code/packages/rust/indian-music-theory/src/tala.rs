//! # Tala Engine & Deterministic Tihai Solver (`IND01`)
//!
//! Models Hindustani and Carnatic rhythmic cycles (*Tala*):
//!
//! - **12 Canonical *Talas***:
//!   - Hindustani: *Teental* (16), *Ektaal* (12), *Jhaptaal* (10), *Rupak* (7),
//!     *Dadra* (6), *Keherwa* (8), *Ada Chautaal* (14), *Dhamar* (14).
//!   - Carnatic: *Adi Tala* (8), *Rupaka* (3), *Misra Chapu* (7), *Khanda Chapu* (5).
//! - **Subdivisions & Markers**: *Vibhag* / *Anga* spans, *Sam*, *Tali*, *Khali*.
//! - **Tempo & Subdivision**: *Laya* (*Vilambit*, *Madhya*, *Drut*) and
//!   *Layakari* (*Barabar* 1/1, *Dugun* 2/1, *Tigun* 3/1, *Chaugun* 4/1,
//!   *Aadi* 3/2, *Kuadi* 5/4, *Biadi* 7/4).
//! - **Deterministic *Tihai* Solver**:
//!   Given cycle length `total_beats`, phrase length `phrase_beats` (*palla*),
//!   and rest gap `gap_beats` (*dam*), computes `total_span = 3 * p + 2 * g`,
//!   `cycles_spanned`, and `start_beat` landing cleanly on *Sam* (beat `0`).

use crate::error::MusicTheoryError;
use crate::shruti::RationalRatio;

/// Maximum allowed Tala cycle beat count (`CWE-400`).
pub const MAX_TALA_BEATS: u64 = 1_000_000;

/// Maximum allowed Tihai phrase or gap beat count (`CWE-400`).
pub const MAX_TIHAI_BEATS: u64 = 1_000_000;

/// Maximum Tihai candidate results returned by [`find_tihai_candidates`] (`CWE-400`).
pub const MAX_TIHAI_RESULTS: usize = 4096;

/// Beat marker within a *Tala* cycle (*Avartan*).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BeatMarker {
    /// First beat of the cycle (*Sam*).
    Sam,
    /// Clapped accent (*Tali*) with its clap number.
    Tali(u8),
    /// Unclapped wave (*Khali*).
    Khali,
    /// Unaccented beat within a *Vibhag* / *Anga*.
    Beat,
}

/// Structural division type (*Vibhag* for Hindustani, *Anga* for Carnatic).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AngaKind {
    /// Hindustani *Vibhag* division.
    Vibhag,
    /// Carnatic *Laghu* (1 clap + finger counts).
    Laghu(u8),
    /// Carnatic *Drutam* (clap + wave = 2 aksharas).
    Drutam,
    /// Carnatic *Anudrutam* (single clap = 1 akshara).
    Anudrutam,
    /// Carnatic *Chapu* asymmetric division.
    Chapu,
}

/// One structural division (*Vibhag* or *Anga*) inside a *Tala*.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TalaDivision {
    pub beats: u8,
    pub start_marker: BeatMarker,
    pub anga: AngaKind,
}

/// Classical tempo tier (*Laya*).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Laya {
    /// Slow tempo (approx. 30..=60 BPM).
    Vilambit,
    /// Medium tempo (approx. 61..=140 BPM).
    Madhya,
    /// Fast tempo (approx. 141..=320 BPM).
    Drut,
}

impl Laya {
    /// Canonical representative tempo in beats per minute (BPM).
    #[must_use]
    pub const fn default_bpm(self) -> f64 {
        match self {
            Self::Vilambit => 45.0,
            Self::Madhya => 100.0,
            Self::Drut => 200.0,
        }
    }
}

/// Rhythmic density multiplier (*Layakari*) expressed as an exact rational ratio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Layakari {
    /// `1/1` (one stroke per beat).
    Barabar,
    /// `2/1` (two strokes per beat).
    Dugun,
    /// `3/1` (three strokes per beat).
    Tigun,
    /// `4/1` (four strokes per beat).
    Chaugun,
    /// `3/2` (*Aadi* / *Deedh-gun*).
    Aadi,
    /// `5/4` (*Kuadi*).
    Kuadi,
    /// `7/4` (*Biadi*).
    Biadi,
}

impl Layakari {
    /// Return the exact rational speed multiplier for this *Layakari*.
    #[must_use]
    pub const fn ratio(self) -> RationalRatio {
        match self {
            Self::Barabar => RationalRatio::from_reduced(1, 1),
            Self::Dugun => RationalRatio::from_reduced(2, 1),
            Self::Tigun => RationalRatio::from_reduced(3, 1),
            Self::Chaugun => RationalRatio::from_reduced(4, 1),
            Self::Aadi => RationalRatio::from_reduced(3, 2),
            Self::Kuadi => RationalRatio::from_reduced(5, 4),
            Self::Biadi => RationalRatio::from_reduced(7, 4),
        }
    }
}

/// Identifiers for the 12 canonical Hindustani and Carnatic *Talas*.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TalaId {
    Teental,
    Ektaal,
    Jhaptaal,
    Rupak,
    Dadra,
    Keherwa,
    AdaChautaal,
    Dhamar,
    AdiTala,
    RupakaCarnatic,
    MisraChapu,
    KhandaChapu,
}

/// Definition of a canonical *Tala*.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tala {
    pub id: TalaId,
    pub name: &'static str,
    pub total_beats: u8,
    pub divisions: &'static [TalaDivision],
}

impl Tala {
    /// Expand the full per-beat marker sequence of length `total_beats`.
    #[must_use]
    pub fn beat_markers(&self) -> Vec<BeatMarker> {
        let mut markers = Vec::with_capacity(self.total_beats as usize);
        for div in self.divisions {
            for beat_in_div in 0..div.beats {
                if beat_in_div == 0 {
                    markers.push(div.start_marker);
                } else {
                    markers.push(BeatMarker::Beat);
                }
            }
        }
        markers
    }

    /// Return the duration of one *Avartan* (cycle) in seconds at `bpm` and `layakari`.
    pub fn cycle_duration_seconds(
        &self,
        bpm: f64,
        layakari: Layakari,
    ) -> Result<f64, MusicTheoryError> {
        if !bpm.is_finite() || !(10.0..=1000.0).contains(&bpm) {
            return Err(MusicTheoryError::invalid_input(format!(
                "bpm must be finite and within [10.0, 1000.0], got {bpm}"
            )));
        }
        let mult = layakari.ratio().to_f64();
        let secs = (self.total_beats as f64) * 60.0 / (bpm * mult);
        if !secs.is_finite() || secs <= 0.0 {
            return Err(MusicTheoryError::overflow("invalid cycle duration"));
        }
        Ok(secs)
    }
}

const TEENTAL_DIVS: &[TalaDivision] = &[
    TalaDivision { beats: 4, start_marker: BeatMarker::Sam, anga: AngaKind::Vibhag },
    TalaDivision { beats: 4, start_marker: BeatMarker::Tali(2), anga: AngaKind::Vibhag },
    TalaDivision { beats: 4, start_marker: BeatMarker::Khali, anga: AngaKind::Vibhag },
    TalaDivision { beats: 4, start_marker: BeatMarker::Tali(3), anga: AngaKind::Vibhag },
];

const EKTAAL_DIVS: &[TalaDivision] = &[
    TalaDivision { beats: 2, start_marker: BeatMarker::Sam, anga: AngaKind::Vibhag },
    TalaDivision { beats: 2, start_marker: BeatMarker::Khali, anga: AngaKind::Vibhag },
    TalaDivision { beats: 2, start_marker: BeatMarker::Tali(2), anga: AngaKind::Vibhag },
    TalaDivision { beats: 2, start_marker: BeatMarker::Khali, anga: AngaKind::Vibhag },
    TalaDivision { beats: 2, start_marker: BeatMarker::Tali(3), anga: AngaKind::Vibhag },
    TalaDivision { beats: 2, start_marker: BeatMarker::Tali(4), anga: AngaKind::Vibhag },
];

const JHAPTAAL_DIVS: &[TalaDivision] = &[
    TalaDivision { beats: 2, start_marker: BeatMarker::Sam, anga: AngaKind::Vibhag },
    TalaDivision { beats: 3, start_marker: BeatMarker::Tali(2), anga: AngaKind::Vibhag },
    TalaDivision { beats: 2, start_marker: BeatMarker::Khali, anga: AngaKind::Vibhag },
    TalaDivision { beats: 3, start_marker: BeatMarker::Tali(3), anga: AngaKind::Vibhag },
];

const RUPAK_DIVS: &[TalaDivision] = &[
    // Rupak uniquely begins with Khali at Sam (beat 0).
    TalaDivision { beats: 3, start_marker: BeatMarker::Khali, anga: AngaKind::Vibhag },
    TalaDivision { beats: 2, start_marker: BeatMarker::Tali(2), anga: AngaKind::Vibhag },
    TalaDivision { beats: 2, start_marker: BeatMarker::Tali(3), anga: AngaKind::Vibhag },
];

const DADRA_DIVS: &[TalaDivision] = &[
    TalaDivision { beats: 3, start_marker: BeatMarker::Sam, anga: AngaKind::Vibhag },
    TalaDivision { beats: 3, start_marker: BeatMarker::Khali, anga: AngaKind::Vibhag },
];

const KEHERWA_DIVS: &[TalaDivision] = &[
    TalaDivision { beats: 4, start_marker: BeatMarker::Sam, anga: AngaKind::Vibhag },
    TalaDivision { beats: 4, start_marker: BeatMarker::Khali, anga: AngaKind::Vibhag },
];

const ADA_CHAUTAAL_DIVS: &[TalaDivision] = &[
    TalaDivision { beats: 2, start_marker: BeatMarker::Sam, anga: AngaKind::Vibhag },
    TalaDivision { beats: 2, start_marker: BeatMarker::Tali(2), anga: AngaKind::Vibhag },
    TalaDivision { beats: 2, start_marker: BeatMarker::Khali, anga: AngaKind::Vibhag },
    TalaDivision { beats: 2, start_marker: BeatMarker::Tali(3), anga: AngaKind::Vibhag },
    TalaDivision { beats: 2, start_marker: BeatMarker::Khali, anga: AngaKind::Vibhag },
    TalaDivision { beats: 2, start_marker: BeatMarker::Tali(4), anga: AngaKind::Vibhag },
    TalaDivision { beats: 2, start_marker: BeatMarker::Khali, anga: AngaKind::Vibhag },
];

const DHAMAR_DIVS: &[TalaDivision] = &[
    TalaDivision { beats: 5, start_marker: BeatMarker::Sam, anga: AngaKind::Vibhag },
    TalaDivision { beats: 2, start_marker: BeatMarker::Tali(2), anga: AngaKind::Vibhag },
    TalaDivision { beats: 3, start_marker: BeatMarker::Khali, anga: AngaKind::Vibhag },
    TalaDivision { beats: 4, start_marker: BeatMarker::Tali(3), anga: AngaKind::Vibhag },
];

const ADI_TALA_DIVS: &[TalaDivision] = &[
    TalaDivision { beats: 4, start_marker: BeatMarker::Sam, anga: AngaKind::Laghu(4) },
    TalaDivision { beats: 2, start_marker: BeatMarker::Tali(2), anga: AngaKind::Drutam },
    TalaDivision { beats: 2, start_marker: BeatMarker::Tali(3), anga: AngaKind::Drutam },
];

const RUPAKA_CARNATIC_DIVS: &[TalaDivision] = &[
    TalaDivision { beats: 1, start_marker: BeatMarker::Sam, anga: AngaKind::Drutam },
    TalaDivision { beats: 2, start_marker: BeatMarker::Tali(2), anga: AngaKind::Laghu(4) },
];

const MISRA_CHAPU_DIVS: &[TalaDivision] = &[
    TalaDivision { beats: 3, start_marker: BeatMarker::Sam, anga: AngaKind::Chapu },
    TalaDivision { beats: 2, start_marker: BeatMarker::Tali(2), anga: AngaKind::Chapu },
    TalaDivision { beats: 2, start_marker: BeatMarker::Tali(3), anga: AngaKind::Chapu },
];

const KHANDA_CHAPU_DIVS: &[TalaDivision] = &[
    TalaDivision { beats: 2, start_marker: BeatMarker::Sam, anga: AngaKind::Chapu },
    TalaDivision { beats: 1, start_marker: BeatMarker::Tali(2), anga: AngaKind::Chapu },
    TalaDivision { beats: 2, start_marker: BeatMarker::Tali(3), anga: AngaKind::Chapu },
];

/// All 12 canonical Hindustani & Carnatic *Talas*.
pub const CANONICAL_TALAS: &[Tala] = &[
    Tala { id: TalaId::Teental,        name: "Teental",       total_beats: 16, divisions: TEENTAL_DIVS },
    Tala { id: TalaId::Ektaal,         name: "Ektaal",        total_beats: 12, divisions: EKTAAL_DIVS },
    Tala { id: TalaId::Jhaptaal,       name: "Jhaptaal",      total_beats: 10, divisions: JHAPTAAL_DIVS },
    Tala { id: TalaId::Rupak,          name: "Rupak",         total_beats: 7,  divisions: RUPAK_DIVS },
    Tala { id: TalaId::Dadra,          name: "Dadra",         total_beats: 6,  divisions: DADRA_DIVS },
    Tala { id: TalaId::Keherwa,        name: "Keherwa",       total_beats: 8,  divisions: KEHERWA_DIVS },
    Tala { id: TalaId::AdaChautaal,    name: "Ada Chautaal",  total_beats: 14, divisions: ADA_CHAUTAAL_DIVS },
    Tala { id: TalaId::Dhamar,         name: "Dhamar",        total_beats: 14, divisions: DHAMAR_DIVS },
    Tala { id: TalaId::AdiTala,        name: "Adi Tala",      total_beats: 8,  divisions: ADI_TALA_DIVS },
    Tala { id: TalaId::RupakaCarnatic, name: "Rupaka",        total_beats: 3,  divisions: RUPAKA_CARNATIC_DIVS },
    Tala { id: TalaId::MisraChapu,     name: "Misra Chapu",   total_beats: 7,  divisions: MISRA_CHAPU_DIVS },
    Tala { id: TalaId::KhandaChapu,    name: "Khanda Chapu",  total_beats: 5,  divisions: KHANDA_CHAPU_DIVS },
];

/// Look up a canonical *Tala* by [`TalaId`].
#[must_use]
pub fn get_tala(id: TalaId) -> &'static Tala {
    for tala in CANONICAL_TALAS {
        if tala.id == id {
            return tala;
        }
    }
    &CANONICAL_TALAS[0]
}

/// Solution emitted by [`tihai_solve`] for a 3-repetition *Tihai* (`3 * palla + 2 * dam`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TihaiPlan {
    /// Total duration of 3 phrases + 2 gaps: `3 * phrase_beats + 2 * gap_beats`.
    pub total_span: u64,
    /// Minimum number of Tala cycles spanned (`ceil(total_span / total_beats)`).
    pub cycles_spanned: u64,
    /// 0-indexed beat in the starting cycle so the Tihai lands cleanly on *Sam* (`0`).
    pub start_beat: u64,
}

/// Deterministically solve a *Tihai* landing cleanly on *Sam* (`0`) with checked arithmetic (Warrant-bound).
///
/// Rejects `total_beats == 0`, `total_beats > MAX_TALA_BEATS`, `phrase_beats == 0`,
/// `phrase_beats > MAX_TIHAI_BEATS`, and `gap_beats > MAX_TIHAI_BEATS`.
///
/// # Examples
///
/// ```
/// use indian_music_theory::tihai_solve;
/// let plan = tihai_solve(16, 5, 1).unwrap();
/// assert_eq!(plan.total_span, 17);
/// assert_eq!(plan.cycles_spanned, 2);
/// assert_eq!(plan.start_beat, 15);
/// assert_eq!((plan.start_beat + plan.total_span) % 16, 0);
/// ```
pub fn tihai_solve(
    total_beats: u64,
    phrase_beats: u64,
    gap_beats: u64,
) -> Result<TihaiPlan, MusicTheoryError> {
    if total_beats == 0 || total_beats > MAX_TALA_BEATS {
        return Err(MusicTheoryError::invalid_input(format!(
            "total_beats must be in 1..={MAX_TALA_BEATS}, got {total_beats}"
        )));
    }
    if phrase_beats == 0 || phrase_beats > MAX_TIHAI_BEATS {
        return Err(MusicTheoryError::invalid_input(format!(
            "phrase_beats must be in 1..={MAX_TIHAI_BEATS}, got {phrase_beats}"
        )));
    }
    if gap_beats > MAX_TIHAI_BEATS {
        return Err(MusicTheoryError::invalid_input(format!(
            "gap_beats must be <= {MAX_TIHAI_BEATS}, got {gap_beats}"
        )));
    }

    let p3 = phrase_beats
        .checked_mul(3)
        .ok_or_else(|| MusicTheoryError::overflow("phrase_beats * 3 overflow"))?;
    let g2 = gap_beats
        .checked_mul(2)
        .ok_or_else(|| MusicTheoryError::overflow("gap_beats * 2 overflow"))?;
    let total_span = p3
        .checked_add(g2)
        .ok_or_else(|| MusicTheoryError::overflow("tihai total_span overflow"))?;

    let cycles_spanned = total_span
        .checked_add(total_beats - 1)
        .ok_or_else(|| MusicTheoryError::overflow("tihai cycles numerator overflow"))?
        / total_beats;
    let cycle_total = cycles_spanned
        .checked_mul(total_beats)
        .ok_or_else(|| MusicTheoryError::overflow("tihai cycle_total overflow"))?;
    let start_beat = (cycle_total - total_span) % total_beats;

    Ok(TihaiPlan {
        total_span,
        cycles_spanned,
        start_beat,
    })
}

/// Enumerate valid `(phrase_beats, gap_beats, TihaiPlan)` candidates for a cycle length (bounded).
pub fn find_tihai_candidates(
    total_beats: u64,
    max_cycles: u64,
    max_gap: u64,
    exact_sam_start_only: bool,
) -> Result<Vec<(u64, u64, TihaiPlan)>, MusicTheoryError> {
    if total_beats == 0 || total_beats > MAX_TALA_BEATS {
        return Err(MusicTheoryError::invalid_input(
            "total_beats must be in 1..=MAX_TALA_BEATS",
        ));
    }
    if max_cycles == 0 || max_cycles > 64 {
        return Err(MusicTheoryError::invalid_input(
            "max_cycles must be in 1..=64",
        ));
    }
    if max_gap > 128 {
        return Err(MusicTheoryError::invalid_input(
            "max_gap must be <= 128",
        ));
    }

    let max_span = total_beats.saturating_mul(max_cycles).min(MAX_TIHAI_BEATS);
    let mut results = Vec::new();
    let max_phrase = max_span / 3;

    for phrase in 1..=max_phrase {
        for gap in 0..=max_gap {
            let span = 3 * phrase + 2 * gap;
            if span > max_span {
                break;
            }
            let plan = tihai_solve(total_beats, phrase, gap)?;
            if exact_sam_start_only && plan.start_beat != 0 {
                continue;
            }
            if results.len() >= MAX_TIHAI_RESULTS {
                return Ok(results);
            }
            results.push((phrase, gap, plan));
        }
    }

    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_talas_sum_divisions_to_total_beats() {
        assert_eq!(CANONICAL_TALAS.len(), 12);
        for tala in CANONICAL_TALAS {
            let sum: u8 = tala.divisions.iter().map(|d| d.beats).sum();
            assert_eq!(sum, tala.total_beats, "mismatch for {}", tala.name);
            assert_eq!(tala.beat_markers().len(), tala.total_beats as usize);
        }
    }

    #[test]
    fn tihai_always_lands_on_sam() {
        for &beats in &[3u64, 5, 6, 7, 8, 10, 12, 14, 16] {
            let candidates = find_tihai_candidates(beats, 2, 4, true).unwrap();
            assert!(!candidates.is_empty());
            for (p, g, plan) in candidates {
                assert_eq!(plan.start_beat, 0);
                assert_eq!((plan.start_beat + plan.total_span) % beats, 0);
                assert_eq!(plan.total_span, 3 * p + 2 * g);
            }
        }
    }
}
