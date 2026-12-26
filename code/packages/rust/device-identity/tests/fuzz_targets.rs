//! E4: parsing (whole, cut and framed), applying, fingerprinting and `BoundedText` on
//! arbitrary bytes, within DIO06's heap budget.

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use device_identity::*;

coding_adventures_test_bootstrap::install_counting_allocator!();

const CASES: usize = 100_000;

fn run(input: &[u8], edges: &mut dyn FnMut(usize)) {
    let text = String::from_utf8_lossy(input);
    let cut = BoundedText::cut(&text);
    assert!(cut.as_str().len() <= MAX_TEXT_BYTES);
    for parse in [
        parse_device_id,
        parse_truncated_device_id,
        parse_device_id_response,
    ] {
        match parse(input) {
            Ok(id) => {
                assert!(id.fields.len() <= 32 && id.command_sets.len() <= MAX_COMMAND_SETS);
                let mut identity = DeviceIdentity::new(DeviceAddress::Ble { id: cut.clone() });
                identity.apply_device_id(&id);
                for t in identity
                    .make
                    .iter()
                    .chain(&identity.model)
                    .chain(&identity.command_sets)
                {
                    assert!(BoundedText::new(t.as_str()).is_ok() && !t.as_str().is_empty());
                }
                let print = identity.fingerprint(&Echo);
                assert!(print.is_some() || identity.serial.is_some() || cut.as_str().is_empty());
                edges(id.fields.len());
                edges(40 + id.command_sets.len());
                edges(80 + usize::from(id.serial.is_some()));
            }
            Err(e) => edges(90 + usize::from(e == IdError::Malformed)),
        }
    }
}

/// Not a MAC: enough to drive the fingerprint's own code.
struct Echo;

impl KeyedHash for Echo {
    fn keyed_hash(&self, message: &[u8]) -> Option<[u8; 32]> {
        let mut out = [0; 32];
        for (slot, &b) in out.iter_mut().zip(message) {
            *slot = b;
        }
        Some(out)
    }
}

#[test]
fn any_bytes_are_handled() {
    let options = FuzzOptions {
        max_iterations: CASES,
        seed: 0x0D10_0061,
        max_input_len: 4096,
        base_energy: 10,
    };
    let seeds = [
        b"MFG:Acme;CMD:ACME-RASTER;MDL:LP-800;SN:TEST0001;".to_vec(),
        b";:;,CMD:a,b".to_vec(),
        b"\0\x0eMDL:x;SN:TEST0001;".to_vec(),
        "MDL:La\u{202e}bel;MDL:x;S#:TEST0001;".as_bytes().to_vec(),
    ];
    let report = fuzz_target(&seeds, &options, |input, coverage| {
        let (outcome, stats) = measure(|| {
            catch_unwind(AssertUnwindSafe(|| {
                run(input, &mut |edge| coverage.record_edge(edge))
            }))
        });
        match outcome {
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec!["any_bytes_are_handled".into()],
            },
            Ok(()) if stats.is_none_or(|s| s.bytes_allocated > 1 << 20) => FuzzOutcome::Oom,
            Ok(()) => FuzzOutcome::Pass,
        }
    });
    assert_eq!(report.iterations, CASES);
    assert!(
        report.is_clean(),
        "crashes={} ooms={}",
        report.crashes.len(),
        report.ooms
    );
}
