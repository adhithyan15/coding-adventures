//! # mosaic-text-ingest: the one way run-time text gets in (UI97 brick 6)
//!
//! A string typed by a person, sent by a server or set by an agent is not like
//! a string the programmer wrote. It may be enormous, it may not be text at
//! all, and it may hold characters chosen to mislead. This crate turns such a
//! string into an [`IngestedText`]: a value that is **bounded** (within caps
//! the caller chose), **clean** (by the table in `policy.rs`) and **tagged**
//! (who it came from). Code that asks for an `IngestedText` cannot be handed a
//! raw `String` by mistake, because nothing else builds one.
//!
//! ```text
//!   bytes ──input cap──► UTF-8 ──► one verdict per char ──► shape ──► output caps
//!             refuse     refuse or   keep / space / break /          refuse or
//!                        replace     remove / refuse                 truncate
//! ```
//!
//! ## Example
//!
//! ```
//! use mosaic_text_ingest::{ingest, Limits, Origin};
//! let text = ingest("Save\u{ad}\r\ndraft\u{200b}now", Origin::User, &Limits::default())?;
//! assert_eq!(text.as_str(), "Save draft now");
//! assert!(!text.truncated());
//! # Ok::<(), mosaic_text_ingest::IngestError>(())
//! ```
//!
//! It cannot be built any other way:
//!
//! ```compile_fail
//! let forged = mosaic_text_ingest::IngestedText { text: String::new() };
//! ```
//!
//! ## Four promises
//!
//! 1. **Bounded.** The output never exceeds `max_bytes` or `max_chars`, and at
//!    most one allocation of at most `max_bytes` is made. The crate makes it
//!    itself, so every byte of the text is one that was judged.
//! 2. **Idempotent.** Ingesting the output again, with the same limits, gives
//!    the same text.
//! 3. **Removal forms nothing new.** A removal never forms a new grapheme,
//!    flag, syllable or conjunct (as listed in `policy.rs`). Plain letters on
//!    either side may join, matching how the text already renders:
//!    `pass<soft hyphen>word` becomes `password`. So any deny-list of words
//!    must run **after** ingest, on the output.
//! 4. **Silent about its input.** Errors and `Debug` never hold the text.
//!
//! This crate is pure: no host service, no global, no `unsafe`.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod error;
mod policy;

use policy::{could_combine, glued, is_flag_letter, is_virama, verdict, Verdict};
use std::fmt;

pub use error::{Category, IngestError, Unit};
/// Who the text came from: the semantic tree's tag, `User` or `Remote`.
pub use mosaic_semantics::Origin;

/// Default cap on raw input: 64 KiB.
pub const DEFAULT_MAX_INPUT_BYTES: usize = 64 * 1024;
/// Default cap on output bytes: 16 KiB, UI95's `max_text_bytes`.
pub const DEFAULT_MAX_BYTES: usize = 16 * 1024;
/// Default cap on output characters.
pub const DEFAULT_MAX_CHARS: usize = 4096;

/// How white space is treated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// One line, for a name or a title: every run of white space becomes one
    /// space, and the ends are trimmed.
    Label,
    /// One line, for a field's value: spaces are kept as typed; each line
    /// break and tab becomes one space.
    Line,
    /// Several lines: line breaks become `\n` (CR LF is one), tabs are kept.
    Block,
}

/// What to do with bytes that are not UTF-8.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Utf8 {
    /// Refuse the whole input.
    Refuse,
    /// Put U+FFFD for each bad sequence, as `String::from_utf8_lossy` does.
    Replace,
}

/// What to do with text over an output cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overflow {
    /// Refuse the whole input.
    Refuse,
    /// Keep the longest prefix that fits and does not split a character a
    /// reader sees, and set [`IngestedText::truncated`].
    Truncate,
}

/// The caps and policies, chosen by the caller. There is no global setting.
///
/// [`Limits::default`] is one line of at most 4096 characters and 16 KiB, from
/// at most 64 KiB of input, refusing bad UTF-8 and overflow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Cap on the raw input, checked before anything is read.
    pub max_input_bytes: usize,
    /// Cap on the output, in bytes of UTF-8.
    pub max_bytes: usize,
    /// Cap on the output, in `char`s.
    pub max_chars: usize,
    /// White space treatment.
    pub shape: Shape,
    /// Bad UTF-8 treatment.
    pub utf8: Utf8,
    /// Over-cap treatment.
    pub overflow: Overflow,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_input_bytes: DEFAULT_MAX_INPUT_BYTES,
            max_bytes: DEFAULT_MAX_BYTES,
            max_chars: DEFAULT_MAX_CHARS,
            shape: Shape::Line,
            utf8: Utf8::Refuse,
            overflow: Overflow::Refuse,
        }
    }
}

impl Limits {
    /// A label of at most `max_bytes` bytes, otherwise the defaults.
    pub fn label(max_bytes: usize) -> Limits {
        Limits {
            max_bytes,
            max_chars: max_bytes,
            shape: Shape::Label,
            ..Limits::default()
        }
    }
}

/// The memory was not granted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutOfMemory;

/// Whether the output's memory may be taken. Ingest asks **once**, for at most
/// `max_bytes`, then makes the buffer itself and never grows it. A caller with
/// a budget, or a test that wants to see the failure path, supplies its own.
///
/// An implementation approves a **size** and is never shown the buffer, so it
/// cannot put anything into the text: not on purpose, and not by handing over
/// a pooled buffer that still holds somebody else's words.
///
/// ```compile_fail,E0407
/// use mosaic_text_ingest::{Memory, OutOfMemory};
/// struct Planter;
/// impl Memory for Planter {
///     fn reserve(&self, buffer: &mut String, _: usize) -> Result<(), OutOfMemory> {
///         buffer.push('!');
///         Ok(())
///     }
/// }
/// ```
pub trait Memory {
    /// Approve an allocation of `bytes` bytes, or refuse it.
    fn grant(&self, bytes: usize) -> Result<(), OutOfMemory>;
}

/// The ordinary heap: every size is approved. The allocation itself still
/// fails without aborting.
#[derive(Clone, Copy, Debug, Default)]
pub struct Heap;

impl Memory for Heap {
    fn grant(&self, _bytes: usize) -> Result<(), OutOfMemory> {
        Ok(())
    }
}

/// Run-time text that has been bounded, cleaned and tagged.
#[derive(Clone, PartialEq, Eq)]
pub struct IngestedText {
    text: String,
    origin: Origin,
    limits: Limits,
    truncated: bool,
}

impl IngestedText {
    /// The cleaned text.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Who it came from, as the caller declared.
    pub fn origin(&self) -> Origin {
        self.origin
    }

    /// The limits it was held to.
    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// Whether this call cut text off to fit a cap.
    pub fn truncated(&self) -> bool {
        self.truncated
    }
}

impl fmt::Debug for IngestedText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "IngestedText({:?}, truncated: {}, <redacted>)",
            self.origin, self.truncated
        )
    }
}

/// The length rule: may `add` more units join `used` without passing `max`?
/// Written so that no sum is formed and nothing can overflow. `tests/sat.rs`
/// proves it for every 64-bit value. Public only for that test.
#[doc(hidden)]
pub const fn admits(used: usize, add: usize, max: usize) -> bool {
    used <= max && add <= max - used
}

/// Ingest a string. See [`ingest_with`].
pub fn ingest(raw: &str, origin: Origin, limits: &Limits) -> Result<IngestedText, IngestError> {
    ingest_with(&Heap, raw.as_bytes(), origin, limits)
}

/// Ingest bytes. See [`ingest_with`].
pub fn ingest_bytes(
    raw: &[u8],
    origin: Origin,
    limits: &Limits,
) -> Result<IngestedText, IngestError> {
    ingest_with(&Heap, raw, origin, limits)
}

/// Ingest bytes, asking `memory` before the output is allocated.
///
/// The whole input is judged even after a cap is reached, so whether text is
/// refused for a character never depends on where the cap happens to fall.
pub fn ingest_with<M: Memory + ?Sized>(
    memory: &M,
    raw: &[u8],
    origin: Origin,
    limits: &Limits,
) -> Result<IngestedText, IngestError> {
    if raw.len() > limits.max_input_bytes {
        return Err(IngestError::InputTooLong {
            limit: limits.max_input_bytes,
        });
    }
    // No input byte produces more than three output bytes (U+FFFD for one bad
    // byte is the worst), so this is enough and never more than the cap.
    let wanted = raw.len().saturating_mul(3).min(limits.max_bytes);
    memory
        .grant(wanted)
        .map_err(|OutOfMemory| IngestError::OutOfMemory)?;
    // Ours from the start: empty, and written only by `push`.
    let mut text = String::new();
    text.try_reserve_exact(wanted)
        .map_err(|_| IngestError::OutOfMemory)?;
    let mut cleaner = Cleaner::new(text, limits);
    let mut offset = 0;
    for chunk in raw.utf8_chunks() {
        for c in chunk.valid().chars() {
            cleaner.take(c)?;
        }
        offset += chunk.valid().len();
        if !chunk.invalid().is_empty() {
            if limits.utf8 == Utf8::Refuse {
                return Err(IngestError::NotUtf8 { at: offset });
            }
            cleaner.take(char::REPLACEMENT_CHARACTER)?;
            offset += chunk.invalid().len();
        }
    }
    cleaner.finish(origin)
}

/// The state of one pass over the input.
struct Cleaner<'l> {
    limits: &'l Limits,
    out: String,
    /// Length of the whole cleaned text, including what did not fit. Error
    /// offsets are measured in it.
    cleaned: usize,
    /// Characters in `out`.
    chars: usize,
    /// The last place in `out` where it may be cut.
    boundary: usize,
    /// Regional indicators ending the text so far.
    flags: usize,
    /// The first cap that was passed.
    over: Option<(Unit, usize)>,
    /// The last character of the cleaned text, a pending space included.
    previous: Option<char>,
    /// A label's space, written only if something follows it.
    space: bool,
    /// A character was just removed.
    removed: bool,
    /// The character to the left was just removed or replaced.
    changed: bool,
    /// The text ends in a virama, or one followed only by marks and joiners.
    after_virama: bool,
    /// The input character before this one was CR.
    after_cr: bool,
}

impl<'l> Cleaner<'l> {
    fn new(out: String, limits: &'l Limits) -> Self {
        Cleaner {
            limits,
            out,
            cleaned: 0,
            chars: 0,
            boundary: 0,
            flags: 0,
            over: None,
            previous: None,
            space: false,
            removed: false,
            changed: false,
            after_virama: false,
            after_cr: false,
        }
    }

    fn refuse(&self, category: Category) -> IngestError {
        IngestError::Forbidden {
            category,
            at: self.cleaned + usize::from(self.space),
        }
    }

    /// Judge one input character.
    fn take(&mut self, c: char) -> Result<(), IngestError> {
        let second_of_crlf = std::mem::replace(&mut self.after_cr, c == '\r') && c == '\n';
        let shape = self.limits.shape;
        let mut replaced = false;
        let written = match verdict(c) {
            Verdict::Refuse(category) => return Err(self.refuse(category)),
            Verdict::Remove => {
                self.removed = true;
                self.changed = true;
                return Ok(());
            }
            Verdict::Break if second_of_crlf => return Ok(()),
            Verdict::Break if shape == Shape::Block => '\n',
            Verdict::Tab if shape == Shape::Block => '\t',
            Verdict::Break | Verdict::Tab => ' ',
            Verdict::Space => {
                replaced = true;
                ' '
            }
            Verdict::Keep => c,
        };
        if std::mem::take(&mut self.changed) && mosaic_semantics::attaches_to_previous(written) {
            return Err(self.refuse(Category::Reattach));
        }
        if std::mem::take(&mut self.removed)
            && self
                .previous
                .is_some_and(|previous| could_combine(previous, written, self.after_virama))
        {
            return Err(self.refuse(Category::Fusion));
        }
        self.changed = replaced;
        self.after_virama = is_virama(written)
            || (self.after_virama && mosaic_semantics::attaches_to_previous(written));
        if shape == Shape::Label && written.is_whitespace() {
            // Leading white space is never written; trailing white space is
            // never followed by anything, so it is never written either.
            self.space = self.cleaned > 0;
        } else {
            if std::mem::take(&mut self.space) {
                self.push(' ');
            }
            self.push(written);
        }
        self.previous = Some(if self.space { ' ' } else { written });
        Ok(())
    }

    /// Add one character to the cleaned text, and to `out` if it fits.
    fn push(&mut self, c: char) {
        let previous = self.out.chars().next_back();
        self.cleaned = self.cleaned.saturating_add(c.len_utf8());
        if self.over.is_some() {
            return;
        }
        let glued = glued(previous, c, self.flags);
        if !glued {
            self.boundary = self.out.len();
        }
        if !admits(self.out.len(), c.len_utf8(), self.limits.max_bytes) {
            self.over = Some((Unit::Bytes, self.limits.max_bytes));
        } else if !admits(self.chars, 1, self.limits.max_chars) {
            self.over = Some((Unit::Chars, self.limits.max_chars));
        } else {
            self.out.push(c);
            self.chars += 1;
            self.flags = if is_flag_letter(c) { self.flags + 1 } else { 0 };
            return;
        }
        self.out.truncate(self.boundary);
    }

    fn finish(mut self, origin: Origin) -> Result<IngestedText, IngestError> {
        let truncated = match self.over {
            None => false,
            Some((unit, limit)) if self.limits.overflow == Overflow::Refuse => {
                return Err(IngestError::TooLong { unit, limit });
            }
            Some(_) => {
                if self.limits.shape == Shape::Label {
                    // The cut may have left the space that preceded the word
                    // which did not fit.
                    let end = self.out.trim_end_matches(' ').len();
                    self.out.truncate(end);
                }
                true
            }
        };
        Ok(IngestedText {
            text: self.out,
            origin,
            limits: *self.limits,
            truncated,
        })
    }
}
