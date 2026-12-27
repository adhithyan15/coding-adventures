//! PCRE2, the backtracking engine of the safety comparison (H2). Built only
//! with the `pcre2` feature.
//!
//! Every match runs under PCRE2's own match, depth and heap limits. They do
//! **not** bound a whole search: in an unanchored search the match limit's
//! count restarts from zero at each start position (`pcre2api`, under
//! `pcre2_set_match_limit`; checked with `pcre2test`'s `find_limits`, which
//! reports the same minimum for `a*a*a*b` anchored and not). A search of an
//! N-character text can therefore do about N times the limit before it ends:
//! in the first full run, one search of an 8,000-character attack took 1,111 s.
//!
//! So a whole search is bounded by **time**, from outside, in chunks:
//!
//! ```text
//! text:   |---- chunk 1 ----|---- chunk 2 ----|-- ... --|-- last --|
//! starts:  0 .. last1        next .. last2                   .. len
//!          one pcre2_match each, with the offset limit = its last start;
//!          between calls: has the deadline passed?  yes -> Stopped
//! ```
//!
//! Each call tries the start positions of its chunk only, under the same
//! per-start limits as before, so a call ends within `CHUNK_BYTES` times them.
//! The answer is that of one unanchored call: the starts are tried in the same
//! order, and the first match or limit ends the search either way.
//!
//! **Why the chunks are cut where they are.** A call tries its own start
//! offset whatever the pattern says, so a cut must not add a start that one
//! call would skip. `pcre2_pattern_info` tells:
//!
//! - an anchored pattern (`^a`, and `(?s).*a`, which PCRE2 anchors) tries one
//!   start: one call, as before;
//! - a pattern that starts at a line start (`.*a` without `(?s)`) begins each
//!   chunk just after a `\n` (only with LF newlines; otherwise one call);
//! - any other pattern is cut at a character boundary.
//!
//! **What chunks cost.** A call that cannot find the pattern's required
//! character in what is left of the text ends at once, and PCRE2 looks for it
//! again from each call's start (in at most a few kilobytes, about a byte a
//! nanosecond). Measured on linear patterns: about 4 us more at 2,000
//! characters and 65 us more at 8,000. H2 calls no growth below 500 us, so
//! this cannot make a linear pattern look super-linear. A chunk of
//! [`CHUNK_BYTES`] starts can still run for that many times the per-start
//! limit past the deadline (at the 1,111 s search's rate, ~0.14 s a start, up
//! to ~36 s); fewer starts a chunk would cost more calls.
//!
//! The chunks after the first skip PCRE2's UTF check: a `&str` is valid
//! UTF-8, and every chunk starts on a character boundary. JIT is not used:
//! the limits are those of the interpreter.

pub use crate::chunks::{names_g_or_verb, Cuts, CHUNK_BYTES};
use std::ffi::{c_int, c_void};
use std::ptr::{null, NonNull};

const UTF: u32 = 0x0008_0000;
const USE_OFFSET_LIMIT: u32 = 0x0080_0000;
const NO_UTF_CHECK: u32 = 0x4000_0000;
const ANCHORED: u32 = 0x8000_0000;
const INFO_ALLOPTIONS: u32 = 0;
const INFO_FIRSTCODETYPE: u32 = 6;
const INFO_NEWLINE: u32 = 20;
/// `PCRE2_INFO_FIRSTCODETYPE`: the match starts at a line start.
const STARTS_A_LINE: u32 = 2;
const NEWLINE_LF: u32 = 2;
const NOMATCH: c_int = -1;
const MATCHLIMIT: c_int = -47;
const DEPTHLIMIT: c_int = -53;
const HEAPLIMIT: c_int = -63;

extern "C" {
    fn pcre2_compile_8(
        pattern: *const u8,
        len: usize,
        options: u32,
        error: *mut c_int,
        offset: *mut usize,
        context: *const c_void,
    ) -> *mut c_void;
    fn pcre2_code_free_8(code: *mut c_void);
    fn pcre2_match_data_create_from_pattern_8(
        code: *const c_void,
        context: *const c_void,
    ) -> *mut c_void;
    fn pcre2_match_data_free_8(data: *mut c_void);
    fn pcre2_match_context_create_8(context: *const c_void) -> *mut c_void;
    fn pcre2_match_context_free_8(context: *mut c_void);
    fn pcre2_set_match_limit_8(context: *mut c_void, value: u32) -> c_int;
    fn pcre2_set_depth_limit_8(context: *mut c_void, value: u32) -> c_int;
    fn pcre2_set_heap_limit_8(context: *mut c_void, kibibytes: u32) -> c_int;
    fn pcre2_set_offset_limit_8(context: *mut c_void, value: usize) -> c_int;
    fn pcre2_pattern_info_8(code: *const c_void, what: u32, out: *mut c_void) -> c_int;
    fn pcre2_match_8(
        code: *const c_void,
        subject: *const u8,
        len: usize,
        start: usize,
        options: u32,
        data: *mut c_void,
        context: *mut c_void,
    ) -> c_int;
}

/// How one PCRE2 match ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Match,
    NoMatch,
    /// A match, depth or heap limit: the engine gave up.
    Limit,
    /// The caller's deadline passed between two chunks: no answer.
    Stopped,
    Error(i32),
}

/// A compiled pattern with its limits.
pub struct Pcre2 {
    code: NonNull<c_void>,
    data: NonNull<c_void>,
    context: NonNull<c_void>,
    cuts: Cuts,
    /// Is a search tried from a single start? Then one call is bounded by
    /// the per-start limits.
    anchored: bool,
}

/// One `u32` fact from `pcre2_pattern_info`, if PCRE2 gives it.
fn info(code: NonNull<c_void>, what: u32) -> Option<u32> {
    let mut out = 0_u32;
    // SAFETY: `code` is live, and every fact asked for here is a `uint32_t`.
    let status = unsafe { pcre2_pattern_info_8(code.as_ptr(), what, (&raw mut out).cast()) };
    (status == 0).then_some(out)
}

fn cuts(code: NonNull<c_void>) -> Cuts {
    let (Some(options), Some(first), Some(newline)) = (
        info(code, INFO_ALLOPTIONS),
        info(code, INFO_FIRSTCODETYPE),
        info(code, INFO_NEWLINE),
    ) else {
        return Cuts::None;
    };
    if options & ANCHORED != 0 {
        Cuts::None
    } else if first == STARTS_A_LINE {
        if newline == NEWLINE_LF {
            Cuts::AfterNewline
        } else {
            Cuts::None
        }
    } else {
        Cuts::Anywhere
    }
}

impl Pcre2 {
    pub fn new(pattern: &str, match_limit: u32) -> Result<Self, String> {
        let (mut error, mut offset) = (0, 0);
        // SAFETY: the pattern pointer and length are valid, and both out
        // pointers are writable.
        let code = unsafe {
            pcre2_compile_8(
                pattern.as_ptr(),
                pattern.len(),
                UTF | USE_OFFSET_LIMIT,
                &mut error,
                &mut offset,
                null(),
            )
        };
        let code = NonNull::new(code).ok_or_else(|| format!("PCRE2 error {error} at {offset}"))?;
        // SAFETY: `code` is a live compiled pattern.
        let data = unsafe { pcre2_match_data_create_from_pattern_8(code.as_ptr(), null()) };
        // SAFETY: a null general context asks for the default allocator.
        let context = unsafe { pcre2_match_context_create_8(null()) };
        match (NonNull::new(data), NonNull::new(context)) {
            (Some(data), Some(context)) => {
                // SAFETY: `context` is live.
                unsafe {
                    pcre2_set_match_limit_8(context.as_ptr(), match_limit);
                    pcre2_set_depth_limit_8(context.as_ptr(), match_limit);
                    pcre2_set_heap_limit_8(context.as_ptr(), 262_144);
                }
                Ok(Self {
                    code,
                    data,
                    context,
                    // `\G` holds at each call's start, and a verb such as
                    // `(*COMMIT)` can end one unanchored call early: cutting
                    // either could change the answer. Neither is in the
                    // corpus dialects; such a pattern keeps one call.
                    cuts: if names_g_or_verb(pattern) {
                        Cuts::None
                    } else {
                        cuts(code)
                    },
                    anchored: info(code, INFO_ALLOPTIONS).is_some_and(|o| o & ANCHORED != 0),
                })
            }
            _ => {
                // SAFETY: whatever was made is freed once; free accepts null.
                unsafe {
                    pcre2_match_data_free_8(data);
                    pcre2_match_context_free_8(context);
                    pcre2_code_free_8(code.as_ptr());
                }
                Err("PCRE2 could not allocate".to_owned())
            }
        }
    }

    /// Search `text` from its start, to the end.
    pub fn search(&mut self, text: &str) -> Outcome {
        self.search_until(text, &mut || false)
    }

    /// One call for the whole text, whatever the pattern: for tests that
    /// compare the chunked search with it.
    pub fn search_unchunked(&mut self, text: &str) -> Outcome {
        let cuts = std::mem::replace(&mut self.cuts, Cuts::None);
        let outcome = self.search(text);
        self.cuts = cuts;
        outcome
    }

    /// Does a deadline bound this pattern's searches? Not when an unanchored
    /// search must run in one call (`\G`, a verb, or a line-start pattern
    /// without LF newlines): it can still take about N times the limit.
    pub fn deadline_holds(&self) -> bool {
        self.anchored || self.cuts != Cuts::None
    }

    /// How this pattern's searches are cut into chunks.
    pub fn cuts(&self) -> Cuts {
        self.cuts
    }

    /// Search `text` from its start, chunk by chunk, asking `expired` between
    /// two chunks whether to stop.
    pub fn search_until(&mut self, text: &str, expired: &mut dyn FnMut() -> bool) -> Outcome {
        let (mut from, mut options) = (0, 0);
        loop {
            let chunk = self.cuts.chunk(text, from);
            let last = chunk.map_or(text.len(), |(last, _)| last);
            // SAFETY: all three objects are live and the subject outlives the
            // call. `text` is valid UTF-8, which the UTF option requires, and
            // `from` is a character boundary of it, which `NO_UTF_CHECK`
            // requires.
            let code = unsafe {
                pcre2_set_offset_limit_8(self.context.as_ptr(), last);
                pcre2_match_8(
                    self.code.as_ptr(),
                    text.as_ptr(),
                    text.len(),
                    from,
                    options,
                    self.data.as_ptr(),
                    self.context.as_ptr(),
                )
            };
            match code {
                c if c >= 0 => return Outcome::Match,
                NOMATCH => {}
                MATCHLIMIT | DEPTHLIMIT | HEAPLIMIT => return Outcome::Limit,
                other => return Outcome::Error(other),
            }
            let Some((_, next)) = chunk else {
                return Outcome::NoMatch;
            };
            if expired() {
                return Outcome::Stopped;
            }
            (from, options) = (next, NO_UTF_CHECK);
        }
    }
}

impl Drop for Pcre2 {
    fn drop(&mut self) {
        // SAFETY: each was made once in `new` and is freed only here.
        unsafe {
            pcre2_match_data_free_8(self.data.as_ptr());
            pcre2_match_context_free_8(self.context.as_ptr());
            pcre2_code_free_8(self.code.as_ptr());
        }
    }
}
