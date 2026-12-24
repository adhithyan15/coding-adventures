//! PCRE2, the backtracking engine of the safety comparison (H2). Built only
//! with the `pcre2` feature.
//!
//! Every match runs under PCRE2's own match, depth and heap limits. They do
//! **not** bound a whole search: in an unanchored search the match limit's
//! count restarts from zero at each start position (`pcre2api`, under
//! `pcre2_set_match_limit`). A search of an N-character text can therefore do
//! about N times the limit before it ends. The limits keep one start position
//! from running for ever; they do not make a search quick. JIT is not used: the
//! limits are those of the interpreter.

use std::ffi::{c_int, c_void};
use std::ptr::{null, NonNull};

const UTF: u32 = 0x0008_0000;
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
    Error(i32),
}

/// A compiled pattern with its limits.
pub struct Pcre2 {
    code: NonNull<c_void>,
    data: NonNull<c_void>,
    context: NonNull<c_void>,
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
                UTF,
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

    /// Search `text` from its start.
    pub fn search(&mut self, text: &str) -> Outcome {
        // SAFETY: all three objects are live and the subject outlives the
        // call. `text` is valid UTF-8, which the UTF option requires.
        let code = unsafe {
            pcre2_match_8(
                self.code.as_ptr(),
                text.as_ptr(),
                text.len(),
                0,
                0,
                self.data.as_ptr(),
                self.context.as_ptr(),
            )
        };
        match code {
            c if c >= 0 => Outcome::Match,
            NOMATCH => Outcome::NoMatch,
            MATCHLIMIT | DEPTHLIMIT | HEAPLIMIT => Outcome::Limit,
            other => Outcome::Error(other),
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
