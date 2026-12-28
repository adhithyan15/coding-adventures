//! Fuzzing bound text: whatever bytes arrive, it is either refused or obeys
//! every rule, and nothing panics. Inputs are never printed.

use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use mosaic_kit::{
    name_from_host, name_slot, shown_from_host, Origin, ShownText, SHOWN_TEXT_MAX_CHARS,
};

const ITERATIONS: usize = 20_000;

/// Accepted text is within the cap, visible, free of controls and overrides,
/// and cleaning it again changes nothing.
fn obeys_the_rules(shown: &ShownText) -> bool {
    let text = shown.as_str();
    let again = shown_from_host(name_slot!("content"), text, Origin::Remote);
    !text.trim().is_empty()
        && text.chars().count() <= SHOWN_TEXT_MAX_CHARS
        && !text.chars().any(|c| {
            c.is_control()
                || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200b}')
        })
        && again.is_ok_and(|a| a.as_str() == text)
}

fn holds(input: &[u8]) -> bool {
    let raw = String::from_utf8_lossy(input);
    // A short form, and one repeated past the cap.
    let long = raw.repeat(1 + 2 * SHOWN_TEXT_MAX_CHARS / raw.len().max(1));
    let forms = [raw.as_ref(), long.as_str()];
    forms.iter().all(|raw| {
        let shown = shown_from_host(name_slot!("content"), raw, Origin::User);
        // A name is shown text under a smaller cap: never the other way round.
        let name = name_from_host(name_slot!("label"), raw, Origin::User);
        match shown {
            Ok(shown) => {
                obeys_the_rules(&shown)
                    && name.map_or(true, |n| {
                        n.text().map(|t| t.as_str()) == Some(shown.as_str())
                    })
            }
            Err(_) => name.is_err(),
        }
    })
}

#[test]
fn fuzz_bound_text_is_total_and_obeys_the_rules() {
    let corpus: Vec<Vec<u8>> = [
        "Ready to encode",
        "  a\u{ad} b \n\t c ",
        "Save \u{202e}txt.exe",
        "pay\u{200b}pal",
        "e\u{301}\u{301}\u{301}\u{301}\u{301}\u{301}\u{301}\u{301}\u{301}",
        "\u{5e9}\u{5dc}\u{5d5}\u{5dd}",
        "<script>",
    ]
    .iter()
    .map(|s| s.as_bytes().to_vec())
    .collect();
    let options = FuzzOptions {
        max_iterations: ITERATIONS,
        seed: 0x97b4_1001,
        max_input_len: 2048,
        ..FuzzOptions::default()
    };
    let report = fuzz_target(&corpus, &options, |input, coverage| {
        coverage.record_edge(input.len().min(2000));
        coverage.record_edge(2001 + usize::from(input.first().copied().unwrap_or(0)));
        match std::panic::catch_unwind(|| holds(input)) {
            Ok(true) => FuzzOutcome::Pass,
            Ok(false) => FuzzOutcome::Crash {
                kind: "property".into(),
                frames: vec![],
            },
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec![],
            },
        }
    });
    assert_eq!(report.iterations, ITERATIONS);
    assert!(report.is_clean(), "{} crashes", report.crashes.len());
}
