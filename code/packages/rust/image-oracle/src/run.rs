//! Drives every check of every case and reports.
//!
//! | check | relation | run for |
//! |---|---|---|
//! | `pixels` | against the reference | every case |
//! | `repeat` | determinism | every case |
//! | `prefix` | M7 | every case |
//! | `restart` | M9 | cases with a twin |
//!
//! A run **passes** only if it ran at least one case, every failure is in the
//! known list with the same verdict, and no row of the list is stale.

use std::collections::BTreeSet;

use gallery_corpus::manifest::read_verified;
use gallery_corpus::{ByteStore, Case, Manifest};

use crate::codec::{attempt, Attempt, CodecUnderTest};
use crate::compare::{compare, tolerance_for};
use crate::known::KnownList;
use crate::reference::{Reference, ReferenceDecoder};
use crate::relations;
use crate::verdict::{judge, Verdict};

/// The kinds of check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CheckKind {
    /// Against the reference pixels.
    Pixels,
    /// Twice gives the same.
    Repeat,
    /// M7.
    Prefix,
    /// M9.
    Restart,
}

impl CheckKind {
    /// The spelling used in reports and the known list.
    pub fn name(self) -> &'static str {
        match self {
            Self::Pixels => "pixels",
            Self::Repeat => "repeat",
            Self::Prefix => "prefix",
            Self::Restart => "restart",
        }
    }

    /// The inverse of [`CheckKind::name`].
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Pixels, Self::Repeat, Self::Prefix, Self::Restart]
            .into_iter()
            .find(|kind| kind.name() == text)
    }
}

/// Limits of a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunLimits {
    /// Bytes of one input file.
    pub max_input_bytes: usize,
    /// Pixels of one decoded image.
    pub max_pixels: u64,
    /// M7 tries every `prefix_step`-th prefix; 1 is all of them.
    pub prefix_step: usize,
}

impl Default for RunLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: 1 << 24,
            max_pixels: 1 << 24,
            prefix_step: 1,
        }
    }
}

/// One check of one case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// Case id.
    pub case: String,
    /// Which check.
    pub check: CheckKind,
    /// How it ended.
    pub verdict: Verdict,
    /// Numbers or a short refusal message; never file content.
    pub detail: String,
    /// The link of the known-list row that expected this failure.
    pub known: Option<String>,
}

/// The result of a run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Every check, in corpus order.
    pub outcomes: Vec<Outcome>,
    /// Known rows that did not happen.
    pub stale: Vec<(String, CheckKind)>,
    /// Known rows looser than what was observed, with the observed detail.
    /// Only a run that tries every prefix reports them.
    pub loose: Vec<(String, CheckKind, String)>,
}

impl Report {
    /// Failures no known row expects.
    pub fn unexpected(&self) -> impl Iterator<Item = &Outcome> {
        self.outcomes
            .iter()
            .filter(|o| o.verdict.is_failure() && o.known.is_none())
    }

    /// Whether the run is green.
    pub fn passed(&self) -> bool {
        !self.outcomes.is_empty()
            && self.stale.is_empty()
            && self.loose.is_empty()
            && self.unexpected().next().is_none()
    }

    /// A plain-text report: every failure, every stale row, then totals.
    pub fn render(&self) -> String {
        let mut text = String::new();
        let mut known = 0usize;
        let mut unexpected = 0usize;
        for o in self.outcomes.iter().filter(|o| o.verdict.is_failure()) {
            let tag = match &o.known {
                Some(link) => {
                    known = known.saturating_add(1);
                    format!("known {link}")
                }
                None => {
                    unexpected = unexpected.saturating_add(1);
                    "FAIL".to_string()
                }
            };
            text.push_str(&format!(
                "{}\t{}\t{}\t{}\t{tag}\n",
                o.case,
                o.check.name(),
                o.verdict.name(),
                o.detail
            ));
        }
        for (case, check) in &self.stale {
            text.push_str(&format!(
                "{case}\t{}\tstale known row: it now passes, delete it\n",
                check.name()
            ));
        }
        for (case, check, detail) in &self.loose {
            text.push_str(&format!(
                "{case}\t{}\tstale known row: tighten its detail to {detail}\n",
                check.name()
            ));
        }
        text.push_str(&format!(
            "checks={} unexpected={unexpected} known={known} stale={} result={}\n",
            self.outcomes.len(),
            self.stale.len().saturating_add(self.loose.len()),
            if self.passed() { "pass" } else { "FAIL" }
        ));
        text
    }
}

struct Run<'a> {
    codecs: &'a [&'a dyn CodecUnderTest],
    reference: &'a dyn ReferenceDecoder,
    store: &'a dyn ByteStore,
    limits: RunLimits,
}

impl Run<'_> {
    fn input(&self, case: &Case) -> Option<Vec<u8>> {
        read_verified(
            self.store,
            &case.input,
            &case.input_sha256,
            self.limits.max_input_bytes,
        )
        .ok()
    }

    fn checks(&self, case: &Case, manifest: &Manifest) -> Vec<(CheckKind, Verdict, String)> {
        let lost =
            |detail: &str| vec![(CheckKind::Pixels, Verdict::Inconclusive, detail.to_string())];
        let Some(codec) = self.codecs.iter().find(|c| c.format() == case.format) else {
            return lost("no codec for this format");
        };
        let codec = *codec;
        let Some(input) = self.input(case) else {
            return lost("input unreadable or changed");
        };
        let first = attempt(codec, &input);
        let reference = self.reference.reference(case, &input);
        let tolerance = tolerance_for(case.format);
        let verdict = judge(
            case.supported,
            &first,
            &reference,
            tolerance,
            self.limits.max_pixels,
        );
        let detail = match (&first, &reference) {
            (_, Err(error)) => error.to_string(),
            (Attempt::Refused(refusal), _) => refusal.message().to_string(),
            (Attempt::Ok(decoded), Ok(Reference::Image(theirs))) => {
                match compare(&decoded.image, theirs) {
                    Ok(m) => format!("max={} sum={} samples={}", m.max, m.sum, m.samples),
                    Err(error) => format!("{error:?}"),
                }
            }
            (Attempt::Ok(_), Ok(Reference::Damaged)) => "reference reports damage".to_string(),
            (Attempt::Panicked, _) => "panic".to_string(),
        };
        let mut checks = vec![
            (CheckKind::Pixels, verdict, detail),
            (
                CheckKind::Repeat,
                relations::determinism(codec, &input),
                String::new(),
            ),
        ];
        let found = relations::prefixes(codec, &input, self.limits.prefix_step);
        checks.push((CheckKind::Prefix, found.verdict, found.detail()));
        if let Some(twin) = &case.twin {
            let (verdict, detail) = match manifest.case(twin).and_then(|twin| self.input(twin)) {
                Some(twin) => relations::restart_twin(codec, &input, &twin),
                None => (
                    Verdict::Inconclusive,
                    "twin unreadable or changed".to_string(),
                ),
            };
            checks.push((CheckKind::Restart, verdict, detail));
        }
        checks
    }
}

/// Runs every check of every case of `manifest`.
pub fn check_corpus(
    manifest: &Manifest,
    store: &dyn ByteStore,
    codecs: &[&dyn CodecUnderTest],
    reference: &dyn ReferenceDecoder,
    known: &KnownList,
    limits: RunLimits,
) -> Report {
    let run = Run {
        codecs,
        reference,
        store,
        limits,
    };
    let mut report = Report::default();
    let mut happened = BTreeSet::new();
    for case in manifest.cases() {
        for (check, verdict, detail) in run.checks(case, manifest) {
            let row = known
                .expected(&case.id, check)
                .filter(|row| row.covers(verdict, &detail));
            // With a longer step fewer prefixes are tried, so smaller numbers
            // mean nothing.
            if limits.prefix_step == 1 && row.is_some_and(|row| row.loose(&detail)) {
                report.loose.push((case.id.clone(), check, detail.clone()));
            }
            let link = row.map(|row| row.link.clone());
            // A row with another verdict is not stale: the new failure is
            // reported as unexpected, which is the louder of the two.
            if verdict.is_failure() {
                happened.insert((case.id.clone(), check));
            }
            report.outcomes.push(Outcome {
                case: case.id.clone(),
                check,
                verdict,
                detail,
                known: link,
            });
        }
    }
    report.stale = known
        .keys()
        .filter(|(case, check)| !happened.contains(&(case.to_string(), *check)))
        .map(|(case, check)| (case.to_string(), check))
        .collect();
    report
}
