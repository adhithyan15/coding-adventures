//! # Worst cases: texts that make the VM work
//!
//! The model says one search of `N` characters costs at most `P × (N + 1)`
//! steps. How close can a text get? The expensive texts are those that keep
//! many threads alive without ever finishing:
//!
//! ```text
//! .*a.{8}b      "aaaaaaaaaaaaaaaa…"   a thread per "a" in the last nine
//! ```
//!
//! They are found by **measuring**, not by reasoning about the program: grow
//! texts one character at a time, keep the few that cost the most (a beam
//! search), then repeat the tail of the best one up to the length asked for.
//! The result is the costliest text **found**. It is not a proof that no
//! costlier one exists.

use super::alphabet::representatives;
use super::derive::{write, Shape};
use super::{GenerateError, Generator, Meter};
use crate::cost::{modelled_iteration_step_bound, modelled_step_bound};
use crate::error::Operation;
use crate::ir::NodeKind;
use std::collections::{BTreeMap, BTreeSet};

/// Which operation's work to maximise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    /// One search: [`crate::CheckedPattern::find`].
    Find,
    /// All matches: [`crate::CheckedPattern::find_all`]. Refused for patterns
    /// with a fixed start.
    FindAll,
}

/// The costliest text found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorstCase {
    /// The text.
    pub text: String,
    /// The steps the operation charged on it.
    pub steps: u64,
    /// The modelled bound for a text of this length; `None` on overflow.
    pub bound: Option<u64>,
    /// What was measured.
    pub work: Work,
}

/// Texts kept at each length.
const BEAM: usize = 4;
/// The longest text grown a character at a time.
const GROWN: usize = 24;
/// The longest repeating tail tried.
const PERIODS: usize = 8;
/// The most characters tried.
const ALPHABET: usize = 12;

/// `head`, then `more` characters of `tail`, over and over.
///
/// The length is the caller's number, so the whole text is charged (as
/// [`Generator::cost`] charges a text) **before** any of it is allocated, and
/// then reserved fallibly. `tail` is not empty.
fn stretch(
    head: &str,
    tail: &[char],
    more: usize,
    meter: &mut Meter,
) -> Result<String, GenerateError> {
    let size = |chars: &[char]| chars.iter().map(|c| c.len_utf8()).sum::<usize>();
    // Within the byte cap: the caller divided it by the widest character.
    let bytes = (more / tail.len())
        .saturating_mul(size(tail))
        .saturating_add(size(&tail[..more % tail.len()]))
        .saturating_add(head.len());
    meter.work(1_u64.saturating_add(bytes as u64))?;
    let mut out = String::new();
    out.try_reserve_exact(bytes)
        .map_err(|_| GenerateError::AllocationFailed)?;
    out.push_str(head);
    out.extend(tail.iter().cycle().take(more));
    Ok(out)
}

impl Generator {
    /// The measured steps of one run, charged to the call.
    pub(super) fn cost(
        &self,
        text: &str,
        work: Work,
        meter: &mut Meter,
    ) -> Result<u64, GenerateError> {
        meter.work(1 + text.len() as u64)?;
        self.measure(text, work, meter)
    }

    /// [`Self::cost`] of a text whose reading is already paid for.
    fn measure(&self, text: &str, work: Work, meter: &mut Meter) -> Result<u64, GenerateError> {
        let checked = &self.checked;
        let own = match work {
            Work::Find => checked.limits().max_match_steps,
            Work::FindAll => checked.limits().max_iteration_steps,
        };
        meter.run(own, |left| {
            let steps = match work {
                Work::Find => checked.find_within(text, left)?.1.steps,
                Work::FindAll => checked.find_all_within(text, left)?.1.steps,
            };
            Ok((steps, steps))
        })
    }

    /// Characters that the pattern tells apart, those it mentions first.
    fn pressing_alphabet(&self, meter: &mut Meter) -> Result<Vec<char>, GenerateError> {
        let mut sets = BTreeSet::new();
        let mut mentioned = BTreeSet::new();
        for node in &self.pattern.nodes {
            meter.work(1)?;
            match &node.kind {
                NodeKind::Set { ranges } => {
                    meter.work(ranges.len() as u64)?;
                    if sets.len() < ALPHABET {
                        sets.insert(ranges.clone());
                    }
                }
                NodeKind::Literal { text, .. } => {
                    for c in text.chars().take(ALPHABET) {
                        if mentioned.len() < ALPHABET {
                            mentioned.insert(c);
                        }
                    }
                }
                NodeKind::ScanUpTo { stops, .. } => {
                    mentioned.extend(stops.iter().flat_map(|s| s.chars()).take(ALPHABET));
                }
                _ => {}
            }
        }
        sets.extend(
            mentioned
                .iter()
                .map(|&c| vec![(u32::from(c), u32::from(c))]),
        );
        // A line break starts a new run under `each line`.
        let mut all: Vec<char> = vec!['\n'];
        all.extend(mentioned.into_iter().filter(|&c| c != '\n'));
        for c in representatives(&sets, 1, meter)? {
            if !all.contains(&c) {
                all.push(c);
            }
        }
        all.truncate(ALPHABET);
        Ok(all)
    }

    /// A text of at most `length` characters that makes `work` costly.
    ///
    /// # Errors
    ///
    /// A budget of [`super::GenerationLimits`] or of the pattern ran out, or
    /// `work` is an operation the pattern does not allow.
    pub fn worst_case(&self, length: usize, work: Work) -> Result<WorstCase, GenerateError> {
        if work == Work::FindAll && !self.checked.allowed_operations().allows(Operation::FindAll) {
            return Err(crate::error::MatchError::OperationNotAllowed {
                operation: Operation::FindAll,
            }
            .into());
        }
        let meter = &mut Meter::new(self.budget);
        let cap = self.text_cap();
        let alphabet = self.pressing_alphabet(meter)?;
        let longest = alphabet.iter().map(|c| c.len_utf8()).max().unwrap_or(1);
        let length = length.min(cap / longest);

        let mut best = (self.cost("", work, meter)?, String::new());
        let mut beam = vec![best.clone()];
        // The tree's own shortest derivation, which gets deep at once.
        let shape = Shape::new(&self.pattern);
        let (root, plan) = (self.pattern.root.0, BTreeMap::new());
        let derived = write(&self.pattern, &shape, root, (&plan, None), None, cap, meter)?;
        let derived: Vec<char> = derived.map_or_else(Vec::new, |w| w.text.chars().collect());
        for _ in 0..length.min(GROWN) {
            let mut grown = Vec::new();
            for (_, text) in &beam {
                for &c in &alphabet {
                    let mut next = text.clone();
                    next.push(c);
                    grown.push((self.cost(&next, work, meter)?, next));
                }
            }
            grown.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            grown.truncate(BEAM);
            // A shorter text may cost more than any longer one grown from it.
            if let Some(first) = grown.first() {
                if first.0 > best.0 {
                    best = first.clone();
                }
            }
            beam = grown;
        }
        if !derived.is_empty() {
            let repeated = stretch("", &derived, length, meter)?;
            beam.push((self.measure(&repeated, work, meter)?, repeated));
        }
        // Stretch each survivor to the full length by repeating its tail.
        for (cost, text) in beam {
            let chars: Vec<char> = text.chars().collect();
            if chars.len() >= length {
                if cost > best.0 {
                    best = (cost, text);
                }
                continue;
            }
            for period in 1..=PERIODS.min(chars.len()) {
                let tail = &chars[chars.len() - period..];
                let long = stretch(&text, tail, length - chars.len(), meter)?;
                let cost = self.measure(&long, work, meter)?;
                if cost > best.0 {
                    best = (cost, long);
                }
            }
        }
        let (steps, text) = best;
        let n = text.chars().count() as u64;
        let size = self.checked.weighted_size();
        let bound = match work {
            Work::Find => modelled_step_bound(size, n),
            Work::FindAll => modelled_iteration_step_bound(size, n),
        };
        Ok(WorstCase {
            text,
            steps,
            bound,
            work,
        })
    }
}
