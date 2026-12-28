//! Bound text (UI97 brick 4): cleaned, capped, tagged, and refused cheaply.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosaic_kit::{
    name_from_host, name_slot, shown_from_host, Origin, Provenance, TextError, HOST_NAME_MAX_BYTES,
    SHOWN_TEXT_MAX_CHARS,
};
use mosaic_semantics::SHOWN_TEXT_MAX_BYTES;

coding_adventures_test_bootstrap::install_counting_allocator!();

fn shown(raw: &str) -> Result<String, TextError> {
    shown_from_host(name_slot!("content"), raw, Origin::Remote).map(|s| s.as_str().to_owned())
}

#[test]
fn bound_text_is_cleaned_as_a_name_is() {
    assert_eq!(shown("Ready\nto encode").as_deref(), Ok("Ready to encode"));
    assert_eq!(shown("  pay\u{ad}pal\t ").as_deref(), Ok("paypal"));
    // A zero-width space separates words, so it may not vanish between them.
    assert_eq!(shown("new\u{200b}york").as_deref(), Ok("new york"));
    // A removal that would join two things into a third is refused.
    assert!(matches!(
        shown("\u{1f1fa}\u{ad}\u{1f1f8}"),
        Err(TextError::Forbidden { .. })
    ));
    assert_eq!(
        shown("<script>alert(1)</script>").as_deref(),
        Ok("<script>alert(1)</script>")
    );
    let hebrew = "\u{5e9}\u{5dc}\u{5d5}\u{5dd}";
    assert_eq!(shown(hebrew).as_deref(), Ok(hebrew));
}

#[test]
fn hostile_or_empty_bound_text_is_refused() {
    assert_eq!(shown(""), Err(TextError::Empty));
    assert_eq!(shown(" \n "), Err(TextError::Empty));
    assert!(matches!(
        shown("Save \u{202e}txt.exe"),
        Err(TextError::Forbidden { at: 5 })
    ));
    let stack = format!("e{}", "\u{301}".repeat(9));
    assert!(matches!(shown(&stack), Err(TextError::Forbidden { .. })));
}

#[test]
fn bound_text_keeps_who_wrote_it() {
    for (origin, provenance) in [
        (Origin::User, Provenance::User),
        (Origin::Remote, Provenance::Remote),
    ] {
        let text = shown_from_host(name_slot!("content"), "Ready", origin).unwrap();
        assert_eq!(text.provenance(), provenance);
    }
}

/// The cap is on what is left after cleaning, and is not a name's cap.
#[test]
fn the_cap_is_4096_characters_after_cleaning() {
    let at = "\u{e9}".repeat(SHOWN_TEXT_MAX_CHARS);
    assert_eq!(shown(&at).as_deref(), Ok(at.as_str()));
    assert_eq!(
        shown(&format!("  {at}\u{ad}\n")).as_deref(),
        Ok(at.as_str())
    );
    assert_eq!(
        shown(&format!("{at}x")),
        Err(TextError::TooManyChars {
            limit: SHOWN_TEXT_MAX_CHARS
        })
    );
    assert!(name_from_host(name_slot!("label"), &at, Origin::User).is_err());
}

fn allocated(raw: &str) -> u64 {
    let (_, stats) = measure(|| shown(raw));
    stats
        .expect("the counting allocator is installed")
        .bytes_allocated
}

/// The fault plan's allocation cap. Past the input cap nothing is allocated;
/// below it, ingest takes one buffer of at most `SHOWN_TEXT_MAX_BYTES` however
/// long the input, and an accepted text adds two copies of what was kept.
#[test]
fn what_bound_text_allocates_is_capped() {
    assert_eq!(allocated(&"x".repeat(HOST_NAME_MAX_BYTES + 1)), 0);
    assert_eq!(allocated(&"x".repeat(32 * HOST_NAME_MAX_BYTES)), 0);
    let widest = "x".repeat(HOST_NAME_MAX_BYTES);
    assert!(allocated(&widest) <= SHOWN_TEXT_MAX_BYTES as u64);
    let accepted = "x".repeat(SHOWN_TEXT_MAX_CHARS);
    let most = SHOWN_TEXT_MAX_BYTES + 2 * SHOWN_TEXT_MAX_CHARS;
    assert!(allocated(&accepted) <= most as u64);
}
