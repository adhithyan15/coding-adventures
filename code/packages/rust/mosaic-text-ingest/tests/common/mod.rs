//! Shared by the property, fuzz and exhaustive tests: the four promises.

// Each test binary uses the part it needs.
#![allow(dead_code)]

use mosaic_text_ingest::{ingest, ingest_bytes, Limits, Origin, Overflow, Shape};

/// Panics, without printing the input, if any promise is broken for it.
pub fn promises_hold(raw: &[u8], limits: &Limits) {
    let Ok(out) = ingest_bytes(raw, Origin::Remote, limits) else {
        return;
    };
    // Bounded.
    assert!(out.as_str().len() <= limits.max_bytes, "byte cap");
    assert!(out.as_str().chars().count() <= limits.max_chars, "char cap");
    assert!(!out.truncated() || limits.overflow == Overflow::Truncate);
    // Idempotent: the same text, nothing left to cut.
    let again = Limits {
        max_input_bytes: limits.max_input_bytes.max(limits.max_bytes),
        ..*limits
    };
    let twice = ingest(out.as_str(), Origin::Remote, &again).expect("output is accepted");
    assert!(twice.as_str() == out.as_str(), "not idempotent");
    assert!(!twice.truncated());
    // Only the breaks and tabs a block keeps are controls.
    assert!(out
        .as_str()
        .chars()
        .all(|c| !c.is_control() || (limits.shape == Shape::Block && matches!(c, '\n' | '\t'))));
    // A truncated text is the start of the whole one.
    if out.truncated() {
        let whole = Limits {
            max_bytes: usize::MAX,
            max_chars: usize::MAX,
            ..*limits
        };
        let whole = ingest_bytes(raw, Origin::Remote, &whole).expect("caps only cut");
        assert!(whole.as_str().starts_with(out.as_str()), "not a prefix");
    }
}

/// Every shape and overflow policy at the given caps.
pub fn policies(max_bytes: usize, max_chars: usize) -> impl Iterator<Item = Limits> {
    [Shape::Label, Shape::Line, Shape::Block]
        .into_iter()
        .flat_map(move |shape| {
            [Overflow::Refuse, Overflow::Truncate].map(|overflow| Limits {
                max_bytes,
                max_chars,
                shape,
                overflow,
                ..Limits::default()
            })
        })
}

/// The characters that matter, one per behaviour.
pub const PIECES: &[&str] = &[
    "a",
    "é",
    "保",
    " ",
    "\t",
    "\r",
    "\n",
    "\u{a0}",
    "\u{ad}",
    "\u{200b}",
    "\u{200c}",
    "\u{200d}",
    "\u{202e}",
    "\u{301}",
    "\u{1f3fd}",
    "\u{1f1fa}",
    "\u{1100}",
    "\u{1161}",
    "\0",
];
