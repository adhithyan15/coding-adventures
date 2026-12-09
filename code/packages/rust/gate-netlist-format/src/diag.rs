//! Bounded diagnostics: how `validate()` keeps its *output* small.
//!
//! ## The problem
//!
//! A validator that pushes one string per violation has an output size
//! proportional to the number of violations, and a hostile document can make
//! that number far larger than the document: one instance of a module with
//! 100 000 input ports, left unconnected, is 100 000 rule-R3 violations; a
//! thousand such instances are 100 million. A 156 KB file could therefore
//! demand over 200 MB of messages, and a 1 MB file was killed by the OOM
//! killer. The fix cannot be "truncate the list afterwards": by then the
//! memory is spent. The rules must stop *producing* violations.
//!
//! ## The design
//!
//! Every rule reports through a [`Sink`]:
//!
//! * each *(module, rule)* pair may emit at most [`MAX_DIAGNOSTICS_PER_RULE`]
//!   messages; once the cap is reached the rule's loop is expected to stop
//!   (the [`Sink::error`]/[`Sink::warn`] methods return `false` to say so),
//!   and one note, `at least N further violations suppressed`, replaces the
//!   rest;
//! * the whole report holds at most [`MAX_DIAGNOSTICS`] errors and
//!   [`MAX_DIAGNOSTICS`] warnings, and one final line says how much more
//!   there was;
//! * messages are built by a closure that only runs when there is room, so a
//!   suppressed violation costs no allocation;
//! * names inside messages are clipped (see [`clip`]) so that one message is
//!   small even when a name is huge.
//!
//! Errors and warnings are budgeted separately on purpose: a flood of
//! warnings must never leave `errors` empty and so make an invalid netlist
//! look valid. The first error of every rule is always kept, because a rule's
//! cap is at least one and the error budget is only ever used up by errors.

use crate::netlist::{ValidationReport, MAX_MESSAGE_CHARS};

/// Most messages one rule may emit for one module.
pub const MAX_DIAGNOSTICS_PER_RULE: usize = 100;
/// Most errors (and, separately, most warnings) one `validate()` call returns.
pub const MAX_DIAGNOSTICS: usize = 1000;
/// Longest piece of a name copied into a message, in characters.
const CLIP_CHARS: usize = 64;

// The two budgets are indexed by kind.
const ERR: usize = 0;
const WARN: usize = 1;

/// A name shortened for use inside a diagnostic. Names come from the document
/// and may be megabytes long; a message must not be.
pub(crate) fn clip(s: &str) -> String {
    let mut it = s.chars();
    let mut out: String = it.by_ref().take(CLIP_CHARS).collect();
    if it.next().is_some() {
        out.push('…');
    }
    out
}

/// `clip` plus Rust-style quoting (`"name"`), the form `{:?}` gave for short
/// names.
pub(crate) fn q(s: &str) -> String {
    format!("{:?}", clip(s))
}

struct RuleState {
    rule: &'static str,
    kind: usize,
    taken: usize,
    suppressed: usize,
    hit: bool,
}

/// Collects diagnostics under the caps described in the module docs.
pub(crate) struct Sink {
    out: [Vec<String>; 2],
    /// Messages emitted so far, per kind.
    total: [usize; 2],
    /// Messages (including notes) that did not fit the global budget.
    dropped: [usize; 2],
    scope: String,
    rules: Vec<RuleState>,
}

impl Sink {
    pub(crate) fn new() -> Self {
        Self {
            out: [Vec::new(), Vec::new()],
            total: [0, 0],
            dropped: [0, 0],
            scope: String::new(),
            rules: Vec::new(),
        }
    }

    /// Start reporting for module `module` (or, with `""`, for the netlist as
    /// a whole): the per-rule counters begin again.
    pub(crate) fn begin(&mut self, module: &str) {
        self.flush();
        self.scope = clip(module);
    }

    fn state(&mut self, rule: &'static str, kind: usize) -> usize {
        if let Some(i) = self
            .rules
            .iter()
            .position(|s| s.rule == rule && s.kind == kind)
        {
            return i;
        }
        self.rules.push(RuleState {
            rule,
            kind,
            taken: 0,
            suppressed: 0,
            hit: false,
        });
        self.rules.len() - 1
    }

    fn room(&self, kind: usize) -> bool {
        self.total[kind] < MAX_DIAGNOSTICS
    }

    /// Is there still room for another *error* of `rule` in this scope? A
    /// rule's loop may call this before doing optional work; `false` means
    /// "stop, the cap was reached" and is remembered for the final note.
    pub(crate) fn open(&mut self, rule: &'static str) -> bool {
        self.open_kind(rule, ERR)
    }

    /// [`Sink::open`] for a rule that reports *warnings*.
    pub(crate) fn open_warn(&mut self, rule: &'static str) -> bool {
        self.open_kind(rule, WARN)
    }

    fn open_kind(&mut self, rule: &'static str, kind: usize) -> bool {
        let i = self.state(rule, kind);
        let ok = self.rules[i].taken < MAX_DIAGNOSTICS_PER_RULE && self.room(kind);
        if !ok {
            self.rules[i].hit = true;
        }
        ok
    }

    /// Report an error. Returns `false` when it was suppressed (the caller
    /// should stop looking for more of this rule).
    pub(crate) fn error(&mut self, rule: &'static str, msg: impl FnOnce() -> String) -> bool {
        self.emit(rule, ERR, msg)
    }

    /// Report a warning; same contract as [`Sink::error`].
    pub(crate) fn warn(&mut self, rule: &'static str, msg: impl FnOnce() -> String) -> bool {
        self.emit(rule, WARN, msg)
    }

    fn emit(&mut self, rule: &'static str, kind: usize, msg: impl FnOnce() -> String) -> bool {
        if !self.open_kind(rule, kind) {
            let i = self.state(rule, kind);
            self.rules[i].suppressed += 1;
            if !self.room(kind) {
                self.dropped[kind] += 1;
            }
            return false;
        }
        let i = self.state(rule, kind);
        self.rules[i].taken += 1;
        self.total[kind] += 1;
        self.out[kind].push(msg());
        true
    }

    /// Turn the counters of the finished scope into "N further" notes.
    fn flush(&mut self) {
        let rules = std::mem::take(&mut self.rules);
        for s in rules {
            // (a suppressed message always sets `hit`, so `hit` is enough)
            if !s.hit {
                continue;
            }
            let where_ = if self.scope.is_empty() {
                String::new()
            } else {
                format!("module {:?}: ", self.scope)
            };
            let count = if s.suppressed > 0 {
                format!("at least {} further", s.suppressed)
            } else {
                "further".to_string()
            };
            let note = format!(
                "{}: {where_}{count} violations suppressed (limit {MAX_DIAGNOSTICS_PER_RULE} per rule per module)",
                s.rule
            );
            if self.room(s.kind) {
                self.total[s.kind] += 1;
                self.out[s.kind].push(note);
            } else {
                self.dropped[s.kind] += 1;
            }
        }
    }

    /// Close the last scope and produce the report.
    pub(crate) fn finish(mut self) -> ValidationReport {
        self.flush();
        for kind in [ERR, WARN] {
            if self.dropped[kind] > 0 {
                self.out[kind].push(format!(
                    "report truncated: at least {} further diagnostics dropped (limit {MAX_DIAGNOSTICS} per kind)",
                    self.dropped[kind]
                ));
            }
        }
        let [errors, warnings] = self.out;
        ValidationReport { errors, warnings }
    }
}

// A diagnostic is also cut to `MAX_MESSAGE_CHARS` when `validate` sanitises it.
const _: () = assert!(MAX_MESSAGE_CHARS >= CLIP_CHARS);
