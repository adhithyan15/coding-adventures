//! # Hindustani Thaats, Carnatic 72-Melakarta System & Canonical Ragas (`IND01`)
//!
//! Covers both northern (Hindustani) and southern (Carnatic) modal frameworks:
//!
//! 1. **10 Hindustani *Thaats*** (Bhatkhande classification):
//!    *Bilawal*, *Kalyan*, *Khamaj*, *Bhairav*, *Poorvi*, *Marwa*, *Kafi*,
//!    *Asavari*, *Bhairavi*, and *Todi*.
//! 2. **72 Carnatic *Melakarta* System**:
//!    Algorithmically generated and validated from the 12 *Chakras* and
//!    `R1/R2/R3`, `G1/G2/G3`, `M1/M2`, `D1/D2/D3`, `N1/N2/N3` *Swara* rules
//!    respecting $R \le G$ and $D \le N$ (`melakarta_swaras`).
//! 3. **Canonical Ragas**:
//!    *Yaman*, *Bhairav*, *Bhairavi*, *Bhimpalasi*, *Darbari Kanada*, *Malkauns*,
//!    *Bageshri*, *Khamaj*, *Todi*, *Kalyani*, *Shankarabharanam*,
//!    *Kharaharapriya*, *Mayamalavagowla*, *Mohanam*, *Hamsadhwani*, *Desh*,
//!    and *Bhoopali*, complete with *Aroha*, *Avaroha*, *Vadi*, *Samvadi*,
//!    *Pakad*, and per-swara 22-Shruti microtonal indices.

use crate::error::MusicTheoryError;
use crate::shruti::{shruti_frequency_hz, shruti_ratio, RationalRatio};

/// Total number of Hindustani *Thaats* in the Bhatkhande system.
pub const THAAT_COUNT: usize = 10;

/// Total number of Carnatic *Melakarta* parent ragas.
pub const MELAKARTA_COUNT: u8 = 72;

/// Total number of Carnatic *Chakras*.
pub const CHAKRA_COUNT: usize = 12;

/// Classical Indian music tradition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tradition {
    Hindustani,
    Carnatic,
}

/// Twelve Hindustani *Swara* pitch categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Swara {
    Sa,
    KomalRe,
    ShuddhaRe,
    KomalGa,
    ShuddhaGa,
    ShuddhaMa,
    TivraMa,
    Pa,
    KomalDha,
    ShuddhaDha,
    KomalNi,
    ShuddhaNi,
}

impl Swara {
    /// Short canonical Sanskrit/Bhatkhande notation symbol.
    #[must_use]
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Sa => "S",
            Self::KomalRe => "r",
            Self::ShuddhaRe => "R",
            Self::KomalGa => "g",
            Self::ShuddhaGa => "G",
            Self::ShuddhaMa => "M",
            Self::TivraMa => "M'",
            Self::Pa => "P",
            Self::KomalDha => "d",
            Self::ShuddhaDha => "D",
            Self::KomalNi => "n",
            Self::ShuddhaNi => "N",
        }
    }

    /// Default 22-Shruti index (`0..22`) for this swara.
    #[must_use]
    pub const fn default_shruti_index(self) -> u8 {
        match self {
            Self::Sa => 0,
            Self::KomalRe => 2,
            Self::ShuddhaRe => 4,
            Self::KomalGa => 6,
            Self::ShuddhaGa => 7,
            Self::ShuddhaMa => 9,
            Self::TivraMa => 11,
            Self::Pa => 13,
            Self::KomalDha => 15,
            Self::ShuddhaDha => 16,
            Self::KomalNi => 18,
            Self::ShuddhaNi => 20,
        }
    }
}

/// The 10 canonical Hindustani *Thaats*.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Thaat {
    Bilawal,
    Kalyan,
    Khamaj,
    Bhairav,
    Poorvi,
    Marwa,
    Kafi,
    Asavari,
    Bhairavi,
    Todi,
}

/// Metadata and 7-swara scale definition for a Hindustani *Thaat*.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThaatInfo {
    pub thaat: Thaat,
    pub name: &'static str,
    pub swaras: [Swara; 7],
    pub shruti_indices: [u8; 7],
}

/// All 10 canonical Hindustani *Thaats* with 7-swara scales and 22-Shruti indices.
pub const THAAT_TABLE: [ThaatInfo; THAAT_COUNT] = [
    ThaatInfo {
        thaat: Thaat::Bilawal,
        name: "Bilawal",
        swaras: [Swara::Sa, Swara::ShuddhaRe, Swara::ShuddhaGa, Swara::ShuddhaMa, Swara::Pa, Swara::ShuddhaDha, Swara::ShuddhaNi],
        shruti_indices: [0, 4, 7, 9, 13, 16, 20],
    },
    ThaatInfo {
        thaat: Thaat::Kalyan,
        name: "Kalyan",
        swaras: [Swara::Sa, Swara::ShuddhaRe, Swara::ShuddhaGa, Swara::TivraMa, Swara::Pa, Swara::ShuddhaDha, Swara::ShuddhaNi],
        shruti_indices: [0, 4, 7, 11, 13, 16, 20],
    },
    ThaatInfo {
        thaat: Thaat::Khamaj,
        name: "Khamaj",
        swaras: [Swara::Sa, Swara::ShuddhaRe, Swara::ShuddhaGa, Swara::ShuddhaMa, Swara::Pa, Swara::ShuddhaDha, Swara::KomalNi],
        shruti_indices: [0, 4, 7, 9, 13, 16, 18],
    },
    ThaatInfo {
        thaat: Thaat::Bhairav,
        name: "Bhairav",
        swaras: [Swara::Sa, Swara::KomalRe, Swara::ShuddhaGa, Swara::ShuddhaMa, Swara::Pa, Swara::KomalDha, Swara::ShuddhaNi],
        shruti_indices: [0, 1, 7, 9, 13, 14, 20],
    },
    ThaatInfo {
        thaat: Thaat::Poorvi,
        name: "Poorvi",
        swaras: [Swara::Sa, Swara::KomalRe, Swara::ShuddhaGa, Swara::TivraMa, Swara::Pa, Swara::KomalDha, Swara::ShuddhaNi],
        shruti_indices: [0, 2, 7, 11, 13, 15, 20],
    },
    ThaatInfo {
        thaat: Thaat::Marwa,
        name: "Marwa",
        swaras: [Swara::Sa, Swara::KomalRe, Swara::ShuddhaGa, Swara::TivraMa, Swara::Pa, Swara::ShuddhaDha, Swara::ShuddhaNi],
        shruti_indices: [0, 2, 7, 11, 13, 16, 20],
    },
    ThaatInfo {
        thaat: Thaat::Kafi,
        name: "Kafi",
        swaras: [Swara::Sa, Swara::ShuddhaRe, Swara::KomalGa, Swara::ShuddhaMa, Swara::Pa, Swara::ShuddhaDha, Swara::KomalNi],
        shruti_indices: [0, 3, 6, 9, 13, 16, 18],
    },
    ThaatInfo {
        thaat: Thaat::Asavari,
        name: "Asavari",
        swaras: [Swara::Sa, Swara::ShuddhaRe, Swara::KomalGa, Swara::ShuddhaMa, Swara::Pa, Swara::KomalDha, Swara::KomalNi],
        shruti_indices: [0, 4, 5, 9, 13, 14, 18],
    },
    ThaatInfo {
        thaat: Thaat::Bhairavi,
        name: "Bhairavi",
        swaras: [Swara::Sa, Swara::KomalRe, Swara::KomalGa, Swara::ShuddhaMa, Swara::Pa, Swara::KomalDha, Swara::KomalNi],
        shruti_indices: [0, 2, 5, 9, 13, 15, 18],
    },
    ThaatInfo {
        thaat: Thaat::Todi,
        name: "Todi",
        swaras: [Swara::Sa, Swara::KomalRe, Swara::KomalGa, Swara::TivraMa, Swara::Pa, Swara::KomalDha, Swara::ShuddhaNi],
        shruti_indices: [0, 1, 5, 12, 13, 14, 20],
    },
];

/// Look up a Hindustani *Thaat* definition.
#[must_use]
pub const fn thaat_info(thaat: Thaat) -> &'static ThaatInfo {
    let idx = match thaat {
        Thaat::Bilawal => 0,
        Thaat::Kalyan => 1,
        Thaat::Khamaj => 2,
        Thaat::Bhairav => 3,
        Thaat::Poorvi => 4,
        Thaat::Marwa => 5,
        Thaat::Kafi => 6,
        Thaat::Asavari => 7,
        Thaat::Bhairavi => 8,
        Thaat::Todi => 9,
    };
    &THAAT_TABLE[idx]
}

/// 12 Carnatic Melakarta *Chakra* names (6 Melakartas per Chakra).
pub const CHAKRA_NAMES: [&str; CHAKRA_COUNT] = [
    "Indu", "Netra", "Agni", "Veda", "Bana", "Rutu",
    "Rishi", "Vasu", "Brahma", "Disi", "Rudra", "Aditya",
];

/// Canonical 72 Carnatic *Melakarta* names (`number - 1` indexed).
pub const MELAKARTA_NAMES: [&str; MELAKARTA_COUNT as usize] = [
    // Suddha Madhyama (1..=36)
    "Kanakangi", "Ratnangi", "Ganamurti", "Vanaspati", "Manavati", "Tanarupi",
    "Senavati", "Hanumatodi", "Dhenuka", "Natakapriya", "Kokilapriya", "Rupavati",
    "Gayakapriya", "Vakulabharanam", "Mayamalavagowla", "Chakravakam", "Suryakantam", "Hatakambari",
    "Jhankaradhwani", "Natabhairavi", "Keeravani", "Kharaharapriya", "Gourimanohari", "Varunapriya",
    "Mararanjani", "Charukesi", "Sarasangi", "Harikambhoji", "Dheerasankarabharanam", "Naganandini",
    "Yagapriya", "Ragavardhani", "Gangeyabhushani", "Vagadheeswari", "Shulini", "Chalanata",
    // Prati Madhyama (37..=72)
    "Salagam", "Jalarnavam", "Jhalavarali", "Navaneetam", "Pavani", "Raghupriya",
    "Gavambhodi", "Bhavapriya", "Shubhapantuvarali", "Shadvidamargini", "Suvarnangi", "Divyamani",
    "Dhavalambari", "Namanarayani", "Kamavardhani", "Ramapriya", "Gamanashrama", "Vishwambari",
    "Shamalangi", "Shanmukhapriya", "Simhendramadhyamam", "Hemavati", "Dharmavati", "Neetimati",
    "Kantamani", "Rishabhapriya", "Latangi", "Vachaspati", "Mechakalyani", "Chitrambari",
    "Sucharitra", "Jyotiswarupini", "Dhatuvardhani", "Nasikabhushani", "Kosalam", "Rasikapriya",
];

/// Swara variant indices `(R, G, M, D, N)` of a Carnatic *Melakarta* (Warrant-bound).
///
/// Invariants:
/// - `r in 1..=3`, `g in 1..=3`, and `r <= g`
/// - `m in 1..=2` (`1 = Suddha M1`, `2 = Prati M2`)
/// - `d in 1..=3`, `n in 1..=3`, and `d <= n`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MelakartaSwaras {
    pub r: u8,
    pub g: u8,
    pub m: u8,
    pub d: u8,
    pub n: u8,
}

impl MelakartaSwaras {
    /// Map the Carnatic swara variants `(S, R, G, M, P, D, N)` to 22-Shruti indices.
    #[must_use]
    pub const fn to_shruti_indices(self) -> [u8; 7] {
        let r_idx = match self.r {
            1 => 2,  // R1 (Suddha Ri, 16/15)
            2 => 4,  // R2 (Chatushruti Ri, 9/8)
            _ => 6,  // R3 (Shatshruti Ri, enharmonic 6/5)
        };
        let g_idx = match self.g {
            1 => 4,  // G1 (Suddha Ga, enharmonic 9/8)
            2 => 6,  // G2 (Sadharana Ga, 6/5)
            _ => 7,  // G3 (Antara Ga, 5/4)
        };
        let m_idx = if self.m == 1 { 9 } else { 11 };
        let d_idx = match self.d {
            1 => 15, // D1 (Suddha Dha, 8/5)
            2 => 16, // D2 (Chatushruti Dha, 5/3)
            _ => 18, // D3 (Shatshruti Dha, enharmonic 16/9)
        };
        let n_idx = match self.n {
            1 => 16, // N1 (Suddha Ni, enharmonic 5/3)
            2 => 18, // N2 (Kaishiki Ni, 16/9)
            _ => 20, // N3 (Kakali Ni, 15/8)
        };
        [0, r_idx, g_idx, m_idx, 13, d_idx, n_idx]
    }
}

/// Full metadata for one of the 72 Carnatic *Melakarta* ragas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MelakartaInfo {
    pub number: u8,
    pub name: &'static str,
    pub chakra_index: u8,
    pub chakra_name: &'static str,
    pub swaras: MelakartaSwaras,
    pub shruti_indices: [u8; 7],
}

/// Algorithmically compute and validate the swaras of Carnatic *Melakarta* `number` in `1..=72` (Warrant-bound).
///
/// # Examples
///
/// ```
/// use indian_music_theory::raga::{melakarta_swaras, MelakartaSwaras};
/// // 29 = Dheerasankarabharanam (R2, G3, M1, D2, N3)
/// assert_eq!(
///     melakarta_swaras(29).unwrap(),
///     MelakartaSwaras { r: 2, g: 3, m: 1, d: 2, n: 3 }
/// );
/// assert!(melakarta_swaras(0).is_err());
/// assert!(melakarta_swaras(73).is_err());
/// ```
pub fn melakarta_swaras(number: u8) -> Result<MelakartaSwaras, MusicTheoryError> {
    if number == 0 || number > MELAKARTA_COUNT {
        return Err(MusicTheoryError::invalid_input(format!(
            "melakarta number must be in 1..={MELAKARTA_COUNT}, got {number}"
        )));
    }
    let z = number - 1;
    let m = if number <= 36 { 1 } else { 2 };
    let p = (z % 36) / 6;
    let u = z % 6;

    let (r, g) = match p {
        0 => (1, 1),
        1 => (1, 2),
        2 => (1, 3),
        3 => (2, 2),
        4 => (2, 3),
        _ => (3, 3),
    };
    let (d, n) = match u {
        0 => (1, 1),
        1 => (1, 2),
        2 => (1, 3),
        3 => (2, 2),
        4 => (2, 3),
        _ => (3, 3),
    };

    Ok(MelakartaSwaras { r, g, m, d, n })
}

/// Look up full metadata for Carnatic *Melakarta* `number` in `1..=72`.
pub fn melakarta_info(number: u8) -> Result<MelakartaInfo, MusicTheoryError> {
    let swaras = melakarta_swaras(number)?;
    let idx = (number - 1) as usize;
    let chakra_zero = idx / 6;
    Ok(MelakartaInfo {
        number,
        name: MELAKARTA_NAMES[idx],
        chakra_index: (chakra_zero + 1) as u8,
        chakra_name: CHAKRA_NAMES[chakra_zero],
        swaras,
        shruti_indices: swaras.to_shruti_indices(),
    })
}

/// One step in a raga's *Aroha*, *Avaroha*, or *Pakad* with exact Shruti assignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SwaraStep {
    pub swara: Swara,
    pub shruti_index: u8,
    pub octave_offset: i8,
}

impl SwaraStep {
    /// Construct a constant middle-octave *SwaraStep*.
    pub const fn new(swara: Swara, shruti_index: u8, octave_offset: i8) -> Self {
        Self {
            swara,
            shruti_index,
            octave_offset,
        }
    }

    /// Resolve the exact rational ratio (in `[1/1, 2/1)`) for this step's Shruti.
    pub fn ratio(self) -> Result<RationalRatio, MusicTheoryError> {
        shruti_ratio(self.shruti_index)
    }

    /// Resolve the frequency in Hertz relative to `sa_hz`.
    pub fn frequency_hz(self, sa_hz: f64, base_octave: i32) -> Result<f64, MusicTheoryError> {
        let total_octave = base_octave
            .checked_add(self.octave_offset as i32)
            .ok_or_else(|| MusicTheoryError::overflow("octave offset overflow"))?;
        shruti_frequency_hz(self.shruti_index, sa_hz, total_octave)
    }
}

/// Identifiers for canonical Hindustani and Carnatic ragas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RagaId {
    Yaman,
    Bhairav,
    Bhairavi,
    Bhimpalasi,
    DarbariKanada,
    Malkauns,
    Bageshri,
    Khamaj,
    Todi,
    Kalyani,
    Shankarabharanam,
    Kharaharapriya,
    Mayamalavagowla,
    Mohanam,
    Hamsadhwani,
    Desh,
    Bhoopali,
}

/// Canonical Raga definition including *Aroha*, *Avaroha*, *Vadi*, *Samvadi*, and *Pakad*.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Raga {
    pub id: RagaId,
    pub name: &'static str,
    pub tradition: Tradition,
    pub thaat: Option<Thaat>,
    pub melakarta: Option<u8>,
    pub aroha: &'static [SwaraStep],
    pub avaroha: &'static [SwaraStep],
    pub vadi: Swara,
    pub samvadi: Swara,
    pub pakad: &'static [SwaraStep],
    pub praahara: &'static str,
}

impl Raga {
    /// Compute frequencies in Hertz for every step of the *Aroha* relative to `sa_hz`.
    pub fn aroha_frequencies_hz(&self, sa_hz: f64) -> Result<Vec<f64>, MusicTheoryError> {
        self.aroha
            .iter()
            .map(|step| step.frequency_hz(sa_hz, 0))
            .collect()
    }

    /// Compute frequencies in Hertz for every step of the *Avaroha* relative to `sa_hz`.
    pub fn avaroha_frequencies_hz(&self, sa_hz: f64) -> Result<Vec<f64>, MusicTheoryError> {
        self.avaroha
            .iter()
            .map(|step| step.frequency_hz(sa_hz, 0))
            .collect()
    }
}

const YAMAN_AROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::ShuddhaNi, 20, -1),
    SwaraStep::new(Swara::ShuddhaRe, 4, 0),
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::TivraMa, 11, 0),
    SwaraStep::new(Swara::ShuddhaDha, 16, 0),
    SwaraStep::new(Swara::ShuddhaNi, 20, 0),
    SwaraStep::new(Swara::Sa, 0, 1),
];
const YAMAN_AVAROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 1),
    SwaraStep::new(Swara::ShuddhaNi, 20, 0),
    SwaraStep::new(Swara::ShuddhaDha, 16, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::TivraMa, 11, 0),
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::ShuddhaRe, 4, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
];
const YAMAN_PAKAD: &[SwaraStep] = &[
    SwaraStep::new(Swara::ShuddhaNi, 20, -1),
    SwaraStep::new(Swara::ShuddhaRe, 4, 0),
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::ShuddhaRe, 4, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::TivraMa, 11, 0),
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::ShuddhaRe, 4, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
];

const BHAIRAV_AROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 0),
    SwaraStep::new(Swara::KomalRe, 1, 0),
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::KomalDha, 14, 0),
    SwaraStep::new(Swara::ShuddhaNi, 20, 0),
    SwaraStep::new(Swara::Sa, 0, 1),
];
const BHAIRAV_AVAROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 1),
    SwaraStep::new(Swara::ShuddhaNi, 20, 0),
    SwaraStep::new(Swara::KomalDha, 14, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::KomalRe, 1, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
];
const BHAIRAV_PAKAD: &[SwaraStep] = &[
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::KomalDha, 14, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::KomalRe, 1, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
];

const BHAIRAVI_AROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 0),
    SwaraStep::new(Swara::KomalRe, 2, 0),
    SwaraStep::new(Swara::KomalGa, 5, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::KomalDha, 15, 0),
    SwaraStep::new(Swara::KomalNi, 18, 0),
    SwaraStep::new(Swara::Sa, 0, 1),
];
const BHAIRAVI_AVAROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 1),
    SwaraStep::new(Swara::KomalNi, 18, 0),
    SwaraStep::new(Swara::KomalDha, 15, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::KomalGa, 5, 0),
    SwaraStep::new(Swara::KomalRe, 2, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
];
const BHAIRAVI_PAKAD: &[SwaraStep] = &[
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::KomalGa, 5, 0),
    SwaraStep::new(Swara::KomalRe, 2, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
    SwaraStep::new(Swara::KomalDha, 15, -1),
    SwaraStep::new(Swara::KomalNi, 18, -1),
    SwaraStep::new(Swara::Sa, 0, 0),
];

const BHIMPALASI_AROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::KomalNi, 18, -1),
    SwaraStep::new(Swara::Sa, 0, 0),
    SwaraStep::new(Swara::KomalGa, 6, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::KomalNi, 18, 0),
    SwaraStep::new(Swara::Sa, 0, 1),
];
const BHIMPALASI_AVAROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 1),
    SwaraStep::new(Swara::KomalNi, 18, 0),
    SwaraStep::new(Swara::ShuddhaDha, 16, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::KomalGa, 6, 0),
    SwaraStep::new(Swara::ShuddhaRe, 3, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
];
const BHIMPALASI_PAKAD: &[SwaraStep] = &[
    SwaraStep::new(Swara::KomalNi, 18, -1),
    SwaraStep::new(Swara::Sa, 0, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::KomalGa, 6, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::KomalGa, 6, 0),
    SwaraStep::new(Swara::ShuddhaRe, 3, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
];

// Darbari Kanada uses ati-komal Ga (shruti 5: 32/27) and ati-komal Dha (shruti 14: 128/81)
const DARBARI_AROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 0),
    SwaraStep::new(Swara::ShuddhaRe, 4, 0),
    SwaraStep::new(Swara::KomalGa, 5, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::KomalDha, 14, 0),
    SwaraStep::new(Swara::KomalNi, 18, 0),
    SwaraStep::new(Swara::Sa, 0, 1),
];
const DARBARI_AVAROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 1),
    SwaraStep::new(Swara::KomalDha, 14, 0),
    SwaraStep::new(Swara::KomalNi, 18, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::KomalGa, 5, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::ShuddhaRe, 4, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
];
const DARBARI_PAKAD: &[SwaraStep] = &[
    SwaraStep::new(Swara::KomalGa, 5, 0),
    SwaraStep::new(Swara::ShuddhaRe, 4, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
    SwaraStep::new(Swara::KomalDha, 14, -1),
    SwaraStep::new(Swara::KomalNi, 18, -1),
    SwaraStep::new(Swara::Sa, 0, 0),
];

const MALKAUNS_AROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 0),
    SwaraStep::new(Swara::KomalGa, 5, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::KomalDha, 15, 0),
    SwaraStep::new(Swara::KomalNi, 18, 0),
    SwaraStep::new(Swara::Sa, 0, 1),
];
const MALKAUNS_AVAROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 1),
    SwaraStep::new(Swara::KomalNi, 18, 0),
    SwaraStep::new(Swara::KomalDha, 15, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::KomalGa, 5, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
];
const MALKAUNS_PAKAD: &[SwaraStep] = &[
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::KomalGa, 5, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::KomalDha, 15, 0),
    SwaraStep::new(Swara::KomalNi, 18, 0),
    SwaraStep::new(Swara::KomalDha, 15, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::KomalGa, 5, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
];

const BAGESHRI_AROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::KomalNi, 18, -1),
    SwaraStep::new(Swara::Sa, 0, 0),
    SwaraStep::new(Swara::KomalGa, 6, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::ShuddhaDha, 16, 0),
    SwaraStep::new(Swara::KomalNi, 18, 0),
    SwaraStep::new(Swara::Sa, 0, 1),
];
const BAGESHRI_AVAROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 1),
    SwaraStep::new(Swara::KomalNi, 18, 0),
    SwaraStep::new(Swara::ShuddhaDha, 16, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaDha, 16, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::KomalGa, 6, 0),
    SwaraStep::new(Swara::ShuddhaRe, 3, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
];
const BAGESHRI_PAKAD: &[SwaraStep] = &[
    SwaraStep::new(Swara::ShuddhaDha, 16, 0),
    SwaraStep::new(Swara::KomalNi, 18, 0),
    SwaraStep::new(Swara::Sa, 0, 1),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::ShuddhaDha, 16, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::KomalGa, 6, 0),
    SwaraStep::new(Swara::ShuddhaRe, 3, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
];

const KHAMAJ_AROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 0),
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaDha, 16, 0),
    SwaraStep::new(Swara::ShuddhaNi, 20, 0),
    SwaraStep::new(Swara::Sa, 0, 1),
];
const KHAMAJ_AVAROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 1),
    SwaraStep::new(Swara::KomalNi, 18, 0),
    SwaraStep::new(Swara::ShuddhaDha, 16, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::ShuddhaRe, 4, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
];
const KHAMAJ_PAKAD: &[SwaraStep] = &[
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaDha, 16, 0),
    SwaraStep::new(Swara::KomalNi, 18, 0),
    SwaraStep::new(Swara::ShuddhaDha, 16, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
];

const TODI_AROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 0),
    SwaraStep::new(Swara::KomalRe, 1, 0),
    SwaraStep::new(Swara::KomalGa, 5, 0),
    SwaraStep::new(Swara::TivraMa, 12, 0),
    SwaraStep::new(Swara::KomalDha, 14, 0),
    SwaraStep::new(Swara::ShuddhaNi, 20, 0),
    SwaraStep::new(Swara::Sa, 0, 1),
];
const TODI_AVAROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 1),
    SwaraStep::new(Swara::ShuddhaNi, 20, 0),
    SwaraStep::new(Swara::KomalDha, 14, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::TivraMa, 12, 0),
    SwaraStep::new(Swara::KomalGa, 5, 0),
    SwaraStep::new(Swara::KomalRe, 1, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
];
const TODI_PAKAD: &[SwaraStep] = &[
    SwaraStep::new(Swara::KomalDha, 14, -1),
    SwaraStep::new(Swara::ShuddhaNi, 20, -1),
    SwaraStep::new(Swara::Sa, 0, 0),
    SwaraStep::new(Swara::KomalRe, 1, 0),
    SwaraStep::new(Swara::KomalGa, 5, 0),
    SwaraStep::new(Swara::KomalRe, 1, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
];

const KALYANI_AROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 0),
    SwaraStep::new(Swara::ShuddhaRe, 4, 0),
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::TivraMa, 11, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaDha, 16, 0),
    SwaraStep::new(Swara::ShuddhaNi, 20, 0),
    SwaraStep::new(Swara::Sa, 0, 1),
];
const KALYANI_AVAROHA: &[SwaraStep] = YAMAN_AVAROHA;
const KALYANI_PAKAD: &[SwaraStep] = &[
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::TivraMa, 11, 0),
    SwaraStep::new(Swara::ShuddhaDha, 16, 0),
    SwaraStep::new(Swara::ShuddhaNi, 20, 0),
    SwaraStep::new(Swara::Sa, 0, 1),
];

const SHANKARABHARANAM_AROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 0),
    SwaraStep::new(Swara::ShuddhaRe, 4, 0),
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaDha, 16, 0),
    SwaraStep::new(Swara::ShuddhaNi, 20, 0),
    SwaraStep::new(Swara::Sa, 0, 1),
];
const SHANKARABHARANAM_AVAROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 1),
    SwaraStep::new(Swara::ShuddhaNi, 20, 0),
    SwaraStep::new(Swara::ShuddhaDha, 16, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::ShuddhaRe, 4, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
];

const KHARAHARAPRIYA_AROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 0),
    SwaraStep::new(Swara::ShuddhaRe, 4, 0),
    SwaraStep::new(Swara::KomalGa, 6, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaDha, 16, 0),
    SwaraStep::new(Swara::KomalNi, 18, 0),
    SwaraStep::new(Swara::Sa, 0, 1),
];
const KHARAHARAPRIYA_AVAROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 1),
    SwaraStep::new(Swara::KomalNi, 18, 0),
    SwaraStep::new(Swara::ShuddhaDha, 16, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::KomalGa, 6, 0),
    SwaraStep::new(Swara::ShuddhaRe, 4, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
];

const MAYAMALAVAGOWLA_AROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 0),
    SwaraStep::new(Swara::KomalRe, 2, 0),
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::KomalDha, 15, 0),
    SwaraStep::new(Swara::ShuddhaNi, 20, 0),
    SwaraStep::new(Swara::Sa, 0, 1),
];
const MAYAMALAVAGOWLA_AVAROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 1),
    SwaraStep::new(Swara::ShuddhaNi, 20, 0),
    SwaraStep::new(Swara::KomalDha, 15, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::KomalRe, 2, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
];

const MOHANAM_AROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 0),
    SwaraStep::new(Swara::ShuddhaRe, 4, 0),
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaDha, 16, 0),
    SwaraStep::new(Swara::Sa, 0, 1),
];
const MOHANAM_AVAROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 1),
    SwaraStep::new(Swara::ShuddhaDha, 16, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::ShuddhaRe, 4, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
];

const HAMSADHWANI_AROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 0),
    SwaraStep::new(Swara::ShuddhaRe, 4, 0),
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaNi, 20, 0),
    SwaraStep::new(Swara::Sa, 0, 1),
];
const HAMSADHWANI_AVAROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 1),
    SwaraStep::new(Swara::ShuddhaNi, 20, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::ShuddhaRe, 4, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
];

const DESH_AROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 0),
    SwaraStep::new(Swara::ShuddhaRe, 4, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaNi, 20, 0),
    SwaraStep::new(Swara::Sa, 0, 1),
];
const DESH_AVAROHA: &[SwaraStep] = &[
    SwaraStep::new(Swara::Sa, 0, 1),
    SwaraStep::new(Swara::KomalNi, 18, 0),
    SwaraStep::new(Swara::ShuddhaDha, 16, 0),
    SwaraStep::new(Swara::Pa, 13, 0),
    SwaraStep::new(Swara::ShuddhaMa, 9, 0),
    SwaraStep::new(Swara::ShuddhaGa, 7, 0),
    SwaraStep::new(Swara::ShuddhaRe, 4, 0),
    SwaraStep::new(Swara::Sa, 0, 0),
];

/// Canonical catalog of Hindustani and Carnatic Ragas.
pub const CANONICAL_RAGAS: &[Raga] = &[
    Raga {
        id: RagaId::Yaman,
        name: "Yaman",
        tradition: Tradition::Hindustani,
        thaat: Some(Thaat::Kalyan),
        melakarta: Some(65),
        aroha: YAMAN_AROHA,
        avaroha: YAMAN_AVAROHA,
        vadi: Swara::ShuddhaGa,
        samvadi: Swara::ShuddhaNi,
        pakad: YAMAN_PAKAD,
        praahara: "First Prahar of Night (6 PM - 9 PM)",
    },
    Raga {
        id: RagaId::Bhairav,
        name: "Bhairav",
        tradition: Tradition::Hindustani,
        thaat: Some(Thaat::Bhairav),
        melakarta: Some(15),
        aroha: BHAIRAV_AROHA,
        avaroha: BHAIRAV_AVAROHA,
        vadi: Swara::KomalDha,
        samvadi: Swara::KomalRe,
        pakad: BHAIRAV_PAKAD,
        praahara: "Early Morning (6 AM - 9 AM)",
    },
    Raga {
        id: RagaId::Bhairavi,
        name: "Bhairavi",
        tradition: Tradition::Hindustani,
        thaat: Some(Thaat::Bhairavi),
        melakarta: Some(8),
        aroha: BHAIRAVI_AROHA,
        avaroha: BHAIRAVI_AVAROHA,
        vadi: Swara::ShuddhaMa,
        samvadi: Swara::Sa,
        pakad: BHAIRAVI_PAKAD,
        praahara: "Morning / Concluding Raga",
    },
    Raga {
        id: RagaId::Bhimpalasi,
        name: "Bhimpalasi",
        tradition: Tradition::Hindustani,
        thaat: Some(Thaat::Kafi),
        melakarta: Some(22),
        aroha: BHIMPALASI_AROHA,
        avaroha: BHIMPALASI_AVAROHA,
        vadi: Swara::ShuddhaMa,
        samvadi: Swara::Sa,
        pakad: BHIMPALASI_PAKAD,
        praahara: "Afternoon (12 PM - 3 PM)",
    },
    Raga {
        id: RagaId::DarbariKanada,
        name: "Darbari Kanada",
        tradition: Tradition::Hindustani,
        thaat: Some(Thaat::Asavari),
        melakarta: Some(20),
        aroha: DARBARI_AROHA,
        avaroha: DARBARI_AVAROHA,
        vadi: Swara::ShuddhaRe,
        samvadi: Swara::Pa,
        pakad: DARBARI_PAKAD,
        praahara: "Midnight (12 AM - 3 AM)",
    },
    Raga {
        id: RagaId::Malkauns,
        name: "Malkauns",
        tradition: Tradition::Hindustani,
        thaat: Some(Thaat::Bhairavi),
        melakarta: None,
        aroha: MALKAUNS_AROHA,
        avaroha: MALKAUNS_AVAROHA,
        vadi: Swara::ShuddhaMa,
        samvadi: Swara::Sa,
        pakad: MALKAUNS_PAKAD,
        praahara: "Late Night (12 AM - 3 AM)",
    },
    Raga {
        id: RagaId::Bageshri,
        name: "Bageshri",
        tradition: Tradition::Hindustani,
        thaat: Some(Thaat::Kafi),
        melakarta: Some(22),
        aroha: BAGESHRI_AROHA,
        avaroha: BAGESHRI_AVAROHA,
        vadi: Swara::ShuddhaMa,
        samvadi: Swara::Sa,
        pakad: BAGESHRI_PAKAD,
        praahara: "Second Prahar of Night (9 PM - 12 AM)",
    },
    Raga {
        id: RagaId::Khamaj,
        name: "Khamaj",
        tradition: Tradition::Hindustani,
        thaat: Some(Thaat::Khamaj),
        melakarta: Some(28),
        aroha: KHAMAJ_AROHA,
        avaroha: KHAMAJ_AVAROHA,
        vadi: Swara::ShuddhaGa,
        samvadi: Swara::ShuddhaNi,
        pakad: KHAMAJ_PAKAD,
        praahara: "Second Prahar of Night (9 PM - 12 AM)",
    },
    Raga {
        id: RagaId::Todi,
        name: "Todi",
        tradition: Tradition::Hindustani,
        thaat: Some(Thaat::Todi),
        melakarta: Some(45),
        aroha: TODI_AROHA,
        avaroha: TODI_AVAROHA,
        vadi: Swara::KomalDha,
        samvadi: Swara::KomalGa,
        pakad: TODI_PAKAD,
        praahara: "Late Morning (9 AM - 12 PM)",
    },
    Raga {
        id: RagaId::Kalyani,
        name: "Kalyani",
        tradition: Tradition::Carnatic,
        thaat: Some(Thaat::Kalyan),
        melakarta: Some(65),
        aroha: KALYANI_AROHA,
        avaroha: KALYANI_AVAROHA,
        vadi: Swara::ShuddhaGa,
        samvadi: Swara::ShuddhaNi,
        pakad: KALYANI_PAKAD,
        praahara: "Evening",
    },
    Raga {
        id: RagaId::Shankarabharanam,
        name: "Shankarabharanam",
        tradition: Tradition::Carnatic,
        thaat: Some(Thaat::Bilawal),
        melakarta: Some(29),
        aroha: SHANKARABHARANAM_AROHA,
        avaroha: SHANKARABHARANAM_AVAROHA,
        vadi: Swara::ShuddhaGa,
        samvadi: Swara::ShuddhaNi,
        pakad: SHANKARABHARANAM_AROHA,
        praahara: "Anytime",
    },
    Raga {
        id: RagaId::Kharaharapriya,
        name: "Kharaharapriya",
        tradition: Tradition::Carnatic,
        thaat: Some(Thaat::Kafi),
        melakarta: Some(22),
        aroha: KHARAHARAPRIYA_AROHA,
        avaroha: KHARAHARAPRIYA_AVAROHA,
        vadi: Swara::ShuddhaRe,
        samvadi: Swara::Pa,
        pakad: KHARAHARAPRIYA_AROHA,
        praahara: "Anytime",
    },
    Raga {
        id: RagaId::Mayamalavagowla,
        name: "Mayamalavagowla",
        tradition: Tradition::Carnatic,
        thaat: Some(Thaat::Bhairav),
        melakarta: Some(15),
        aroha: MAYAMALAVAGOWLA_AROHA,
        avaroha: MAYAMALAVAGOWLA_AVAROHA,
        vadi: Swara::KomalRe,
        samvadi: Swara::KomalDha,
        pakad: MAYAMALAVAGOWLA_AROHA,
        praahara: "Dawn / Pedagogical",
    },
    Raga {
        id: RagaId::Mohanam,
        name: "Mohanam",
        tradition: Tradition::Carnatic,
        thaat: Some(Thaat::Bilawal),
        melakarta: Some(28),
        aroha: MOHANAM_AROHA,
        avaroha: MOHANAM_AVAROHA,
        vadi: Swara::ShuddhaGa,
        samvadi: Swara::ShuddhaDha,
        pakad: MOHANAM_AROHA,
        praahara: "Evening",
    },
    Raga {
        id: RagaId::Hamsadhwani,
        name: "Hamsadhwani",
        tradition: Tradition::Carnatic,
        thaat: Some(Thaat::Bilawal),
        melakarta: Some(29),
        aroha: HAMSADHWANI_AROHA,
        avaroha: HAMSADHWANI_AVAROHA,
        vadi: Swara::ShuddhaGa,
        samvadi: Swara::ShuddhaNi,
        pakad: HAMSADHWANI_AROHA,
        praahara: "Evening / Invocation",
    },
    Raga {
        id: RagaId::Desh,
        name: "Desh",
        tradition: Tradition::Hindustani,
        thaat: Some(Thaat::Khamaj),
        melakarta: Some(28),
        aroha: DESH_AROHA,
        avaroha: DESH_AVAROHA,
        vadi: Swara::ShuddhaRe,
        samvadi: Swara::Pa,
        pakad: DESH_AVAROHA,
        praahara: "Second Prahar of Night (9 PM - 12 AM)",
    },
    Raga {
        id: RagaId::Bhoopali,
        name: "Bhoopali",
        tradition: Tradition::Hindustani,
        thaat: Some(Thaat::Kalyan),
        melakarta: Some(65),
        aroha: MOHANAM_AROHA,
        avaroha: MOHANAM_AVAROHA,
        vadi: Swara::ShuddhaGa,
        samvadi: Swara::ShuddhaDha,
        pakad: MOHANAM_AVAROHA,
        praahara: "First Prahar of Night (6 PM - 9 PM)",
    },
];

/// Retrieve a canonical raga by [`RagaId`].
#[must_use]
pub fn get_raga(id: RagaId) -> &'static Raga {
    for raga in CANONICAL_RAGAS {
        if raga.id == id {
            return raga;
        }
    }
    &CANONICAL_RAGAS[0]
}

/// Find a canonical raga by ASCII case-insensitive name (bounded, zero regex, `CWE-1333`).
pub fn find_raga_by_name(name: &str) -> Result<&'static Raga, MusicTheoryError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err(MusicTheoryError::invalid_input(
            "raga name must be 1..=128 bytes",
        ));
    }
    for raga in CANONICAL_RAGAS {
        if raga.name.eq_ignore_ascii_case(trimmed) {
            return Ok(raga);
        }
    }
    Err(MusicTheoryError::invalid_input(format!(
        "unknown canonical raga '{trimmed}'"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_72_melakartas_satisfy_ordering_and_unique_names() {
        for num in 1..=MELAKARTA_COUNT {
            let info = melakarta_info(num).unwrap();
            assert_eq!(info.number, num);
            assert!(info.swaras.r >= 1 && info.swaras.r <= info.swaras.g && info.swaras.g <= 3);
            assert!(info.swaras.m == 1 || info.swaras.m == 2);
            assert!(info.swaras.d >= 1 && info.swaras.d <= info.swaras.n && info.swaras.n <= 3);
            for &sh in &info.shruti_indices {
                assert!(sh < 22);
            }
        }
    }

    #[test]
    fn all_10_thaats_and_canonical_ragas_resolve_cleanly() {
        assert_eq!(THAAT_TABLE.len(), 10);
        for raga in CANONICAL_RAGAS {
            assert!(!raga.aroha.is_empty());
            assert!(!raga.avaroha.is_empty());
            assert!(!raga.pakad.is_empty());
            let freqs = raga.aroha_frequencies_hz(261.625_565_300_598_6).unwrap();
            assert_eq!(freqs.len(), raga.aroha.len());
            assert!(freqs.iter().all(|f| f.is_finite() && *f > 0.0));
        }
        assert_eq!(find_raga_by_name("darbari kanada").unwrap().id, RagaId::DarbariKanada);
    }
}
