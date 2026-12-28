//! # Near misses: one edit from a match, and refused
//!
//! The interesting rejections lie next to what is accepted:
//!
//! ```text
//! example  "#3f9"      delete     "#3f"     one repetition too few
//!                      insert     "#3f90"   one too many
//!                      replace    "#3g9"    just past the set's edge
//!                      delete     "3f9"     the delimiter is gone
//! ```
//!
//! The characters tried are the ones the pattern's own sets and literals make
//! interesting: their edges, and the characters just outside them. Every
//! reported text has been run and **refused**.

use super::{Examples, GenerateError, Generator, Meter};
use crate::ir::NodeKind;
use std::collections::BTreeSet;

/// The single edit that turned an example into a near miss. `at` counts
/// characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    /// The character at `at` was removed.
    Delete {
        /// Where.
        at: usize,
    },
    /// The character at `at` became `with`.
    Replace {
        /// Where.
        at: usize,
        /// The new character.
        with: char,
    },
    /// `with` was put before the character at `at` (or at the end).
    Insert {
        /// Where.
        at: usize,
        /// The new character.
        with: char,
    },
}

/// A refused text next to an accepted one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NearMiss {
    /// The refused text.
    pub text: String,
    /// The index, in [`Examples::examples`], of the text it was made from.
    pub from: usize,
    /// The edit.
    pub edit: Edit,
}

/// What [`Generator::near_misses`] found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NearMisses {
    /// The misses, grouped by example.
    pub misses: Vec<NearMiss>,
    /// Edits were left untried, because `max_results` was reached or a budget
    /// ran out.
    pub truncated: bool,
    /// The budget that ran out, after at least one miss had been found. With
    /// none found it is the call's error instead.
    pub stopped: Option<GenerateError>,
}

/// The most characters tried in an edit.
const ALPHABET: usize = 48;

/// The most places of one example that are edited.
const PLACES: usize = 48;

/// Switches that exist so that tests can show their checks notice.
#[derive(Clone, Copy, Debug)]
pub(super) struct Rules {
    /// Keep only the texts the VM refuses.
    pub judge: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self { judge: true }
    }
}

impl Generator {
    /// The characters worth trying: just outside every set and literal first,
    /// then their edges, then a few of everyday use.
    fn boundary_alphabet(&self, meter: &mut Meter) -> Result<Vec<char>, GenerateError> {
        let mut outside = BTreeSet::new();
        let mut inside = BTreeSet::new();
        let mut add = |low: u32, high: u32| {
            if outside.len() < ALPHABET {
                let around = [low.checked_sub(1), high.checked_add(1)];
                outside.extend(around.into_iter().flatten().filter_map(char::from_u32));
                inside.extend([low, high].into_iter().filter_map(char::from_u32));
            }
        };
        for node in &self.pattern.nodes {
            meter.work(1)?;
            match &node.kind {
                NodeKind::Set { ranges } => {
                    meter.work(ranges.len() as u64)?;
                    ranges.iter().take(ALPHABET).for_each(|&(a, b)| add(a, b));
                }
                NodeKind::Literal { text, .. } => {
                    meter.work(text.len() as u64)?;
                    for c in text.chars().take(ALPHABET) {
                        add(c.into(), c.into());
                    }
                }
                NodeKind::ScanUpTo { stops, .. } => {
                    for c in stops.iter().flat_map(|s| s.chars()).take(ALPHABET) {
                        add(c.into(), c.into());
                    }
                }
                _ => {}
            }
        }
        let mut seen = BTreeSet::new();
        Ok(outside
            .into_iter()
            .chain(inside)
            .chain(['a', '0', ' ', '_', '\n'])
            .filter(|&c| seen.insert(c))
            .take(ALPHABET)
            .collect())
    }

    /// Texts one edit from an example that the pattern refuses, at most
    /// `max_results`, shared out among the examples.
    ///
    /// # Errors
    ///
    /// A budget of [`super::GenerationLimits`] or of the pattern ran out
    /// before any miss was found. After one was, the misses are returned and
    /// [`NearMisses::stopped`] says which budget ended the search.
    pub fn near_misses(&self, examples: &Examples) -> Result<NearMisses, GenerateError> {
        self.near_misses_under(examples, Rules::default())
    }

    pub(super) fn near_misses_under(
        &self,
        examples: &Examples,
        rules: Rules,
    ) -> Result<NearMisses, GenerateError> {
        let mut out = NearMisses::default();
        match self.fill(examples, rules, &mut out) {
            Ok(()) => Ok(out),
            Err(e @ GenerateError::Budget { .. }) if !out.misses.is_empty() => {
                out.truncated = true;
                out.stopped = Some(e);
                Ok(out)
            }
            Err(e) => Err(e),
        }
    }

    fn fill(
        &self,
        examples: &Examples,
        rules: Rules,
        out: &mut NearMisses,
    ) -> Result<(), GenerateError> {
        let meter = &mut Meter::new(self.budget);
        let alphabet = self.boundary_alphabet(meter)?;
        let cap = self.text_cap();
        let count = examples.examples.len();
        let share = (self.budget.max_results / count.max(1)).max(4);
        let mut seen = BTreeSet::new();
        for (from, example) in examples.examples.iter().enumerate() {
            meter.work(example.text.len() as u64)?;
            let chars: Vec<char> = example.text.chars().collect();
            let n = chars.len();
            // Both ends of a long text: where the delimiters and counts are.
            let places: Vec<usize> = (0..=n)
                .filter(|&at| n < PLACES || at < PLACES / 2 || at > n - PLACES / 2)
                .collect();
            let mut taken = 0;
            // Deletions first, then each character at each place in turn.
            let deletions = places
                .iter()
                .filter(|&&at| at < n)
                .map(|&at| Edit::Delete { at });
            let others = alphabet.iter().flat_map(|&with| {
                places.iter().flat_map(move |&at| {
                    let replace = (at < n).then_some(Edit::Replace { at, with });
                    replace.into_iter().chain([Edit::Insert { at, with }])
                })
            });
            for edit in deletions.chain(others) {
                if taken == share {
                    out.truncated = true;
                    break;
                }
                if out.misses.len() == self.budget.max_results {
                    out.truncated = true;
                    return Ok(());
                }
                meter.work(1 + example.text.len() as u64)?;
                let mut edited = chars.clone();
                match edit {
                    Edit::Delete { at } => {
                        edited.remove(at);
                    }
                    Edit::Replace { at, with } => edited[at] = with,
                    Edit::Insert { at, with } => edited.insert(at, with),
                }
                let text: String = edited.into_iter().collect();
                if text.len() > cap || text == example.text || seen.contains(&text) {
                    continue;
                }
                if rules.judge && meter.judge(&self.checked, &text)? {
                    continue;
                }
                seen.insert(text.clone());
                out.misses.push(NearMiss { text, from, edit });
                taken += 1;
            }
        }
        Ok(())
    }
}
