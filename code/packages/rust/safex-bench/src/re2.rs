//! RE2 through the shim in `re2_shim.cc`. Built only with the `re2` feature.

use crate::engines::{shim_answer, Engine, Latch, Span};
use std::ffi::{c_char, c_int, c_void};
use std::ptr::NonNull;

extern "C" {
    fn safex_re2_new(pattern: *const c_char, len: usize, out: *mut *mut c_void) -> c_int;
    fn safex_re2_delete(re: *mut c_void);
    fn safex_re2_is_match(re: *mut c_void, text: *const c_char, len: usize) -> c_int;
    fn safex_re2_find(
        re: *mut c_void,
        text: *const c_char,
        len: usize,
        from: usize,
        start: *mut usize,
        end: *mut usize,
    ) -> c_int;
}

/// One compiled RE2 pattern, freed on drop.
///
/// After a failed call it is never touched again: every later call fails, and
/// it is leaked instead of freed (see `re2_shim.cc`).
pub struct Re2 {
    re: NonNull<c_void>,
    failed: Latch,
}

impl Re2 {
    /// `Ok(None)` if RE2 rejects the pattern.
    ///
    /// # Errors
    ///
    /// If the engine itself failed.
    pub fn new(pattern: &str) -> Result<Option<Self>, String> {
        let mut re = std::ptr::null_mut();
        // SAFETY: the pointer and length describe `pattern`, which outlives
        // the call; RE2 copies what it keeps; `re` is valid for a write.
        let code = unsafe { safex_re2_new(pattern.as_ptr().cast(), pattern.len(), &mut re) };
        if !shim_answer("RE2", code)? {
            return Ok(None);
        }
        NonNull::new(re)
            .map(|re| {
                Some(Self {
                    re,
                    failed: Latch::default(),
                })
            })
            .ok_or_else(|| "RE2 compiled nothing".to_owned())
    }

    fn find_from(&mut self, text: &str, from: usize) -> Result<Option<Span>, String> {
        self.failed.check("RE2")?;
        let (mut start, mut end) = (0, 0);
        // SAFETY: `re` is live, the text outlives the call, `from` is at most
        // its length, and `start` and `end` are valid for writes.
        let code = unsafe {
            safex_re2_find(
                self.re.as_ptr(),
                text.as_ptr().cast(),
                text.len(),
                from,
                &mut start,
                &mut end,
            )
        };
        Ok(self.failed.answer("RE2", code)?.then_some((start, end)))
    }
}

impl Drop for Re2 {
    fn drop(&mut self) {
        if self.failed.check("RE2").is_ok() {
            // SAFETY: made by `safex_re2_new` and freed only here.
            unsafe { safex_re2_delete(self.re.as_ptr()) }
        }
    }
}

impl Engine for Re2 {
    fn name(&self) -> &'static str {
        "re2"
    }

    fn is_match(&mut self, text: &str) -> Result<bool, String> {
        self.failed.check("RE2")?;
        // SAFETY: as in `find_from`.
        let code =
            unsafe { safex_re2_is_match(self.re.as_ptr(), text.as_ptr().cast(), text.len()) };
        self.failed.answer("RE2", code)
    }

    fn find(&mut self, text: &str) -> Result<Option<Span>, String> {
        self.find_from(text, 0)
    }

    /// Iteration follows the rule Rust `regex` and SafeX use: after an empty
    /// match the search moves on one character, and an empty match where the
    /// last match ended is skipped.
    fn find_all(&mut self, text: &str) -> Result<Vec<Span>, String> {
        let mut out = Vec::new();
        let mut from = 0;
        let mut last_end = None;
        while from <= text.len() {
            let Some((start, end)) = self.find_from(text, from)? else {
                break;
            };
            let empty = start == end;
            if !(empty && last_end == Some(end)) {
                out.push((start, end));
                last_end = Some(end);
            }
            from = if empty {
                end + text[end..].chars().next().map_or(1, char::len_utf8)
            } else {
                end
            };
        }
        Ok(out)
    }
}
