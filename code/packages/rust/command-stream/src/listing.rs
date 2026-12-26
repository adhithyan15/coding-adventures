//! A text buffer with a hard size limit, for human-readable decode listings.
//!
//! A listing is many times longer than the bytes it describes (one byte can
//! become a line), so a small hostile input could otherwise produce a very
//! large output. [`Listing`] stops at its limit and says so.

use alloc::string::String;
use core::fmt::{self, Write};

/// Appended once when text had to be dropped.
pub const CUT: &str = "...[cut]\n";

/// Bounded output. Writing past the limit is silently dropped after [`CUT`].
pub struct Listing {
    text: String,
    limit: usize,
    cut: bool,
}

impl Listing {
    /// At most `limit` bytes of text, plus [`CUT`].
    pub fn new(limit: usize) -> Self {
        Listing {
            text: String::new(),
            limit,
            cut: false,
        }
    }

    pub fn is_cut(&self) -> bool {
        self.cut
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn into_string(self) -> String {
        self.text
    }
}

impl Write for Listing {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if self.cut {
            return Ok(());
        }
        if s.len() > self.limit.saturating_sub(self.text.len()) {
            self.cut = true;
            self.text.push_str(CUT);
        } else {
            self.text.push_str(s);
        }
        Ok(())
    }
}
