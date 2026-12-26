//! Regressions for issue #22774: a serial number must not reach formatted
//! output. Every serial here is synthetic.

use usb_wire::id::MAX_INPUT_BYTES;
use usb_wire::*;

const FAKE: &str = "ZQ9FAKE01";

#[test]
fn a_nul_padded_serial_key_is_still_redacted() {
    for text in [
        format!("MFG:x;\0SN:{FAKE};"),
        format!("MFG:x;SN\0\0:{FAKE};"),
        format!("MFG:x;\0\0 s\0n \0:{FAKE};"),
        format!("MFG:x;\u{feff}Serial_Number:{FAKE};"),
    ] {
        let shown = format!("{:?}", parse_device_id_text(text.as_bytes(), false));
        assert!(!shown.contains(FAKE), "{shown}");
    }
}

#[test]
fn a_serial_repeated_in_another_field_is_redacted() {
    let text = format!("MFG:x;MDL:Box {};SN:{FAKE};", FAKE.to_lowercase());
    let shown = format!("{:?}", parse_device_id_text(text.as_bytes(), false));
    assert!(!shown.to_uppercase().contains(FAKE), "{shown}");
}

#[test]
fn a_string_descriptor_never_prints_its_text() {
    let units: Vec<u8> = FAKE.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let descriptor = [&[2 + units.len() as u8, 3][..], &units].concat();
    let shown = format!("{:?}", parse_string(&descriptor));
    assert!(!shown.contains(FAKE), "{shown}");
}

/// `response` with a length that announces only `text_len` bytes of text.
fn announcing(text_len: usize, text: &str) -> Vec<u8> {
    let declared = u16::try_from(text_len + 2).unwrap();
    [&declared.to_be_bytes()[..], text.as_bytes()].concat()
}

/// A length that is too short must not leave the whole serial in an earlier
/// field with only its first letters known to be one.
#[test]
fn a_short_announced_length_does_not_expose_the_serial() {
    let text = format!("MDL:Box {FAKE};SN:{FAKE};");
    let cut_inside_the_serial = text.find("SN:").unwrap() + 5;
    for len in cut_inside_the_serial..=text.len() {
        let shown = format!("{:?}", parse_device_id_response(&announcing(len, &text)));
        assert!(!shown.contains(FAKE), "{len}: {shown}");
    }
}

/// Unframed text has no length field to bound it, so the parser does.
#[test]
fn oversized_text_is_refused_and_hides_everything() {
    let text = vec![b';'; MAX_INPUT_BYTES + 1];
    assert_eq!(parse_device_id_text(&text, false), Err(IdError::TooLong));
    assert!(parse_device_id_text(&text[1..], false).is_ok());
    assert!(Serials::from_id_text(&text, false).hides("anything"));
    assert!(!Serials::from_id_text(&text[1..], false).hides("anything"));
    // A response may arrive in a buffer far longer than it announces.
    let mut response = announcing(4, "A:b;");
    response.resize(MAX_INPUT_BYTES + 3, 0);
    let id = parse_device_id_response(&response).unwrap();
    assert!(format!("{id:?}").contains("redacted"));
}

/// Merging many devices' serials stays bounded, and fails closed when full.
#[test]
fn remembered_serials_are_bounded() {
    let mut all = Serials::default();
    for n in 0..32 {
        all.merge(Serials::of(&format!("FAKE{n:04}")));
    }
    all.merge(Serials::of("FAKE0000"));
    assert!(!all.hides("unrelated"));
    all.merge(Serials::of("FAKE9999"));
    assert!(all.hides("unrelated"));
}

/// Is at least the first four characters of the serial in this output?
fn shows_part(output: &str) -> bool {
    output.to_uppercase().contains(&FAKE[..4])
}

/// The announced length ends inside a copy that follows the serial's own
/// field: the cut copy is not the serial, but it is most of it.
#[test]
fn a_length_that_cuts_a_copy_does_not_show_part_of_the_serial() {
    let text = format!("SN:{FAKE};MDL:Box {FAKE};");
    for len in 0..=text.len() {
        let shown = format!("{:?}", parse_device_id_response(&announcing(len, &text)));
        assert!(!shows_part(&shown), "{len}: {shown}");
    }
}

/// The 1,024-byte limit, and a transport that delivers less than announced,
/// cut a copy the same way.
#[test]
fn a_cut_by_a_limit_or_a_transport_does_not_show_part_of_the_serial() {
    for keep in 1..=FAKE.len() {
        let mut text = format!("SN:{FAKE};MDL:");
        text.push_str(&".".repeat(1024 - text.len() - keep));
        text.push_str(FAKE);
        let shown = format!("{:?}", parse_device_id_text(text.as_bytes(), false));
        assert!(!shows_part(&shown), "limit {keep}: {shown}");

        let cut = format!("SN:{FAKE};MDL:{}", &FAKE[..keep]);
        let shown = format!("{:?}", parse_device_id_text(cut.as_bytes(), true));
        assert!(!shows_part(&shown), "transport {keep}: {shown}");
    }
}

/// A copy cut short is hidden even when it is not the last pair.
#[test]
fn four_characters_of_a_serial_are_hidden_anywhere() {
    let text = format!("MDL:Box {};CMD:x;SN:{FAKE};", &FAKE[..5]);
    let shown = format!("{:?}", parse_device_id_text(text.as_bytes(), false));
    assert!(!shows_part(&shown), "{shown}");
}

/// The per-unit identifier of a BOS container ID capability, and the bytes of
/// a record this crate does not know, are lengths in `Debug`.
#[test]
fn identifiers_in_descriptor_bytes_are_not_printed() {
    let mut bos = vec![5, 15, 25, 0, 1, 20, 16, 4, 0];
    bos.extend([0xC1; 16]);
    let shown = format!("{:?}", usb_wire::descriptors::BOS.parse(&bos));
    assert!(
        shown.contains("bytes]") && !shown.contains("193, 193"),
        "{shown}"
    );

    let config = [
        9, 2, 17, 0, 0, 1, 0, 0x80, 1, 8, 0x24, 193, 193, 193, 193, 193, 193,
    ];
    for shown in [
        format!("{:?}", parse_configuration(&config)),
        format!("{:?}", parse_configuration_tolerant(&config)),
        format!("{:?}", usb_wire::descriptors::CONFIGURATION.parse(&config)),
    ] {
        assert!(
            shown.contains("bytes]") && !shown.contains("193, 193"),
            "{shown}"
        );
    }
}

// ── Property and fuzz: no output of this crate contains the serial ──────────

#[path = "support/serial_cases.rs"]
mod serial_cases;

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use coding_adventures_test_bootstrap::pbt::{check_property, PbtOptions};
use coding_adventures_test_bootstrap::prng::SplitMix64;
use coding_adventures_test_bootstrap::verdict::Verdict;
use serial_cases::{case, leaks, Case};

fn holds(render: fn(&Case) -> String) -> Verdict {
    let options = PbtOptions {
        num_tests: 3_000,
        max_retries: 10,
        max_shrink_steps: 0,
        is_ci: true,
    };
    check_property(
        0x22774,
        &options,
        |rng: &mut SplitMix64| {
            Ok::<Vec<u8>, String>((0..96).map(|_| rng.next_u64() as u8).collect())
        },
        move |bytes| {
            let case = case(bytes, TRUNCATES);
            !leaks(&render(&case), &case.serial[..4])
        },
        |v, _| (v, 0),
    )
}

/// USB00 UC-P6 and USB03 PC-P6. The mutant prints the text as received.
#[test]
fn no_output_contains_a_generated_serial() {
    assert_eq!(holds(render), Verdict::Pass);
    // Negative control: printing the text as received is caught.
    assert_ne!(
        holds(|case| String::from_utf8_lossy(&case.id).into_owned()),
        Verdict::Pass
    );
}

#[test]
fn fuzz_no_output_contains_the_serial() {
    let options = FuzzOptions {
        max_iterations: if cfg!(debug_assertions) {
            5_000
        } else {
            50_000
        },
        seed: 0x22774,
        max_input_len: 160,
        base_energy: 16,
    };
    let corpus = [vec![0; 96], (0..96).collect(), vec![255; 96]];
    let report = fuzz_target(&corpus, &options, |input, coverage| {
        coverage.record_edge(input.len() % 512);
        let clean = catch_unwind(AssertUnwindSafe(|| {
            let case = case(input, TRUNCATES);
            !leaks(&render(&case), &case.serial[..4])
        }));
        match clean {
            Ok(true) => FuzzOutcome::Pass,
            _ => FuzzOutcome::Crash {
                kind: "serial-leak-or-panic".into(),
                frames: vec!["render".into()],
            },
        }
    });
    assert!(
        report.iterations > 0 && report.is_clean(),
        "{:?}",
        report.crashes.first().map(|c| &c.minimal_input)
    );
}

const TRUNCATES: bool = true;

/// Every formatted output of this crate that can come from these bytes.
fn render(case: &Case) -> String {
    let text = parse_device_id_text(&case.id, case.truncated);
    // The same id behind a length that says whether it was cut.
    let declared = case.id.len() + 2 + if case.truncated { 9 } else { 0 };
    let mut framed = (declared as u16).to_be_bytes().to_vec();
    framed.extend(&case.id);
    let framed = parse_device_id_response(&framed);
    let units: Vec<u8> = case
        .copy
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let descriptor = [&[2 + units.len() as u8, 3][..], &units].concat();
    let string = parse_string(&descriptor);
    let torn = parse_string(&descriptor[..descriptor.len() - 1]);
    let serials = Serials::from_id_text(&case.id, case.truncated);
    let mut shown = format!("{text:?} {framed:?} {string:?} {torn:?} {serials:?}");
    // Cuts near the end, where the serial or a copy of it is likely to be.
    // Not 0: an exact length on text that lost its end tells the parser nothing.
    for back in [1, 2, 3, 5, 8, 13, case.id.len() / 2] {
        let at = case.id.len().saturating_sub(back);
        // A length that announces less than arrives.
        let mut short = (at as u16 + 2).to_be_bytes().to_vec();
        short.extend(&case.id);
        shown.push_str(&format!("{:?}", parse_device_id_response(&short)));
        // Text long enough that the 1,024-byte limit falls at the same place.
        let mut long = b"X:".to_vec();
        long.resize(1024usize.saturating_sub(at + 1).max(2), b'.');
        long.push(b';');
        long.extend(&case.id);
        shown.push_str(&format!(
            "{:?}",
            parse_device_id_text(&long, case.truncated)
        ));
    }
    shown
}
