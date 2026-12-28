//! # Turning host text into a name
//!
//! Strings from a platform, a file or a user are often honest and still
//! refused by the name rule: a soft hyphen as a line-break hint, a trailing
//! newline, two spaces after a full stop. Without one sanctioned way to clean
//! them, every host would write its own looser check. This is that way.
//!
//! ```text
//!   raw ──cap──► strip ──► runs of white space become one space ──► trim
//!        ──► the name rule (mosaic-semantics) ──► Name, or a typed error
//! ```
//!
//! | Removed | Why it is safe to drop |
//! |---|---|
//! | U+00AD soft hyphen | a line-break hint |
//! | U+200B zero-width space | a line-break hint |
//! | U+200E, U+200F (LRM, RLM) | direction hints; dropping them can change how mixed-direction text is ordered on screen |
//! | U+180E Mongolian vowel separator | a format character |
//! | U+E0000 to U+E007F tags | invisible; this turns a subdivision flag into a plain black flag |
//!
//! Nothing else is removed. A bidirectional override, a control that is not
//! white space, or anything else the rule refuses stays refused. In
//! particular ZWNJ and ZWJ are kept: words and emoji are spelt with them.
//!
//! **Removal must not re-attach anything.** A soft hyphen between `a` and a
//! combining acute keeps them apart; taking it out would join them into `á`,
//! a different word. So a removed character followed directly by a combining
//! mark, a variation selector or a joiner refuses the whole string.
//!
//! **Errors.** [`TextError::Forbidden`]'s `at` is a byte offset into the
//! **cleaned** string, not into the input. [`TextError::TooLong`] has two
//! limits: [`HOST_NAME_MAX_BYTES`] for the input, and the name's own
//! `NAME_MAX_BYTES` for what is left after cleaning.
//!
//! **It never invents a name.** If nothing visible is left, the result is
//! [`TextError::Empty`] or [`TextError::Invisible`], never a placeholder.

use mosaic_semantics::{attaches_to_previous, Name, NameSlot, Origin, ShownText, TextError};

/// Longest host string that is looked at, in bytes. Longer input is refused
/// before anything is allocated. It is far above the longest name, so text
/// that is mostly removable padding still gets through.
pub const HOST_NAME_MAX_BYTES: usize = 64 * 1024;

fn is_stripped(c: char) -> bool {
    matches!(
        c,
        '\u{ad}' | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{e0000}'..='\u{e007f}'
    )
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
    slot.name(&clean(raw)?, origin)
}

/// Clean host text and show it: the bound content of a `Text` or `Heading`.
///
/// The same cleaning as [`name_from_host`]; only the cap differs
/// ([`SHOWN_TEXT_MAX_CHARS`](mosaic_semantics::SHOWN_TEXT_MAX_CHARS), counted
/// after cleaning). A line break becomes one space, so what is drawn is one
/// paragraph.
///
/// ```
/// use mosaic_kit::{name_slot, shown_from_host, Origin};
/// let slot = name_slot!("status");
/// let shown = shown_from_host(slot, "Ready\nto encode", Origin::User)?;
/// assert_eq!(shown.as_str(), "Ready to encode");
/// # Ok::<(), mosaic_kit::TextError>(())
/// ```
pub fn shown_from_host(slot: NameSlot, raw: &str, origin: Origin) -> Result<ShownText, TextError> {
    slot.shown(&clean(raw)?, origin)
}

/// The cleaning both share. At most one allocation, of at most
/// [`HOST_NAME_MAX_BYTES`].
fn clean(raw: &str) -> Result<String, TextError> {
    if raw.len() > HOST_NAME_MAX_BYTES {
        return Err(TextError::TooLong {
            limit: HOST_NAME_MAX_BYTES,
        });
    }
    // One pass. A space is written only when a visible character follows, so
    // leading and trailing white space never reaches the output.
    let mut clean = String::with_capacity(raw.len());
    let mut space = false;
    let mut removed = false;
    for c in raw.chars() {
        if is_stripped(c) {
            removed = true;
            continue;
        }
        if std::mem::take(&mut removed) && attaches_to_previous(c) {
            return Err(TextError::Forbidden {
                at: clean.len() + usize::from(space),
            });
        }
        if c.is_whitespace() {
            space = !clean.is_empty();
        } else {
            if space {
                clean.push(' ');
                space = false;
            }
            clean.push(c);
        }
    }
    Ok(clean)
}
