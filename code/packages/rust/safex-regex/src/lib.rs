//! # safex-regex: regex dialects as SafeX front ends (SAFEX21 §7)
//!
//! Many people have regexes they want to keep. This crate reads two dialects,
//! a subset of Rust `regex` syntax and a subset of ECMAScript `u`-mode syntax,
//! and turns a pattern into the SafeX IR, **or refuses it**.
//!
//! ```text
//! regex text --parser--> syntax tree --lower--> safex_vm::Pattern
//!                 |                                   |
//!                 +-> diagnostics (spanned)           +-> CheckedPattern -> VM
//! ```
//!
//! The rule is an allowlist: a construct compiles only if the engine can give
//! it exactly the dialect's meaning. Nothing is approximated. The engine never
//! backtracks, so what compiles runs in work linear in the input.
//!
//! ```
//! use safex_regex::{compile, Options};
//!
//! let word = compile(r"(\d+)-(\d+)", &Options::rust()).unwrap();
//! let found = word.find("room 10-12").unwrap().unwrap();
//! assert_eq!(found.span, 5..10);
//! assert_eq!(found.groups, [Some(5..7), Some(8..10)]);
//!
//! let refused = compile(r"(a)\1", &Options::rust()).unwrap_err();
//! assert_eq!(refused.diagnostics[0].code.as_str(), "SFX-DIA-004");
//! assert_eq!(refused.diagnostics[0].span, 3..5);
//! ```
//!
//! [`explain()`] says what a foreign regex means in SafeX terms without
//! running it: what was refused, what could make a **backtracking** engine
//! take exponential time, whether its parts overlap, and a SafeX source
//! rendering where one exists.
//!
//! The authority is `code/specs/SAFEX21-pattern-vm.md` §7.5. Every claim of
//! agreement with a dialect is only as good as its differential tests (§12).

#![forbid(unsafe_code)]
#![warn(missing_docs)]

// The README's examples are compiled and run as doctests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

mod ast;
mod backtracking;
mod diag;
mod explain;
mod lower;
mod nfa;
mod options;
mod parser;
mod ranges;
mod readings;
mod source;
mod unicode_tables;

pub use backtracking::Exposure;
pub use diag::{Code, Diagnostic, Rejection};
pub use explain::{explain, Explanation, Finding, FindingKind, Overlap, PolicyDifference};
pub use lower::Translation;

/// The Unicode version of the built-in classes and of case folding. A host
/// engine may use another one, and then differs on the characters it added.
pub const UNICODE_VERSION: (u8, u8, u8) = (16, 0, 0);
pub use options::{ApiMode, CaptureMode, Dialect, FrontLimits, Options, Probe};

use safex_vm::{CheckedPattern, MatchError, MatchResource, StartScan};
use std::fmt;
use std::ops::Range;

/// Parse and translate, without compiling.
///
/// # Errors
///
/// Every construct that is not on the dialect's allowlist, with its span, or
/// the budget that stopped the parse.
pub fn translate(pattern: &str, options: &Options<'_>) -> Result<Translation, Rejection> {
    let parsed = parser::parse(pattern, options);
    if !parsed.diagnostics.is_empty() || !parsed.complete {
        return Err(Rejection {
            diagnostics: parsed.diagnostics,
        });
    }
    // Checked before the copies are made.
    if lower::ranges_needed(&parsed.ast) > options.limits.max_class_ranges {
        return Err(Rejection::one(Code::ParseLimit, 0..pattern.len()));
    }
    Ok(lower::lower(&parsed.ast, options.api.extent()))
}

/// Parse, translate and compile.
///
/// # Errors
///
/// As [`translate`], or the engine's own refusal (a budget, such as a program
/// too large), under [`Code::Core`].
pub fn compile(pattern: &str, options: &Options<'_>) -> Result<RegexPattern, Rejection> {
    let translation = translate(pattern, options)?;
    let checked = CheckedPattern::compile(&translation.pattern, options.limits).map_err(|e| {
        let span = e.span.map_or(0..pattern.len(), |s| s.start..s.end);
        Rejection::one(Code::Core(e.id), span)
    })?;
    Ok(RegexPattern {
        checked,
        translation,
        dialect: options.dialect,
    })
}

/// [`compile`] for bytes that should be UTF-8.
///
/// # Errors
///
/// `SFX-DIA-024` at the first byte that is not, or as [`compile`].
pub fn compile_bytes(pattern: &[u8], options: &Options<'_>) -> Result<RegexPattern, Rejection> {
    // The limit first: validating reads every byte.
    if pattern.len() > options.front.max_pattern_bytes {
        return Err(Rejection::one(Code::SourceLimit, 0..pattern.len()));
    }
    let text = std::str::from_utf8(pattern).map_err(|e| {
        let at = e.valid_up_to();
        let end = at + e.error_len().unwrap_or(pattern.len() - at);
        Rejection::one(Code::InvalidUtf8, at..end)
    })?;
    compile(text, options)
}

/// One match, in the regex's own group numbering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegexMatch {
    /// The whole match, as UTF-8 byte offsets.
    pub span: Range<usize>,
    /// Group 1 first. `None` for a group that did not take part, and for all
    /// of them when captures were discarded.
    pub groups: Vec<Option<Range<usize>>>,
}

/// Why a call on a [`RegexPattern`] failed. Never turned into "no match".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegexError {
    /// The engine stopped, or does not allow the operation for this API mode.
    Match(MatchError),
    /// `find_all` on an ECMAScript pattern that can match the empty string:
    /// `matchAll` would report matches this engine's iteration skips.
    IterationDiffers,
}

impl fmt::Display for RegexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Match(e) => e.fmt(f),
            Self::IterationDiffers => f.write_str(
                "find_all is not offered for an ECMAScript pattern that can match nothing",
            ),
        }
    }
}

impl std::error::Error for RegexError {}

impl From<MatchError> for RegexError {
    fn from(e: MatchError) -> Self {
        Self::Match(e)
    }
}

/// A compiled regex: a [`CheckedPattern`] under `leftmost-first`, with the
/// regex's group numbering.
#[derive(Debug)]
pub struct RegexPattern {
    checked: CheckedPattern,
    translation: Translation,
    dialect: Dialect,
}

impl RegexPattern {
    /// The engine's pattern, for its budgets, cost and allowed operations.
    /// Its `split` and `replace` follow the engine's rules, not a dialect's.
    pub fn checked(&self) -> &CheckedPattern {
        &self.checked
    }

    /// Do `is_match`, `find` and `find_all` pass over the positions where no
    /// match can begin? See [`CheckedPattern::has_start_skip`]: it changes how
    /// long a call takes, never what it answers or what it is charged.
    pub fn has_start_skip(&self) -> bool {
        self.checked.has_start_skip()
    }

    /// The same regex, walking every position: for comparing with an engine
    /// that skips nothing.
    #[doc(hidden)]
    #[must_use]
    pub fn without_start_skip(self) -> Self {
        Self {
            checked: self.checked.without_start_skip(),
            ..self
        }
    }

    /// [`CheckedPattern::with_start_scan`]: another byte scan, all of whose
    /// answers are checked.
    #[must_use]
    pub fn with_start_scan(self, scanner: &'static dyn StartScan) -> Self {
        Self {
            checked: self.checked.with_start_scan(scanner),
            ..self
        }
    }

    /// [`CheckedPattern::with_trusted_start_scan`]: another byte scan, relied
    /// on never to land late. A scanner that does gives wrong answers.
    #[must_use]
    pub fn with_trusted_start_scan(self, scanner: &'static dyn StartScan) -> Self {
        Self {
            checked: self.checked.with_trusted_start_scan(scanner),
            ..self
        }
    }

    /// What it was translated to.
    pub fn translation(&self) -> &Translation {
        &self.translation
    }

    /// Both representations coexist during conversion. Include retained core
    /// capacities, and all destination headers and numbered group slots,
    /// before reserving any destination memory. Discarded groups still have
    /// `None` slots, so they cost as much output space as participating ones.
    fn admit_conversion(&self, core_bytes: Option<usize>, count: usize) -> Result<(), RegexError> {
        let peak = self
            .translation
            .slots
            .len()
            .checked_mul(std::mem::size_of::<Option<Range<usize>>>())
            .and_then(|groups| groups.checked_add(std::mem::size_of::<RegexMatch>()))
            .and_then(|each| each.checked_mul(count))
            .zip(core_bytes)
            .and_then(|(converted, core)| converted.checked_add(core));
        let limit = self.checked.limits().max_result_bytes;
        if peak.is_none_or(|bytes| bytes > limit) {
            return Err(MatchError::LimitExceeded {
                resource: MatchResource::ResultBytes,
                limit: limit as u64,
            }
            .into());
        }
        Ok(())
    }

    /// The caller admitted the whole conversion before any output allocation.
    fn convert(&self, found: safex_vm::Match) -> Result<RegexMatch, RegexError> {
        let mut groups = Vec::new();
        groups
            .try_reserve_exact(self.translation.slots.len())
            .map_err(|_| MatchError::AllocationFailed)?;
        groups.extend(
            self.translation
                .slots
                .iter()
                .map(|slot| slot.and_then(|i| found.captures.get(i).cloned().flatten())),
        );
        Ok(RegexMatch {
            span: found.span,
            groups,
        })
    }

    /// Does the regex match, under the API mode it was compiled for?
    ///
    /// # Errors
    ///
    /// A budget of the engine ran out.
    pub fn is_match(&self, text: &str) -> Result<bool, RegexError> {
        Ok(self.checked.is_match(text)?)
    }

    /// The match the dialect would report first.
    ///
    /// # Errors
    ///
    /// A budget of the engine ran out.
    pub fn find(&self, text: &str) -> Result<Option<RegexMatch>, RegexError> {
        let Some(found) = self.checked.find(text)? else {
            return Ok(None);
        };
        let core = found
            .captures
            .capacity()
            .checked_mul(std::mem::size_of::<Option<Range<usize>>>())
            .and_then(|slots| slots.checked_add(std::mem::size_of::<safex_vm::Match>()));
        self.admit_conversion(core, 1)?;
        Ok(Some(self.convert(found)?))
    }

    /// Every non-overlapping match, search mode only.
    ///
    /// # Errors
    ///
    /// A budget ran out, the API mode has only one start, or the dialect
    /// iterates differently ([`RegexError::IterationDiffers`]).
    pub fn find_all(&self, text: &str) -> Result<Vec<RegexMatch>, RegexError> {
        if self.dialect == Dialect::EcmaScript && self.translation.nullable {
            return Err(RegexError::IterationDiffers);
        }
        let all = self.checked.find_all(text)?;
        let mut core = all
            .capacity()
            .checked_mul(std::mem::size_of::<safex_vm::Match>());
        for found in &all {
            core = found
                .captures
                .capacity()
                .checked_mul(std::mem::size_of::<Option<Range<usize>>>())
                .zip(core)
                .and_then(|(slots, bytes)| bytes.checked_add(slots));
        }
        self.admit_conversion(core, all.len())?;
        let mut converted = Vec::new();
        converted
            .try_reserve_exact(all.len())
            .map_err(|_| MatchError::AllocationFailed)?;
        for found in all {
            converted.push(self.convert(found)?);
        }
        Ok(converted)
    }
}

#[cfg(test)]
mod result_budget_tests {
    use super::*;

    #[test]
    fn conversion_arithmetic_overflow_is_a_typed_result_limit() {
        let re = compile("a", &Options::rust()).unwrap();
        for (core, count) in [(None, 1), (Some(usize::MAX), 1), (Some(0), usize::MAX)] {
            assert!(matches!(
                re.admit_conversion(core, count),
                Err(RegexError::Match(MatchError::LimitExceeded {
                    resource: MatchResource::ResultBytes,
                    ..
                }))
            ));
        }
    }
}
