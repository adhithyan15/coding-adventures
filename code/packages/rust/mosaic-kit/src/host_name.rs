//! # Turning host text into a name
//!
//! Strings from a platform, a file or a user are often honest and still
//! refused by the name rule: a soft hyphen as a line-break hint, a trailing
//! newline, two spaces after a full stop. Without one sanctioned way to clean
//! them, every host would write its own looser check. This is that way.
//!
//! The cleaning is `mosaic-text-ingest`'s, in its label shape; the name rule
//! is `mosaic-semantics`'s. This file only joins the two.
//!
//! ```text
//!   raw ──ingest: cap, clean, one line, trim──► the name rule ──► Name,
//!                                                          or a typed error
//! ```
//!
//! | Character | What happens |
//! |---|---|
//! | U+00AD soft hyphen, U+180E | removed |
//! | U+200E, U+200F (LRM, RLM) | removed; this can change how mixed-direction text is ordered on screen |
//! | U+E0000 to U+E007F tags | removed; this turns a subdivision flag into a plain black flag |
//! | U+200B zero-width space | becomes a space, because it separates words |
//! | runs of white space | one space; none at either end |
//!
//! Nothing else is changed. A bidirectional override, a control that is not
//! white space, or anything else the rule refuses stays refused. In
//! particular ZWNJ and ZWJ are kept: words and emoji are spelt with them.
//!
//! **Removal forms nothing new.** The whole string is refused when a removed
//! character is followed directly by a combining mark, a variation selector or
//! a joiner, or when taking it out would form a flag, a skin-toned or joined
//! emoji, a Korean syllable or a conjunct. Plain letters of any script on
//! either side may join, matching how the text already renders, so any
//! deny-list of names must run **after** this function, on the name.
//!
//! **Errors.** [`TextError::Forbidden`]'s `at` is a byte offset into the
//! **cleaned** string, not into the input. [`TextError::TooLong`] has two
//! limits: [`HOST_NAME_MAX_BYTES`] for the input, and the name's own
//! `NAME_MAX_BYTES` for what is left after cleaning.
//!
//! **A limit of 0 means out of memory**, until [`TextError`] has a variant for
//! it. It is not a length problem: do not retry with shorter or cut text.
//!
//! **It never invents a name.** If nothing visible is left, the result is
//! [`TextError::Empty`] or [`TextError::Invisible`], never a placeholder.

use mosaic_semantics::{Name, NameSlot, Origin, TextError, NAME_MAX_BYTES};
use mosaic_text_ingest::{ingest, IngestError, Limits};

/// Longest host string that is looked at, in bytes. Longer input is refused
/// before anything is allocated. It is far above the longest name, so text
/// that is mostly removable padding still gets through.
pub const HOST_NAME_MAX_BYTES: usize = 64 * 1024;

/// The ingest error, said in the name rule's words.
///
/// Out of memory has no variant in [`TextError`] yet, so it fails closed as
/// `TooLong { limit: 0 }`. A caller must not answer that by truncating and
/// trying again.
fn name_error(error: IngestError) -> TextError {
    match error {
        IngestError::InputTooLong { limit } | IngestError::TooLong { limit, .. } => {
            TextError::TooLong { limit }
        }
        IngestError::Forbidden { at, .. } => TextError::Forbidden { at },
        // A `&str` is UTF-8 already; kept total rather than unreachable.
        IngestError::NotUtf8 { at } => TextError::Forbidden { at },
        IngestError::OutOfMemory => TextError::TooLong { limit: 0 },
    }
}

/// Clean host text and name a slot with it. See the module documentation.
///
/// ```
/// use mosaic_kit::{name_from_host, name_slot, Origin, TextError};
/// let slot = name_slot!("label");
/// let name = name_from_host(slot, "  Save\u{ad}\n  draft ", Origin::User)?;
/// assert_eq!(name.text().map(|t| t.as_str()), Some("Save draft"));
/// assert_eq!(
///     name_from_host(slot, "\u{200b}  ", Origin::User),
///     Err(TextError::Empty)
/// );
/// # Ok::<(), TextError>(())
/// ```
pub fn name_from_host(slot: NameSlot, raw: &str, origin: Origin) -> Result<Name, TextError> {
    let limits = Limits {
        max_input_bytes: HOST_NAME_MAX_BYTES,
        ..Limits::label(NAME_MAX_BYTES)
    };
    let text = ingest(raw, origin, &limits).map_err(name_error)?;
    slot.name(text.as_str(), text.origin())
}
