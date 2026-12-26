//! Regressions for issue #22774. Every serial here is synthetic.

use device_identity::BoundedText;
use printer_probe::*;

const FAKE: &str = "ZQ9FAKE01";

fn device(id: String, name: Option<String>) -> UsbFacts {
    UsbFacts {
        vendor: 2,
        product: 3,
        interfaces: vec![Interface {
            class: CLASS_PRINTER,
            subclass: 1,
            protocol: 2,
        }],
        name: name.as_deref().map(BoundedText::cut),
        device_id: Some(DeviceIdBytes::new(id.into_bytes())),
        ..UsbFacts::default()
    }
}

#[test]
fn a_nul_padded_serial_never_reaches_the_report() {
    let d = device(format!("MFG:Acme;MDL:Box {FAKE};\0SN:{FAKE};"), None);
    let shown = format!("{:?}", probe(&[d]));
    assert!(!shown.contains(FAKE), "{shown}");
}

#[test]
fn a_malformed_device_id_still_hides_the_serial() {
    let d = device(format!("junk;SN:{FAKE};"), Some(format!("Box {FAKE}")));
    let shown = format!("{:?}", probe(&[d]));
    assert!(!shown.contains(FAKE), "{shown}");
}

#[test]
fn the_facts_debug_prints_no_device_id_bytes() {
    let d = device(format!("SN:{FAKE};"), Some(format!("Box {FAKE}")));
    let shown = format!("{d:?}");
    let bytes = format!("{:?}", FAKE.as_bytes());
    assert!(!shown.contains(bytes.trim_matches(['[', ']'])), "{shown}");
    assert!(!shown.contains(FAKE), "{shown}");
}

// ── Property and fuzz: no output of this crate contains the serial ──────────

#[path = "../../usb-wire/tests/support/serial_cases.rs"]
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
            !leaks(&render(&case), &case.serial)
        },
        |v, _| (v, 0),
    )
}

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
            !leaks(&render(&case), &case.serial)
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
    let mut out = String::new();
    // A raw id, and one behind a length that says whether it was cut.
    let declared = case.id.len() + 2 + if case.truncated { 9 } else { 0 };
    let mut framed = (declared as u16).to_be_bytes().to_vec();
    framed.extend(&case.id);
    for id in [case.id.clone(), framed] {
        for (vendor, product, class) in [(2, 3, CLASS_PRINTER), (2, 3, 3), (0x04F9, 0x7777, 7)] {
            let facts = UsbFacts {
                vendor,
                product,
                interfaces: vec![Interface {
                    class,
                    subclass: 1,
                    protocol: 2,
                }],
                manufacturer: Some(BoundedText::cut(&case.copy)),
                name: Some(BoundedText::cut(&format!("Box {}", case.copy))),
                device_id: Some(DeviceIdBytes::new(id.clone())),
                status: Some(StatusBytes::new(case.copy.clone().into_bytes())),
                ..UsbFacts::default()
            };
            let report = probe(core::slice::from_ref(&facts));
            out += &format!("{facts:?} {report:?}");
        }
    }
    out
}
