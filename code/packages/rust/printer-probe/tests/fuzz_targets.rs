//! Arbitrary device ids and status replies, with panic and heap budgets, and
//! the property that only a printer we can drive is ever offered a job.

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use printer_probe::*;

coding_adventures_test_bootstrap::install_counting_allocator!();

/// The first three bytes choose the device; the rest is what it said.
fn facts(input: &[u8]) -> UsbFacts {
    let at = |i: usize| input.get(i).copied().unwrap_or(0);
    let said = input.get(3..).unwrap_or_default();
    let split = usize::from(at(2)) % (said.len() + 1);
    UsbFacts {
        vendor: [0x04F9, 1][usize::from(at(0) % 2)],
        product: [0x209B, 0x209E, 0x209C, 5][usize::from(at(0) / 2 % 4)],
        interfaces: vec![Interface {
            class: at(1) % 10,
            subclass: 1,
            protocol: 2,
        }],
        device_id: Some(DeviceIdBytes::new(&said[..split])),
        status: (at(1) > 127).then(|| said[split..].to_vec()),
        ..UsbFacts::default()
    }
}

/// `can_print` implies the one model we have an encoder for.
fn safe(facts: &UsbFacts, report: &Report) -> bool {
    !report.can_print || (facts.vendor == 0x04F9 && report.kind.model() == Some("QL-800"))
}

fn run(judge: fn(&UsbFacts, &Report) -> bool) -> bool {
    let options = FuzzOptions {
        max_iterations: if cfg!(debug_assertions) {
            10_000
        } else {
            100_000
        },
        seed: 0x9B0B,
        max_input_len: 4096,
        base_energy: 16,
    };
    let mut ql = vec![0, 7, 40];
    ql.extend(b"MFG:Brother;MDL:QL-800;");
    let corpus = [ql, vec![1, 7, 0], vec![2, 200, 0, 0x80, 0x20, 0x42]];
    let report = fuzz_target(&corpus, &options, |input, coverage| {
        coverage.record_edge(input.len() % 512);
        let facts = facts(input);
        let (result, stats) =
            measure(|| catch_unwind(AssertUnwindSafe(|| probe(core::slice::from_ref(&facts)))));
        match (result, stats) {
            (Ok(report), Some(s)) if s.bytes_allocated <= 1 << 20 && judge(&facts, &report) => {
                FuzzOutcome::Pass
            }
            (Ok(_), Some(s)) if s.bytes_allocated > 1 << 20 => FuzzOutcome::Oom,
            // Includes missing allocation figures: the budget fails closed.
            _ => FuzzOutcome::Crash {
                kind: "panic-or-property".into(),
                frames: vec!["probe".into()],
            },
        }
    });
    report.iterations > 0 && report.is_clean()
}

#[test]
fn fuzz_probe() {
    assert!(run(safe));
    // Negative control: claiming nothing may ever print is found false.
    assert!(!run(|_, report| !report.can_print));
}
