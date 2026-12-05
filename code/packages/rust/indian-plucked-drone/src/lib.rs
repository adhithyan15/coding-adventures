//! # `indian-plucked-drone` — IND02 Physical & Waveguide Indian Instruments
//!
//! Pure, deterministic, `#![forbid(unsafe_code)]`, zero-dependency, real-time-safe
//! physical and waveguide models for Indian classical plucked and drone instruments:
//!
//! - **Passive *Jawari* Curved Bridge & *Jiva* Thread** ([`JawariBridge`]):
//!   Asymmetric grazing bridge reflection (`|R_jawari| <= 1.0`), orthogonal
//!   envelope-driven allpass formant dispersion, and *jiva* cotton-thread
//!   grazing micro-impulses.
//! - **Sympathetic *Taraf* Bank** ([`TarafBank`]): Up to [`MAX_TARAF_STRINGS`]
//!   (`16`) high-Q waveguides coupled passively via bridge admittance `|k| < 1.0`.
//! - **Tanpura** ([`TanpuraSynth`]): 4-string (*Pa-Sa-Sa-Sa*, *Ma-Sa-Sa-Sa*,
//!   *Ni-Sa-Sa-Sa*) and 5-string drone cycles with continuous pluck scheduler,
//!   *jawari* + *jiva* shimmer, and *tumbi* gourd resonance.
//! - **Sitar** ([`SitarSynth`]): Main *baj* string with continuous *meend*
//!   (`0..=700` cents) without fret-step artifacts, *chikari* drone strings, and
//!   11–13 (up to `16`) *taraf* sympathetic strings.
//! - **Sarod** ([`SarodSynth`]): Fretless metal-fingerboard waveguide with smooth
//!   *meend* glides, crisp *java* plectrum transient, *chikari*, *taraf*, and
//!   warm lower-brightness *chamra* body resonance.
//! - **Rudra / Saraswati Veena** ([`VeenaSynth`]): Plucked waveguide with
//!   *gamaka*/*kampita* deflection modulation, *tala* drones, and hollow *tumbi*
//!   modal gourd body resonator.
//! - **Santoor** ([`SantoorSynth`]): Multi-course hammered box-zither
//!   (`<= MAX_STRINGS = 32`) with dual-strike *mezrab* excitation, short bright
//!   decay, course detune shimmer, and trapezoid box resonance.
//!
//! ## Zero-CVE & Real-Time Guarantees
//!
//! - `#![forbid(unsafe_code)]`, zero external crates (`std` only), zero regexes (**CWE-1333**).
//! - Pre-allocated bounded delay lines (`MAX_DELAY_SAMPLES = 20_000`); zero heap
//!   allocations in `process_sample` and `render_block`.
//! - Fail-closed input validation (**CWE-20 / CWE-369 / CWE-400**), FTZ
//!   denormal flushing (`SUBNORMAL_THRESHOLD = 1.0e-30`), and transactional `render_block`.

#![forbid(unsafe_code)]
#![warn(rust_2018_idioms)]

pub mod error;
pub mod instruments;
pub mod jawari;
pub mod sitar;
pub mod tanpura;
pub mod taraf;
pub mod waveguide;

pub use error::{
    flush_denormal, validate_block_len, validate_bridge_admittance, validate_finite,
    validate_frequency, validate_meend_cents, validate_mode_count, validate_positive_bounded,
    validate_range, validate_sample_rate, validate_string_count, validate_taraf_count,
    validate_unit_interval, IndianInstrumentError, SplitMix64, MAX_BLOCK_SAMPLES,
    MAX_CONTROL_SECONDS, MAX_DELAY_SAMPLES, MAX_MEEND_CENTS, MAX_MODES, MAX_SAMPLE_RATE_HZ,
    MAX_STRINGS, MAX_STRING_FREQ_HZ, MAX_TARAF_STRINGS, MIN_SAMPLE_RATE_HZ, MIN_STRING_FREQ_HZ,
    SUBNORMAL_THRESHOLD,
};
pub use instruments::{
    ModalBodyResonator, ModalSpec, SantoorConfig, SantoorCourse, SantoorSynth, SarodConfig,
    SarodSynth, VeenaConfig, VeenaSynth, VeenaVariant,
};
pub use jawari::{JawariBridge, JawariConfig};
pub use sitar::{SitarConfig, SitarSynth};
pub use tanpura::{TanpuraConfig, TanpuraSynth, TanpuraTuning};
pub use taraf::{TarafBank, TarafConfig};
pub use waveguide::{PluckedString, StringParams};
