//! The named reference workaround `giftext-empty-comment` (IC19 4.3).
//!
//! A comment extension may hold no data at all:
//!
//! ```text
//!   21  FE  00
//!   │   │   └── block terminator, with no sub-block before it
//!   │   └────── comment label
//!   └────────── extension introducer
//! ```
//!
//! netpbm, Wuffs (the GIF decoder in Chromium) and our decoders read past it.
//! `giftext` 5.2.2 does not: `DGifGetExtension` consumes the `00` and returns
//! no data, and `giftext.c` then calls `DGifGetExtensionNext` anyway, which
//! takes the next byte of the file as a sub-block length. It loses its place
//! and calls a good file damaged.
//!
//! So `giftext`, and only `giftext`, is given the file without these three
//! bytes. A comment never changes the picture, and everything else (the other
//! reference programs and the decoder under test) still gets the original, so
//! the pixels are compared as strictly as before.
//!
//! The blocks are walked, not searched: `21 FE 00` inside image data is left
//! alone. Where the walk cannot follow the file, the rest is kept as it is, so
//! damage is never repaired.

use std::borrow::Cow;

/// The position after the sub-block chain starting at `at`, if it is whole.
fn past_sub_blocks(bytes: &[u8], mut at: usize) -> Option<usize> {
    loop {
        let length = usize::from(*bytes.get(at)?);
        at = at.checked_add(1)?;
        if length == 0 {
            return Some(at);
        }
        at = at.checked_add(length)?;
    }
}

/// Bytes of the colour table announced by the packed field `flags`.
fn table_bytes(flags: u8) -> usize {
    if flags & 0x80 == 0 {
        0
    } else {
        3usize << (usize::from(flags & 7).saturating_add(1))
    }
}

/// The ranges of every empty comment extension, in file order.
fn empty_comments(bytes: &[u8]) -> Option<Vec<usize>> {
    let mut found = Vec::new();
    let mut at = 13usize.checked_add(table_bytes(*bytes.get(10)?))?;
    loop {
        let next = match bytes.get(at) {
            Some(0x21) => {
                let start = at.checked_add(2)?;
                if bytes.get(at.checked_add(1)?) == Some(&0xFE) && bytes.get(start) == Some(&0) {
                    found.push(at);
                }
                past_sub_blocks(bytes, start)
            }
            Some(0x2C) => {
                let flags = bytes.get(at.checked_add(9)?);
                // Descriptor, local table, minimum code size, data.
                flags.and_then(|&flags| {
                    let data = at.checked_add(11)?.checked_add(table_bytes(flags))?;
                    past_sub_blocks(bytes, data)
                })
            }
            _ => None,
        };
        match next {
            Some(next) => at = next,
            None => return Some(found),
        }
    }
}

/// `bytes` without its empty comment extensions; borrowed if it has none.
pub fn without_empty_comments(bytes: &[u8]) -> Cow<'_, [u8]> {
    let found = empty_comments(bytes).unwrap_or_default();
    if found.is_empty() {
        return Cow::Borrowed(bytes);
    }
    let mut out = Vec::with_capacity(bytes.len());
    let mut kept_from = 0usize;
    for at in found {
        out.extend_from_slice(bytes.get(kept_from..at).unwrap_or_default());
        kept_from = at.saturating_add(3);
    }
    out.extend_from_slice(bytes.get(kept_from..).unwrap_or_default());
    Cow::Owned(out)
}
