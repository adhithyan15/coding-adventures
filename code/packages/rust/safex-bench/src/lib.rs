//! # safex-bench: the SafeX evaluation harness (milestone M8)
//!
//! Three questions, one module each:
//!
//! | Module | Hypothesis | What is measured |
//! |---|---|---|
//! | [`h1`] | speed | compile time; `is_match`, `find`, `find_all` against `regex`, `regex-automata`, RE2 |
//! | [`h2`] | safety | PCRE2 against SafeX on corpus patterns; steps against the modelled bound |
//! | [`h4`] | fewer bugs | hand-written corpus regexes against standard vectors |
//!
//! The library reads no file, clock, environment or process. The caller hands
//! it the corpus text, a [`clock::Clock`] and, for H2, a backtracking engine.
//! `main.rs` is where the real ones are made.

pub mod chunks;
pub mod clock;
pub mod engines;
pub mod h1;
pub mod h2;
pub mod h4;
pub mod inputs;
#[cfg(feature = "pcre2")]
pub mod pcre2;
#[cfg(feature = "re2")]
pub mod re2;
pub mod report;
pub mod stats;

#[cfg(feature = "pcre2")]
impl h2::Backtracker for pcre2::Pcre2 {
    fn search(&mut self, text: &str, expired: &mut dyn FnMut() -> bool) -> h2::Outcome {
        match pcre2::Pcre2::search_until(self, text, expired) {
            pcre2::Outcome::Match => h2::Outcome::Match,
            pcre2::Outcome::NoMatch => h2::Outcome::NoMatch,
            pcre2::Outcome::Limit => h2::Outcome::Limit,
            pcre2::Outcome::Stopped => h2::Outcome::Stopped,
            pcre2::Outcome::Error(_) => h2::Outcome::Error,
        }
    }

    fn deadline_holds(&self) -> bool {
        pcre2::Pcre2::deadline_holds(self)
    }
}
