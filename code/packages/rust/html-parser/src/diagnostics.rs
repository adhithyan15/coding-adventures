//! # A diagnostic list with a ceiling
//!
//! Every malformed byte can raise a diagnostic, and each one owns two strings:
//! a page of NUL bytes cost about 370 bytes of heap per input byte (issue
//! #23707). So the list keeps the first `max` and counts the rest, as the
//! tokenizer's own list does.
//!
//! One diagnostic may not be lost that way: the one saying the document was
//! ended early. A page can fill the list with cheap mistakes and only then
//! reach the depth limit, and a caller who saw only a count would take the cut
//! document for the whole one. So that report is stored past the ceiling. It is
//! raised at most once per parser, which keeps the list at `max + 1` entries or
//! fewer:
//!
//! ```text
//!   max 3:   e1 e2 e3 | e4 e5 (counted)  |  halt (stored anyway)
//!   stored:  e1 e2 e3 halt        dropped: 2
//! ```

use std::ops::Deref;

use crate::ParserDiagnostic;

/// The stored diagnostics, oldest first, and how many did not fit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Diagnostics {
    stored: Vec<ParserDiagnostic>,
    max: usize,
    dropped: usize,
}

impl Diagnostics {
    pub(crate) fn new(max: usize) -> Self {
        Self {
            stored: Vec::new(),
            max,
            dropped: 0,
        }
    }

    pub(crate) fn push(&mut self, diagnostic: ParserDiagnostic) {
        if self.stored.len() < self.max {
            self.stored.push(diagnostic);
        } else {
            self.dropped = self.dropped.saturating_add(1);
        }
    }

    /// Store `diagnostic` even when the list is full. Only for a report the
    /// caller cannot do without and that is raised at most once, as
    /// `HtmlParser::halt_at_depth_limit` does: anything repeatable would undo
    /// the ceiling.
    pub(crate) fn push_past_ceiling(&mut self, diagnostic: ParserDiagnostic) {
        self.stored.push(diagnostic);
    }

    pub(crate) fn dropped(&self) -> usize {
        self.dropped
    }

    pub(crate) fn into_vec(self) -> Vec<ParserDiagnostic> {
        self.stored
    }
}

impl Default for Diagnostics {
    fn default() -> Self {
        Self::new(crate::limits::DEFAULT_MAX_DIAGNOSTICS)
    }
}

// Read-only: adding goes through `push`, which enforces the ceiling, or the
// single exception above.
impl Deref for Diagnostics {
    type Target = [ParserDiagnostic];

    fn deref(&self) -> &Self::Target {
        &self.stored
    }
}
