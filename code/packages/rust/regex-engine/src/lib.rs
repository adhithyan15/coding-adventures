#![forbid(unsafe_code)]
//! # `regex-engine` — a small, zero-dependency, linear-time regex engine
//!
//! A from-scratch regular-expression engine covering the subset of syntax the
//! Engram flashcard search needs, built so the Engram stack needs no third-party
//! regex crate (honouring the repository's zero-dependency policy).
//!
//! ## Why a Thompson NFA / Pike VM (and not backtracking)
//!
//! The obvious way to match a regex is recursive backtracking, but that can take
//! **exponential** time on adversarial patterns (e.g. `(a*)*b` against a long
//! run of `a`s) — a denial-of-service waiting to happen, and Engram runs
//! *user-supplied* `re:` patterns. Instead this engine compiles the pattern to a
//! tiny bytecode and runs a **Pike VM**: it advances every possible match
//! through the input in lockstep, so matching is always **O(pattern × input)**,
//! never exponential. Capture groups are tracked per thread, and ambiguity is
//! resolved *leftmost-first* with greedy quantifiers preferring to match more —
//! the same semantics the `regex` crate uses for these patterns.
//!
//! ## Match budgets
//!
//! Linear time is not the same as fast: the work is (program size x text
//! length), and a short pattern can compile to a large program. When patterns or
//! texts come from somewhere untrusted, use the `try_` methods
//! ([`Regex::try_is_match`], [`Regex::try_find`], [`Regex::try_find_iter`],
//! [`Regex::try_captures`]), which give up with [`MatchBudgetExceeded`] once a
//! [`MatchBudget`] is spent.
//!
//! ## Supported syntax
//!
//! Literals; `.`; the escapes `\d \D \w \W \s \S` and escaped metacharacters;
//! the Unicode property classes `\p{Alphabetic}`, `\p{Mark}`, `\p{Nd}` (and
//! `\P{…}`); character classes `[...]`/`[^...]` with ranges; groups `(...)` and
//! `(?:...)`; alternation `|`; the quantifiers `* + ?` and `{m}`/`{m,}`/`{m,n}`,
//! greedy or lazy (`*?` …); the anchors `^ $ \A \z`, where `(?m)` makes `^`/`$`
//! match at line breaks; word boundaries `\b \B`; the flags `i`, `m`, `s`, inline
//! (`(?m)`) or scoped (`(?i-m:…)`); and `(?u)` / `(?-u)` at the start.
//!
//! Character classes and `\b` are **Unicode-aware by default** (matching the
//! `regex` crate), backed by generated tables in [`unicode_tables`]; `(?-u)`
//! selects the ASCII sets. `(?i)` uses Unicode simple case folding. Boolean
//! matching ([`Regex::is_match`]), the overall match *extent* ([`Regex::find`]),
//! capture groups ([`Regex::captures`]), the match iterators
//! ([`Regex::find_iter`]/[`Regex::captures_iter`]), and [`Regex::replace_all`] are
//! all implemented — the full surface Engram's search and media-tag replacement
//! need.

mod ast;
mod casefold;
pub mod checked;
mod program;
mod scalar;
mod unicode_tables;

use ast::Flags;
use program::{CaptureList, Input, Meter, Program, Scan, Unmetered};
use std::borrow::Cow;

/// An error building or running a regular expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for Error {}

/// The maximum number of compiled instructions. A pattern that would compile to
/// more (e.g. `a{0,10000000}`) is rejected, bounding memory and match time —
/// mirroring the `regex` crate's compile-size limit.
const MAX_PROGRAM_INSTS: usize = 200_000;

/// The longest pattern [`RegexBuilder::build`] reads, in bytes of UTF-8.
///
/// Instructions and class ranges have their own caps, but parsing costs time
/// and memory before either is reached (each `[\P{M}]` under `(?i)` takes tens
/// of microseconds), and that cost grows with the pattern. 64 KiB is far longer
/// than any search typed by hand or built from one. The other limits are 200,000
/// instructions, `ast::MAX_CLASS_RANGES` and 1,000 capture groups.
const MAX_PATTERN_BYTES: usize = 64 * 1024;

/// The work units each `try_` call may spend unless
/// [`RegexBuilder::match_limit`] says otherwise. That is on the order of a second
/// of matching, and far more than an ordinary pattern needs on a large document.
pub const DEFAULT_MATCH_LIMIT: u64 = 100_000_000;

/// A `try_` method spent its [`MatchBudget`] before it could answer. This says
/// nothing about whether the pattern matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatchBudgetExceeded {
    /// All the work units the budget had been given.
    pub limit: u64,
}

impl std::fmt::Display for MatchBudgetExceeded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "match budget of {} work units exceeded", self.limit)
    }
}

impl std::error::Error for MatchBudgetExceeded {}

/// An allowance of matching work, in **work units**.
///
/// ## What one unit is
///
/// | Work | Units |
/// | --- | --- |
/// | one thread visiting one instruction at one position (a *thread step*) | 1 |
/// | starting a search: per compiled instruction, for its thread lists | 1 |
/// | starting a search: per byte of text | 1 |
/// | copying one capture slot when two threads' groups diverge | 4 |
///
/// Thread steps dominate. There are at most about (program size x text length)
/// of them: `cat` costs a few units per character, `(?:a?){60000}b` 180,000.
/// Counting steps, not time, makes the outcome depend only on the pattern and
/// the text, so a search that succeeds on one machine succeeds on every machine.
///
/// A budget can be shared by many calls, which is how a search over many
/// documents is bounded as a whole. Once a call has failed, the budget is empty.
/// A budget of 0 allows nothing; there is no "unlimited" value.
///
/// Not every method can be given one: [`Regex::captures_iter`] and
/// [`Regex::replace_all`] have no budgeted form, so they are unbudgeted. Do not
/// run them with an untrusted pattern or on untrusted text of unbounded size.
///
/// ```
/// use regex_engine::{MatchBudget, Regex};
///
/// let re = Regex::new("(?:a?){1000}b").unwrap();
/// let document = "a".repeat(1000);
/// let mut budget = MatchBudget::new(100_000);
/// assert!(re.try_is_match_with(&document, &mut budget).is_err());
/// ```
#[derive(Debug, Clone)]
pub struct MatchBudget {
    limit: u64,
    remaining: u64,
}

impl MatchBudget {
    /// A budget of `limit` work units.
    pub fn new(limit: u64) -> Self {
        MatchBudget {
            limit,
            remaining: limit,
        }
    }

    /// Add `units` to the budget, for a caller whose allowance grows with the
    /// amount of text it searches.
    pub fn grant(&mut self, units: u64) {
        self.limit = self.limit.saturating_add(units);
        self.remaining = self.remaining.saturating_add(units);
    }

    /// The units not yet spent.
    pub fn remaining(&self) -> u64 {
        self.remaining
    }
}

impl Meter for MatchBudget {
    type Stop = MatchBudgetExceeded;

    fn charge(&mut self, units: usize) -> Result<(), MatchBudgetExceeded> {
        match self.remaining.checked_sub(units as u64) {
            Some(left) => {
                self.remaining = left;
                Ok(())
            }
            None => {
                self.remaining = 0;
                Err(MatchBudgetExceeded { limit: self.limit })
            }
        }
    }
}

/// A compiled regular expression.
///
/// The plain methods ([`is_match`](Self::is_match), [`find`](Self::find), …)
/// always finish their work, however long it takes. Their `try_` forms stop at
/// the match limit.
#[derive(Debug, Clone)]
pub struct Regex {
    program: Program,
    match_limit: u64,
}

impl Regex {
    /// Compile `pattern`. Returns [`Error`] on invalid syntax, on a pattern
    /// longer than 65,536 bytes, or on an over-large program (more than 200,000
    /// instructions or 4,194,304 character-class ranges).
    pub fn new(pattern: &str) -> Result<Regex, Error> {
        RegexBuilder::new(pattern).build()
    }

    /// The number of instructions in the compiled program. Each is a few dozen
    /// bytes, and every call pays one work unit per instruction before reading
    /// any text. A caller that compiles many patterns it does not trust can add
    /// these up, with [`class_range_count`](Self::class_range_count), to bound
    /// the memory they hold together.
    ///
    /// ```
    /// use regex_engine::Regex;
    ///
    /// let one = Regex::new("x").unwrap().program_size();
    /// assert_eq!(Regex::new("x{100}").unwrap().program_size(), one + 99);
    /// ```
    pub fn program_size(&self) -> usize {
        self.program.len()
    }

    /// The number of ranges in the program's character-class tables, 8 bytes
    /// each. A class that a repetition copies has one table, counted once.
    ///
    /// ```
    /// use regex_engine::Regex;
    ///
    /// let class = Regex::new("[a-cx]{100}").unwrap();
    /// assert_eq!(class.class_range_count(), 2);
    /// ```
    pub fn class_range_count(&self) -> usize {
        self.program.class_range_count()
    }

    /// Whether the pattern matches anywhere in `text`.
    ///
    /// This is the operation Engram's search needs (`re:`, whole-word, and glob
    /// filters are all boolean matches). It is cross-verified byte-for-byte
    /// against the `regex` crate (in `(?-u)` mode) across a large random corpus.
    /// For the boundaries of a match, use [`find`](Self::find).
    pub fn is_match(&self, text: &str) -> bool {
        let input = Input::new(text);
        let Ok(matched) = self.program.is_match_from(&input, 0, &mut Unmetered);
        matched
    }

    /// [`is_match`](Self::is_match) within this regex's match limit.
    pub fn try_is_match(&self, text: &str) -> Result<bool, MatchBudgetExceeded> {
        self.try_is_match_with(text, &mut MatchBudget::new(self.match_limit))
    }

    /// [`is_match`](Self::is_match), paid for out of a caller's `budget`. The
    /// regex's own match limit does not apply.
    pub fn try_is_match_with(
        &self,
        text: &str,
        budget: &mut MatchBudget,
    ) -> Result<bool, MatchBudgetExceeded> {
        let input = self.try_input(text, budget)?;
        self.program.is_match_from(&input, 0, budget)
    }

    /// Charge what starting a search costs, then prepare the text. The charge
    /// comes first, so a spent budget allocates nothing.
    fn try_input(
        &self,
        text: &str,
        budget: &mut MatchBudget,
    ) -> Result<Input, MatchBudgetExceeded> {
        budget.charge(self.program.len().saturating_add(text.len()))?;
        Ok(Input::new(text))
    }

    /// The leftmost match in `text`, or `None` if the pattern does not match.
    ///
    /// Returns the overall match *extent* (byte range + substring), resolving
    /// ambiguity **leftmost-first** with greedy quantifiers preferring to match
    /// more — the textbook Pike-VM semantics. It always returns a *valid* match at
    /// the *leftmost* possible start (cross-checked as a property against the
    /// `regex` crate's anchored matcher over a large random corpus). For the
    /// overwhelming majority of patterns it reports the same byte boundaries as the
    /// `regex` crate, including nullable loops such as `(a?)*` (which matches the
    /// whole run of `a`s, not the empty prefix — see the star compilation in
    /// `program.rs`).
    ///
    /// The reported *extent* can differ from the `regex` crate on some adversarial
    /// patterns — chiefly around **lazy** quantifiers and **overlapping greedy
    /// alternation** (e.g. `.+c+|.+.+`) — because the `regex` crate's specific NFA
    /// thread-priority resolves those ambiguities differently from textbook
    /// leftmost-first (in some cases its unanchored `find` even skips the leftmost
    /// match its own anchored matcher accepts). [`is_match`](Self::is_match) stays
    /// exact regardless. Engram's only extent consumer — the media-tag regex — is
    /// greedy with disjoint alternation, so it is unaffected. Capture groups and
    /// `replace_all` build on this.
    pub fn find<'t>(&self, text: &'t str) -> Option<Match<'t>> {
        let input = Input::new(text);
        let Ok(found) = self.program.find_from(&input, 0, &mut Unmetered);
        found.map(|(start, end)| Match { text, start, end })
    }

    /// [`find`](Self::find) within this regex's match limit.
    pub fn try_find<'t>(&self, text: &'t str) -> Result<Option<Match<'t>>, MatchBudgetExceeded> {
        let mut budget = MatchBudget::new(self.match_limit);
        let input = self.try_input(text, &mut budget)?;
        let found = self.program.find_from(&input, 0, &mut budget)?;
        Ok(found.map(|(start, end)| Match { text, start, end }))
    }

    /// The leftmost match in `text` with its capture groups, or `None`.
    ///
    /// [`Captures::get(0)`](Captures::get) is the overall match (same extent as
    /// [`find`](Self::find)); `get(i)` for `i ≥ 1` is the `i`-th capturing group
    /// `(…)`, or `None` if that group did not participate in the match. Capture
    /// boundaries use the `regex` crate's leftmost-first Pike-VM semantics, so on
    /// the patterns Engram builds (`re:`, whole-word, and the media-tag regex — no
    /// nested lazy-nullable groups) they agree with `regex` byte-for-byte.
    ///
    /// A pattern with more than 1000 capturing groups is rejected at
    /// [`RegexBuilder::build`] time (a DoS guard on per-thread slot state).
    pub fn captures<'t>(&self, text: &'t str) -> Option<Captures<'t>> {
        let input = Input::new(text);
        let Ok(found) = self.program.captures_from(&input, 0, &mut Unmetered);
        found.map(|slots| Captures { text, slots })
    }

    /// [`captures`](Self::captures) within this regex's match limit.
    pub fn try_captures<'t>(
        &self,
        text: &'t str,
    ) -> Result<Option<Captures<'t>>, MatchBudgetExceeded> {
        let mut budget = MatchBudget::new(self.match_limit);
        let input = self.try_input(text, &mut budget)?;
        let found = self.program.captures_from(&input, 0, &mut budget)?;
        Ok(found.map(|slots| Captures { text, slots }))
    }

    /// Iterate the leftmost, **non-overlapping** matches in `text`, yielding each
    /// match's overall extent. Same iteration semantics as the `regex` crate: after
    /// a match the search resumes at its end, and an *empty* match immediately
    /// adjacent to the previous match's end is skipped (so `a*` on `"aba"` yields
    /// the two `a`s and the empty gaps, not a doubled empty match).
    ///
    /// The whole iteration is one pass over `text`, so it costs no more than
    /// (program size x text length) even for a pattern such as `a*b|a`.
    pub fn find_iter<'r, 't>(&'r self, text: &'t str) -> FindIter<'r, 't> {
        FindIter {
            it: Searcher::new(&self.program, Input::new(text)),
            text,
        }
    }

    /// [`find_iter`](Self::find_iter) within this regex's match limit, which
    /// covers the whole iteration. If it runs out, the iterator yields one
    /// error and then ends: the matches before it are correct but not all.
    pub fn try_find_iter<'r, 't>(&'r self, text: &'t str) -> TryFindIter<'r, 't> {
        let mut budget = MatchBudget::new(self.match_limit);
        let (input, failed) = match self.try_input(text, &mut budget) {
            Ok(input) => (input, None),
            Err(error) => (Input::new(""), Some(error)),
        };
        let mut it = Searcher::new(&self.program, input);
        if failed.is_some() {
            it.scan.stop();
        }
        TryFindIter {
            it,
            text,
            budget,
            failed,
        }
    }

    /// Iterate the leftmost, non-overlapping matches in `text` with their capture
    /// groups. Same non-overlapping semantics as [`find_iter`](Self::find_iter).
    pub fn captures_iter<'r, 't>(&'r self, text: &'t str) -> CapturesIter<'r, 't> {
        CapturesIter {
            it: Searcher::new(&self.program, Input::new(text)),
            text,
        }
    }

    /// Replace every non-overlapping match in `text` using `rep`, returning the
    /// result (borrowed unchanged when there is no match). `rep` may be a closure
    /// `FnMut(&Captures) -> String` (given each match's captures, produce its
    /// replacement) or a replacement **string** with `$N`/`${N}` numbered-group
    /// references and `$$` for a literal `$` — see [`Replacer`].
    pub fn replace_all<'t, R: Replacer>(&self, text: &'t str, mut rep: R) -> Cow<'t, str> {
        let mut searcher = Searcher::new(&self.program, Input::new(text));
        let mut out: Option<String> = None;
        let mut last_byte = 0usize;
        while let Some(slots) = searcher.next_slots() {
            // Slots 0/1 are always set on a match.
            let start = slots[0].expect("overall start");
            let end = slots[1].expect("overall end");
            let dst = out.get_or_insert_with(|| String::with_capacity(text.len()));
            dst.push_str(&text[last_byte..start]);
            let caps = Captures { text, slots };
            rep.replace_append(&caps, dst);
            last_byte = end;
        }
        match out {
            Some(mut dst) => {
                dst.push_str(&text[last_byte..]);
                Cow::Owned(dst)
            }
            None => Cow::Borrowed(text),
        }
    }
}

/// Drives leftmost non-overlapping iteration over a compiled program, mirroring
/// the `regex` crate's match-iterator semantics (resume at the previous match's
/// end; skip an empty match sitting exactly at that end). [`Scan`] finds the
/// match extents in one pass; capture groups are read per match, on demand.
struct Searcher<'r> {
    program: &'r Program,
    input: Input,
    scan: Scan,
    /// Scratch space for reading groups, allocated by the first match to need it.
    lists: Option<(CaptureList, CaptureList)>,
}

impl<'r> Searcher<'r> {
    fn new(program: &'r Program, input: Input) -> Self {
        Searcher {
            program,
            input,
            scan: Scan::new(program),
            lists: None,
        }
    }

    /// The next match as byte offsets.
    fn next_span<M: Meter>(&mut self, meter: &mut M) -> Result<Option<(usize, usize)>, M::Stop> {
        let found = self.scan.next(self.program, &self.input, meter)?;
        Ok(found.map(|(start, end)| (self.input.offsets[start], self.input.offsets[end])))
    }

    /// The next match as byte capture slots.
    fn next_slots(&mut self) -> Option<Vec<Option<usize>>> {
        let Ok(found) = self.scan.next(self.program, &self.input, &mut Unmetered);
        let Ok(slots) =
            self.program
                .captures_of(&self.input, found?, &mut self.lists, &mut Unmetered);
        Some(slots)
    }
}

/// Iterator over overall match extents; see [`Regex::find_iter`].
pub struct FindIter<'r, 't> {
    it: Searcher<'r>,
    text: &'t str,
}

impl<'t> Iterator for FindIter<'_, 't> {
    type Item = Match<'t>;
    fn next(&mut self) -> Option<Match<'t>> {
        let Ok(found) = self.it.next_span(&mut Unmetered);
        let (start, end) = found?;
        Some(Match {
            text: self.text,
            start,
            end,
        })
    }
}

/// Iterator over match extents under a budget; see [`Regex::try_find_iter`].
pub struct TryFindIter<'r, 't> {
    it: Searcher<'r>,
    text: &'t str,
    budget: MatchBudget,
    /// The budget was too small even to start.
    failed: Option<MatchBudgetExceeded>,
}

impl<'t> Iterator for TryFindIter<'_, 't> {
    type Item = Result<Match<'t>, MatchBudgetExceeded>;
    fn next(&mut self) -> Option<Self::Item> {
        if let Some(error) = self.failed.take() {
            return Some(Err(error));
        }
        match self.it.next_span(&mut self.budget) {
            Ok(found) => found.map(|(start, end)| {
                Ok(Match {
                    text: self.text,
                    start,
                    end,
                })
            }),
            Err(error) => {
                self.it.scan.stop();
                Some(Err(error))
            }
        }
    }
}

/// Iterator over per-match capture groups; see [`Regex::captures_iter`].
pub struct CapturesIter<'r, 't> {
    it: Searcher<'r>,
    text: &'t str,
}

impl<'t> Iterator for CapturesIter<'_, 't> {
    type Item = Captures<'t>;
    fn next(&mut self) -> Option<Captures<'t>> {
        let slots = self.it.next_slots()?;
        Some(Captures {
            text: self.text,
            slots,
        })
    }
}

/// A replacement source for [`Regex::replace_all`]. Implemented for closures
/// `FnMut(&Captures) -> String` and for replacement strings (`$N`/`${N}` numbered
/// groups, `$$` → `$`).
pub trait Replacer {
    /// Append the replacement for `caps` to `dst`.
    fn replace_append(&mut self, caps: &Captures<'_>, dst: &mut String);
}

impl<F> Replacer for F
where
    F: FnMut(&Captures<'_>) -> String,
{
    fn replace_append(&mut self, caps: &Captures<'_>, dst: &mut String) {
        dst.push_str(&self(caps));
    }
}

impl Replacer for &str {
    fn replace_append(&mut self, caps: &Captures<'_>, dst: &mut String) {
        expand_replacement(self, caps, dst);
    }
}

impl Replacer for String {
    fn replace_append(&mut self, caps: &Captures<'_>, dst: &mut String) {
        expand_replacement(self, caps, dst);
    }
}

/// Expand a replacement string's `$`-references against `caps`, appending to `dst`:
/// `$N` / `${N}` insert group `N`'s text (empty if it did not participate), `$$`
/// inserts a literal `$`, and any other `$` is kept verbatim. (Named groups are
/// not supported — this engine has no named-group syntax.)
fn expand_replacement(rep: &str, caps: &Captures<'_>, dst: &mut String) {
    let bytes = rep.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'$' {
            // Copy the run up to the next `$` in one push (valid UTF-8 boundary:
            // `$` is ASCII, so slicing at these indices is safe).
            let start = i;
            while i < bytes.len() && bytes[i] != b'$' {
                i += 1;
            }
            dst.push_str(&rep[start..i]);
            continue;
        }
        // At a `$`.
        i += 1;
        if i >= bytes.len() {
            dst.push('$');
            break;
        }
        match bytes[i] {
            b'$' => {
                dst.push('$');
                i += 1;
            }
            b'{' => {
                // `${N}` — read digits until `}`.
                let num_start = i + 1;
                let mut j = num_start;
                while j < bytes.len() && bytes[j].is_ascii_digit() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'}' && j > num_start {
                    let n: usize = rep[num_start..j].parse().unwrap_or(usize::MAX);
                    if let Some(m) = caps.get(n) {
                        dst.push_str(m.as_str());
                    }
                    i = j + 1;
                } else {
                    // Malformed `${…}` — emit the `$` literally and continue.
                    dst.push('$');
                }
            }
            b'0'..=b'9' => {
                let num_start = i;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                let n: usize = rep[num_start..i].parse().unwrap_or(usize::MAX);
                if let Some(m) = caps.get(n) {
                    dst.push_str(m.as_str());
                }
            }
            _ => dst.push('$'), // a lone `$` before a non-special char
        }
    }
}

/// The capture groups of a single match. Slot pairs index into the searched text
/// by **byte** offset: group `i` spans `slots[2i]..slots[2i+1]` (each `Option`
/// because a group may not participate). Group `0` is the overall match.
#[derive(Debug, Clone)]
pub struct Captures<'t> {
    text: &'t str,
    slots: Vec<Option<usize>>,
}

impl<'t> Captures<'t> {
    /// The `i`-th capture group's match (`0` = the overall match), or `None` if
    /// the group index is out of range or the group did not participate.
    ///
    /// `checked_mul` keeps a huge `i` (e.g. from a `$99999999999999999999` group
    /// reference in a `replace_all` template) from overflowing the slot index — it
    /// returns `None` rather than panicking under overflow-checked builds.
    pub fn get(&self, i: usize) -> Option<Match<'t>> {
        let lo = i.checked_mul(2)?;
        let start = (*self.slots.get(lo)?)?;
        let end = (*self.slots.get(lo + 1)?)?;
        Some(Match {
            text: self.text,
            start,
            end,
        })
    }

    /// The number of capture groups, **including** the overall match at index 0
    /// (so this is always ≥ 1). Mirrors `regex::Captures::len`.
    pub fn len(&self) -> usize {
        self.slots.len() / 2
    }

    /// Always `false` — a `Captures` always has at least the overall match (group
    /// 0). Present so `len` has its conventional companion.
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
}

/// A single overall match: the byte range it spans in the searched text, and the
/// matched substring. Byte offsets (not char indices) match the `regex` crate and
/// index directly into the original `&str`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Match<'t> {
    text: &'t str,
    start: usize,
    end: usize,
}

impl<'t> Match<'t> {
    /// Byte offset of the start of the match.
    pub fn start(&self) -> usize {
        self.start
    }

    /// Byte offset just past the end of the match.
    pub fn end(&self) -> usize {
        self.end
    }

    /// The matched substring.
    pub fn as_str(&self) -> &'t str {
        &self.text[self.start..self.end]
    }

    /// The match as a byte `Range`, suitable for slicing the searched text.
    pub fn range(&self) -> std::ops::Range<usize> {
        self.start..self.end
    }
}

/// Escape every regular-expression metacharacter in `text`, returning a pattern
/// that matches `text` literally. Mirrors `regex::escape` (same metacharacter
/// set as `regex-syntax`), so a glob/search-pattern builder that interleaves
/// escaped literals with wildcard fragments produces the same source string.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if is_meta_character(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The regex metacharacters `escape` guards, matching `regex-syntax`'s
/// `is_meta_character`. Escaping any of these makes it a literal; the parser
/// treats `\<char>` as a literal for all of them.
fn is_meta_character(c: char) -> bool {
    matches!(
        c,
        '\\' | '.'
            | '+'
            | '*'
            | '?'
            | '('
            | ')'
            | '|'
            | '['
            | ']'
            | '{'
            | '}'
            | '^'
            | '$'
            | '#'
            | '&'
            | '-'
            | '~'
    )
}

/// A builder for a [`Regex`] with configurable flags, mirroring the small part
/// of `regex::RegexBuilder` that Engram uses.
pub struct RegexBuilder<'a> {
    pattern: &'a str,
    case_insensitive: bool,
    dot_matches_new_line: bool,
    match_limit: u64,
}

impl<'a> RegexBuilder<'a> {
    /// Start building a regex for `pattern`.
    pub fn new(pattern: &'a str) -> Self {
        RegexBuilder {
            pattern,
            case_insensitive: false,
            dot_matches_new_line: false,
            match_limit: DEFAULT_MATCH_LIMIT,
        }
    }

    /// The work units each `try_` call on the built regex may spend (see
    /// [`MatchBudget`] for the unit; default [`DEFAULT_MATCH_LIMIT`]). 0 makes
    /// every `try_` call fail; it does not mean "unlimited". The plain methods
    /// ignore the limit.
    pub fn match_limit(&mut self, units: u64) -> &mut Self {
        self.match_limit = units;
        self
    }

    /// Enable case-insensitive matching (Unicode simple case folding in Unicode
    /// mode; ASCII folding under `(?-u)`).
    pub fn case_insensitive(&mut self, yes: bool) -> &mut Self {
        self.case_insensitive = yes;
        self
    }

    /// Make `.` match newlines too (the `s` flag).
    pub fn dot_matches_new_line(&mut self, yes: bool) -> &mut Self {
        self.dot_matches_new_line = yes;
        self
    }

    /// Compile the configured pattern.
    pub fn build(&self) -> Result<Regex, Error> {
        // Checked first, before anything is allocated for the pattern.
        if self.pattern.len() > MAX_PATTERN_BYTES {
            return Err(Error(format!(
                "pattern too large (> {MAX_PATTERN_BYTES} bytes)"
            )));
        }
        // The builder sets the starting flags; inline `(?…)` flags override
        // them. `unicode` and `multi_line` are controlled by the pattern only.
        let initial = Flags {
            case_insensitive: self.case_insensitive,
            dot_matches_new_line: self.dot_matches_new_line,
            ..Flags::default()
        };
        let (tree, group_count, flags) =
            ast::parse(self.pattern, initial).map_err(|e| Error(e.to_string()))?;
        let program = program::compile(&tree, group_count, flags, MAX_PROGRAM_INSTS)
            .map_err(|e| Error(e.to_string()))?;
        Ok(Regex {
            program,
            match_limit: self.match_limit,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalar_range_relation_respects_boundaries_and_below_first_priority() {
        assert_eq!(scalar::scalar_range_relation(4, 5, 7), 0);
        assert_eq!(scalar::scalar_range_relation(5, 5, 7), 1);
        assert_eq!(scalar::scalar_range_relation(6, 5, 7), 1);
        assert_eq!(scalar::scalar_range_relation(7, 5, 7), 1);
        assert_eq!(scalar::scalar_range_relation(8, 5, 7), 2);

        // Both predicates hold for reversed endpoints; the first branch wins.
        assert_eq!(scalar::scalar_range_relation(7, 10, 5), 0);
        assert_eq!(scalar::scalar_range_relation(11, 10, 5), 2);
    }

    #[test]
    fn escape_neutralizes_metacharacters_and_round_trips() {
        // Every escaped metacharacter becomes a literal, so the escaped string
        // matches itself exactly and matches nothing broader.
        let raw = r"a.b*c+d?(e)|[f]{g}^h$#&-~i\j";
        let escaped = escape(raw);
        let re = Regex::new(&escaped).unwrap();
        assert!(
            re.is_match(raw),
            "escaped pattern must match its own literal"
        );
        // `.` is escaped, so it must NOT act as a wildcard.
        assert!(!Regex::new(&escape("a.c")).unwrap().is_match("axc"));
        assert!(Regex::new(&escape("a.c")).unwrap().is_match("a.c"));
        // A metacharacter-free string is returned unchanged.
        assert_eq!(escape("hello world 123"), "hello world 123");
    }

    fn find_span(pat: &str, text: &str) -> Option<(usize, usize)> {
        Regex::new(pat)
            .unwrap()
            .find(text)
            .map(|m| (m.start(), m.end()))
    }

    fn group_spans(pat: &str, text: &str) -> Vec<Option<(usize, usize)>> {
        let re = Regex::new(pat).unwrap();
        let caps = re.captures(text).unwrap();
        (0..caps.len())
            .map(|i| caps.get(i).map(|m| (m.start(), m.end())))
            .collect()
    }

    #[test]
    fn replace_all_with_closure() {
        // The shape Engram's media replace_all uses: a closure reading groups.
        let re = Regex::new(r"(\d+)").unwrap();
        let out = re.replace_all("a12b345c", |caps: &Captures| {
            format!("[{}]", caps.get(1).unwrap().as_str())
        });
        assert_eq!(out, "a[12]b[345]c");
        // No match ⇒ borrowed unchanged.
        let out = re.replace_all("abc", |_: &Captures| String::new());
        assert_eq!(out, "abc");
        assert!(matches!(out, std::borrow::Cow::Borrowed(_)));
    }

    #[test]
    fn replace_all_with_string_refs() {
        let re = Regex::new(r"(\w+)@(\w+)").unwrap();
        assert_eq!(re.replace_all("x a@b y", "$2.$1"), "x b.a y");
        assert_eq!(re.replace_all("a@b", "${1}_${2}"), "a_b");
        // `$$` is a literal dollar; `$0` is the whole match.
        assert_eq!(re.replace_all("a@b", "$$$0"), "$a@b");
        // A group number that overflows `usize` must not panic — it expands empty.
        assert_eq!(re.replace_all("a@b", "x$99999999999999999999y"), "xy");
    }

    #[test]
    fn replace_all_empty_match_semantics() {
        // Matches `regex`: an empty-matching pattern inserts between chars without
        // doubling at the seams.
        assert_eq!(Regex::new("").unwrap().replace_all("ab", "-"), "-a-b-");
        assert_eq!(Regex::new("a*").unwrap().replace_all("aba", "-"), "-b-");
    }

    #[test]
    fn find_iter_and_captures_iter() {
        let re = Regex::new(r"\d+").unwrap();
        let spans: Vec<_> = re
            .find_iter("a1b22c333")
            .map(|m| m.as_str().to_string())
            .collect();
        assert_eq!(spans, ["1", "22", "333"]);
        let re = Regex::new(r"(\w)=(\d)").unwrap();
        let pairs: Vec<_> = re
            .captures_iter("x=1 y=2")
            .map(|c| {
                format!(
                    "{}{}",
                    c.get(1).unwrap().as_str(),
                    c.get(2).unwrap().as_str()
                )
            })
            .collect();
        assert_eq!(pairs, ["x1", "y2"]);
    }

    #[test]
    fn captures_reports_group_boundaries() {
        // Overall match + one group.
        assert_eq!(
            group_spans(r"(\d+)-(\d+)", "x12-345y"),
            vec![Some((1, 7)), Some((1, 3)), Some((4, 7))]
        );
        // A non-participating alternation branch is `None`.
        let caps = Regex::new(r"(a)|(b)").unwrap().captures("b").unwrap();
        assert_eq!(caps.get(0).map(|m| m.as_str()), Some("b"));
        assert_eq!(caps.get(1), None); // (a) did not participate
        assert_eq!(caps.get(2).map(|m| m.as_str()), Some("b"));
        // No match ⇒ None.
        assert!(Regex::new(r"(z)").unwrap().captures("abc").is_none());
    }

    #[test]
    fn captures_noncapturing_group_has_no_slot() {
        let caps = Regex::new(r"(?:ab)+(c)")
            .unwrap()
            .captures("ababc")
            .unwrap();
        assert_eq!(caps.len(), 2); // group 0 + the one capturing group
        assert_eq!(caps.get(1).map(|m| m.as_str()), Some("c"));
    }

    #[test]
    fn captures_last_iteration_wins_in_repeat() {
        // A quantified group captures its last iteration (matching `regex`).
        let caps = Regex::new(r"(\d)+").unwrap().captures("789").unwrap();
        assert_eq!(caps.get(0).map(|m| m.as_str()), Some("789"));
        assert_eq!(caps.get(1).map(|m| m.as_str()), Some("9"));
    }

    #[test]
    fn captures_media_pattern_shape() {
        // The shape of Engram's media-tag regex: disjoint quoted alternatives.
        let re = Regex::new(r#"<img src=(?:"([^"]+)"|'([^']+)')>"#).unwrap();
        let caps = re.captures(r#"<img src="a.png">"#).unwrap();
        assert_eq!(caps.get(1).map(|m| m.as_str()), Some("a.png"));
        assert_eq!(caps.get(2), None);
        let caps = re.captures(r#"<img src='b.gif'>"#).unwrap();
        assert_eq!(caps.get(1), None);
        assert_eq!(caps.get(2).map(|m| m.as_str()), Some("b.gif"));
    }

    #[test]
    fn too_many_groups_is_rejected() {
        let pat = "()".repeat(1001);
        assert!(Regex::new(&pat).is_err());
    }

    #[test]
    fn find_reports_leftmost_greedy_extent() {
        // Leftmost start, greedy end.
        assert_eq!(find_span("a+", "xaaay"), Some((1, 4)));
        assert_eq!(find_span("a+", "xaay aaaa"), Some((1, 3))); // leftmost, not longest-overall
                                                                // as_str reflects the span.
        let re = Regex::new(r"\d+").unwrap();
        assert_eq!(re.find("abc123def").unwrap().as_str(), "123");
        // No match.
        assert_eq!(find_span("z", "abc"), None);
    }

    #[test]
    fn find_lazy_vs_greedy() {
        assert_eq!(find_span("a+?", "aaaa"), Some((0, 1))); // lazy: as few as possible
        assert_eq!(find_span("a+", "aaaa"), Some((0, 4))); // greedy: as many as possible
    }

    #[test]
    fn find_empty_and_anchored() {
        assert_eq!(find_span("a?", "b"), Some((0, 0))); // empty match at start
        assert_eq!(find_span("", "xyz"), Some((0, 0))); // empty pattern
        assert_eq!(find_span("^abc", "zabc"), None); // anchored, no match past 0
        assert_eq!(find_span(r"abc$", "abc"), Some((0, 3)));
    }

    #[test]
    fn find_nullable_loops_match_greedily() {
        // The extent problem `find` must get right: a loop whose body can match
        // empty must still consume the whole greedy run, not stop at the empty
        // prefix. (Cross-checked against the `regex` crate in the integration test.)
        assert_eq!(find_span("(a?)*", "aaa"), Some((0, 3)));
        assert_eq!(find_span("(a*)*", "aaaa"), Some((0, 4)));
        assert_eq!(find_span("(a?)+", "aa"), Some((0, 2)));
        // A lazy nullable loop prefers the empty match.
        assert_eq!(find_span("(a??)+", "aa"), Some((0, 0)));
    }

    #[test]
    fn find_returns_byte_offsets_for_multibyte_text() {
        // "é" is 2 bytes, "😀" is 4 — offsets must be byte, not char, indices.
        let re = Regex::new("b").unwrap();
        let m = re.find("é😀b").unwrap();
        assert_eq!((m.start(), m.end()), (6, 7)); // 2 + 4 = 6 bytes precede 'b'
        assert_eq!(m.as_str(), "b");
    }

    #[test]
    fn literals_and_dot() {
        assert!(Regex::new("abc").unwrap().is_match("xxabcyy"));
        assert!(!Regex::new("abc").unwrap().is_match("abx"));
        assert!(Regex::new("a.c").unwrap().is_match("axc"));
        assert!(!Regex::new("a.c").unwrap().is_match("a\nc")); // `.` excludes \n
        assert!(Regex::new("(?s)a.c").unwrap().is_match("a\nc")); // dot-all
    }

    #[test]
    fn quantifiers() {
        assert!(Regex::new("ab*c").unwrap().is_match("ac"));
        assert!(Regex::new("ab+c").unwrap().is_match("abbbc"));
        assert!(!Regex::new("ab+c").unwrap().is_match("ac"));
        assert!(Regex::new("a{2,3}").unwrap().is_match("aaaa"));
        assert!(!Regex::new("^a{2,3}$").unwrap().is_match("a"));
    }

    #[test]
    fn classes_and_escapes() {
        assert!(Regex::new(r"\d+").unwrap().is_match("abc123"));
        assert!(Regex::new(r"[a-c]+").unwrap().is_match("zzbbc"));
        assert!(!Regex::new(r"[^a-c]").unwrap().is_match("a"));
        assert!(Regex::new(r"a\.b").unwrap().is_match("a.b"));
        assert!(!Regex::new(r"a\.b").unwrap().is_match("axb"));
    }

    #[test]
    fn anchors_and_boundaries() {
        assert!(Regex::new("^abc$").unwrap().is_match("abc"));
        assert!(!Regex::new("^abc$").unwrap().is_match("xabc"));
        assert!(Regex::new(r"\bword\b").unwrap().is_match("a word here"));
        assert!(!Regex::new(r"\bword\b").unwrap().is_match("keywords"));
    }

    #[test]
    fn alternation_and_groups() {
        assert!(Regex::new("cat|dog").unwrap().is_match("i have a dog"));
        assert!(Regex::new(r"(\d+)-(\d+)").unwrap().is_match("x 12-345 y"));
        assert!(!Regex::new(r"(\d+)-(\d+)").unwrap().is_match("nope"));
    }

    #[test]
    fn case_insensitive() {
        let re = RegexBuilder::new("hello")
            .case_insensitive(true)
            .build()
            .unwrap();
        assert!(re.is_match("HeLLo"));
        assert!(!Regex::new("hello").unwrap().is_match("HELLO"));
    }

    #[test]
    fn unicode_case_folding() {
        let ci = |p: &str| RegexBuilder::new(p).case_insensitive(true).build().unwrap();
        // Accented Latin folds both directions.
        assert!(ci("café").is_match("CAFÉ"));
        assert!(ci("CAFÉ").is_match("café"));
        // Greek final sigma: σ, ς and Σ are all in one fold orbit.
        assert!(ci("σ").is_match("ς"));
        assert!(ci("ς").is_match("Σ"));
        // Special simple folds a std upper/lower closure would miss.
        assert!(ci("k").is_match("\u{212A}")); // KELVIN SIGN
        assert!(ci("å").is_match("\u{212B}")); // ANGSTROM SIGN
        assert!(ci("s").is_match("ſ")); // LATIN SMALL LETTER LONG S
                                        // Inside a class, too.
        assert!(ci("[σ]").is_match("Σ"));
        // `(?-u)` reverts to ASCII folding: é/É no longer fold.
        assert!(!RegexBuilder::new("(?-u)é")
            .case_insensitive(true)
            .build()
            .unwrap()
            .is_match("É"));
    }

    #[test]
    fn over_large_pattern_is_rejected() {
        assert!(Regex::new("a{0,10000000}").is_err());
    }

    #[test]
    fn compile_path_dos_patterns_are_rejected_not_crashed() {
        // Regression guards for compile-time DoS (found in security review):
        // huge `{m,n}` bounds must be rejected at parse time, not expanded.
        assert!(Regex::new("a{0,4000000000}").is_err()); // would OOM if expanded
        assert!(Regex::new("a{4000000000}").is_err()); // would spin the min-loop
        assert!(Regex::new("a{4000000000,}").is_err());
        // Deeply nested groups must error, not overflow the stack.
        let deep = format!("{}a{}", "(".repeat(100_000), ")".repeat(100_000));
        assert!(Regex::new(&deep).is_err());
        // Sanity: a reasonable bound still works.
        assert!(Regex::new("a{2,5}").unwrap().is_match("aaa"));
    }

    #[test]
    fn unicode_classes_by_default() {
        // `\w` is Unicode by default → matches accented letters and CJK.
        assert!(Regex::new(r"^\w+$").unwrap().is_match("café"));
        assert!(Regex::new(r"^\w+$").unwrap().is_match("日本語"));
        // `(?-u)` reverts to ASCII → accented letters are NOT word chars.
        assert!(!Regex::new(r"(?-u)^\w+$").unwrap().is_match("café"));
        // Unicode digits.
        assert!(Regex::new(r"^\d+$").unwrap().is_match("١٢٣")); // Arabic-Indic
        assert!(!Regex::new(r"(?-u)^\d+$").unwrap().is_match("١٢٣"));
    }

    #[test]
    fn unicode_properties() {
        assert!(Regex::new(r"\p{Alphabetic}").unwrap().is_match("ω"));
        assert!(Regex::new(r"\p{Nd}").unwrap().is_match("५")); // Devanagari 5
        assert!(Regex::new(r"\p{Mark}").unwrap().is_match("a\u{0301}")); // combining acute
        assert!(!Regex::new(r"\p{Mark}").unwrap().is_match("abc"));
        // Negated property.
        assert!(Regex::new(r"^\P{Alphabetic}+$").unwrap().is_match("123 !"));
        // Unknown property is a compile error.
        assert!(Regex::new(r"\p{Nonsense}").is_err());
        // A class mixing a Unicode property and a literal.
        assert!(Regex::new(r"^[\p{Nd}_]+$").unwrap().is_match("5_٣"));
    }

    #[test]
    fn unicode_word_boundary() {
        // `\b` uses Unicode word chars by default: "café" is one word.
        assert!(Regex::new(r"\bcafé\b").unwrap().is_match("un café ici"));
        assert!(!Regex::new(r"\bcaf\b").unwrap().is_match("café")); // no boundary inside
    }

    #[test]
    fn no_catastrophic_backtracking() {
        // A pattern that destroys naive backtrackers; the Pike VM stays linear.
        let re = Regex::new("(a*)*b").unwrap();
        let input = "a".repeat(50);
        assert!(!re.is_match(&input)); // no trailing b
    }
}

#[cfg(test)]
mod scan_tests {
    //! [`Scan`] finds every match in one pass. These tests hold it to the
    //! definition it replaces: search, then search again from the match's end.

    use crate::ast::{self, Flags};
    use crate::program::{compile, Input, Program, Scan, Unmetered};

    fn program(pattern: &str) -> Option<Program> {
        let (tree, groups, flags) = ast::parse(pattern, Flags::default()).ok()?;
        compile(&tree, groups, flags, 10_000).ok()
    }

    /// The restart-at-every-match iterator, one full capture search per match.
    fn by_restarting(program: &Program, input: &Input) -> Vec<Vec<Option<usize>>> {
        let char_at = |byte: usize| input.offsets.binary_search(&byte).unwrap();
        let (mut from, mut last_end, mut out) = (0, None, Vec::new());
        while from <= input.chars.len() {
            let Ok(found) = program.captures_from(input, from, &mut Unmetered);
            let Some(slots) = found else { break };
            let (start, end) = (char_at(slots[0].unwrap()), char_at(slots[1].unwrap()));
            from = if start == end { end + 1 } else { end };
            if start == end && last_end == Some(end) {
                continue;
            }
            last_end = Some(end);
            out.push(slots);
        }
        out
    }

    fn by_scanning(program: &Program, input: &Input) -> Vec<Vec<Option<usize>>> {
        let mut scan = Scan::new(program);
        let (mut lists, mut out) = (None, Vec::new());
        while let Ok(Some(span)) = scan.next(program, input, &mut Unmetered) {
            let Ok(slots) = program.captures_of(input, span, &mut lists, &mut Unmetered);
            out.push(slots);
        }
        out
    }

    /// A small deterministic generator, so a failure can be replayed.
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n as u64) as usize
        }
    }

    /// A random pattern over a tiny alphabet, so that matches, overlaps, empty
    /// matches and abandoned higher-priority threads are all common.
    fn pattern(rng: &mut Rng, depth: usize) -> String {
        const ATOMS: [&str; 14] = [
            "a", "b", "é", ".", "[ab]", "[^a]", "", "^", "$", r"\b", r"\B", "(?m:^)", "(?m:$)",
            "(?s:.)",
        ];
        if depth == 0 || rng.below(3) == 0 {
            return ATOMS[rng.below(ATOMS.len())].to_string();
        }
        match rng.below(6) {
            0 => pattern(rng, depth - 1) + &pattern(rng, depth - 1),
            1 => format!("{}|{}", pattern(rng, depth - 1), pattern(rng, depth - 1)),
            2 => format!("({})", pattern(rng, depth - 1)),
            3 => format!(
                "(?:{}|{})",
                pattern(rng, depth - 1),
                pattern(rng, depth - 1)
            ),
            _ => {
                const QUANTIFIERS: [&str; 8] = ["*", "+", "?", "*?", "+?", "??", "{2}", "{1,3}"];
                let quantifier = QUANTIFIERS[rng.below(QUANTIFIERS.len())];
                format!("(?:{}){quantifier}", pattern(rng, depth - 1))
            }
        }
    }

    fn text(rng: &mut Rng) -> String {
        const CHARS: [char; 6] = ['a', 'a', 'b', 'é', ' ', '\n'];
        (0..rng.below(12))
            .map(|_| CHARS[rng.below(CHARS.len())])
            .collect()
    }

    #[test]
    fn one_pass_matches_restarting_on_a_random_corpus() {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let mut compared = 0;
        for _ in 0..6_000 {
            let source = pattern(&mut rng, 4);
            let Some(program) = program(&source) else {
                continue;
            };
            for _ in 0..8 {
                let text = text(&mut rng);
                let input = Input::new(&text);
                assert_eq!(
                    by_scanning(&program, &input),
                    by_restarting(&program, &input),
                    "pattern {source:?} text {text:?}"
                );
                compared += 1;
            }
        }
        assert!(compared > 30_000, "only {compared} cases compiled");
    }

    #[test]
    fn a_stopped_scan_yields_nothing_more() {
        let program = program("a").unwrap();
        let input = Input::new("aaa");
        let mut scan = Scan::new(&program);
        let Ok(first) = scan.next(&program, &input, &mut Unmetered);
        assert_eq!(first, Some((0, 1)));
        scan.stop();
        let Ok(after) = scan.next(&program, &input, &mut Unmetered);
        assert_eq!(after, None);
    }
}
