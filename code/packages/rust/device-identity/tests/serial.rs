//! Regressions for issue #22774 (DV-P3). Every serial here is synthetic.

use device_identity::*;

const FAKE: &str = "TEST0001";

#[test]
fn a_nul_padded_serial_key_is_redacted_and_found() {
    let id = parse_device_id(format!("MFG:x;\0SN:{FAKE};").as_bytes()).unwrap();
    assert!(!format!("{id:?}").contains(FAKE), "{id:?}");
    assert_eq!(id.serial.expect("a serial").expose(), FAKE);
}

#[test]
fn a_serial_in_the_model_or_address_is_never_printed() {
    let id = parse_device_id(format!("MDL:Box {FAKE};SN:{FAKE};").as_bytes()).unwrap();
    let mut identity = DeviceIdentity::new(DeviceAddress::Serial {
        port: BoundedText::cut(&format!("/dev/cu.usbserial-{FAKE}")),
    });
    identity.apply_device_id(&id);
    let shown = format!("{id:?} {identity:?}");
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

// This parser is not told of truncation, so none is generated.
const TRUNCATES: bool = false;

/// Every formatted output of this crate that can come from these bytes.
fn render(case: &Case) -> String {
    let parsed = parse_device_id(&case.id);
    let mut out = format!("{parsed:?}");
    if let Ok(id) = parsed {
        let text = BoundedText::cut(&case.copy);
        for address in [
            DeviceAddress::Usb {
                bus_path: text.clone(),
            },
            DeviceAddress::Net {
                host: text.clone(),
                port: 9100,
            },
            DeviceAddress::Ble { id: text.clone() },
            DeviceAddress::Serial { port: text.clone() },
        ] {
            let mut identity = DeviceIdentity::new(address);
            identity.make = Some(text.clone());
            identity.model = Some(text.clone());
            identity.command_sets = vec![text.clone()];
            identity.apply_device_id(&id);
            out += &format!("{identity:?}");
            for shown in [&identity.make, &identity.model].into_iter().flatten() {
                out += &format!(" {}|", shown.as_str());
            }
            for shown in &identity.command_sets {
                out += &format!(" {}|", shown.as_str());
            }
            if let Some(serial) = &identity.serial {
                out += &format!(" {serial} {serial:?}");
            }
        }
        // Public fields filled by hand are hidden at printing time too.
        let mut by_hand = id.clone();
        by_hand.model = Some(case.copy.clone());
        by_hand.fields.push((case.copy.clone(), case.copy.clone()));
        if by_hand.serial.is_some() {
            out += &format!("{by_hand:?}");
        }
    }
    out
}
