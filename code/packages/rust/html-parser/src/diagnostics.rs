//! # A diagnostic list with a ceiling
//!
//! Every malformed byte can raise a diagnostic, and each one owns two strings:
//! a page of NUL bytes cost about 370 bytes of heap per input byte (issue
//! #23707). So the list keeps the first `max` and counts the rest, as the
//! tokenizer's own list does.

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

// Read-only: the only way to add one is `push`, which enforces the ceiling.
impl Deref for Diagnostics {
    type Target = [ParserDiagnostic];

    fn deref(&self) -> &Self::Target {
        &self.stored
    }
}
