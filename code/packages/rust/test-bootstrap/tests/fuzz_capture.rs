//! # Panic capture (VER06 §10.1, #22650 §4)
//!
//! The first test is the reproduction: before capture, a panicking target
//! ended the whole test with the panic.
//!
//! These panics are real, so the process panic hook prints them; libtest keeps
//! that output with the test and shows it only on failure.

use std::cell::Cell;
use std::process::Command;

use coding_adventures_test_bootstrap::fuzz::{
    fuzz_target, fuzz_target_with, FuzzLimits, FuzzOptions, FuzzOutcome, FuzzReport,
    MAX_PANIC_RECORDS,
};
use coding_adventures_test_bootstrap::pbt::{check_property, gen_bytes_slice, gen_u8, PbtOptions};
use coding_adventures_test_bootstrap::Verdict;

fn options(max_iterations: usize) -> FuzzOptions {
    FuzzOptions {
        max_iterations,
        seed: 7,
        max_input_len: 32,
        base_energy: 4,
    }
}

fn panics_on(input: &[u8], magic: u8) -> FuzzOutcome {
    assert!(!input.contains(&magic), "found the magic byte");
    FuzzOutcome::Pass
}

#[test]
fn a_panic_is_a_minimized_crash_finding() {
    let report = fuzz_target(&[vec![1, 2, 0xEE, 3]], &options(50), |input, _| {
        panics_on(input, 0xEE)
    });
    assert_eq!(report.crashes.len(), 1);
    let crash = &report.crashes[0];
    assert_eq!(crash.kind, "panic");
    assert_eq!(crash.minimal_input, vec![0xEE]);
    assert_eq!(crash.panic_message(), Some("found the magic byte"));
    assert!(crash.frames[0].starts_with("msg-"));
    assert!(!report.is_clean());
}

/// The engine tested with its own property engine: whatever byte makes a
/// target panic and wherever it sits, the finding is a crash whose witness is
/// exactly that byte, and the witness still panics.
#[test]
fn property_every_panicking_target_yields_a_witness_that_still_panics() {
    let opts = PbtOptions {
        num_tests: 40,
        max_retries: 0,
        max_shrink_steps: 0,
        is_ci: false,
    };
    let verdict = check_property(
        11,
        &opts,
        |rng| Ok((gen_u8(rng), gen_bytes_slice(rng, 0, 12), gen_u8(rng))),
        |(magic, junk, at)| {
            let mut seed = junk.clone();
            seed.insert(usize::from(*at) % (junk.len() + 1), *magic);
            let report = fuzz_target(&[seed], &options(10), |i, _| panics_on(i, *magic));
            report.crashes.len() == 1
                && report.crashes[0].minimal_input == [*magic]
                && report.crashes[0].panic_message().is_some()
        },
        |c, _| (c, 0),
    );
    assert_eq!(verdict, Verdict::Pass);
}

#[test]
fn a_target_that_never_fails_has_no_finding() {
    let report = fuzz_target(&[vec![1]], &options(200), |_, _| FuzzOutcome::Pass);
    assert!(report.is_clean());
    assert_eq!(report.dropped_panics, 0);
}

#[test]
fn a_message_that_quotes_the_input_is_still_one_defect() {
    let report = fuzz_target(&[vec![9; 16]], &options(0), |input, _| {
        assert!(input.is_empty(), "len {} input {input:?}", input.len());
        FuzzOutcome::Pass
    });
    assert_eq!(report.crashes.len(), 1);
    assert_eq!(report.crashes[0].minimal_input, vec![0]);
    assert_eq!(report.crashes[0].hits, 1);
}

#[test]
fn distinct_panic_signatures_are_bounded_and_never_read_as_clean() {
    let calls = Cell::new(0u32);
    let report = fuzz_target(&vec![vec![1u8]; 40], &options(0), |_, _| {
        // A different, non-collapsible message every time.
        let n = calls.get();
        calls.set(n + 1);
        let letters: String = (0..4)
            .map(|k| char::from(b'a' + ((n >> (k * 4)) & 15) as u8))
            .collect();
        panic!("{letters}");
    });
    assert_eq!(report.crashes.len(), MAX_PANIC_RECORDS);
    assert_eq!(report.dropped_panics, 40 - MAX_PANIC_RECORDS);
    let dropped_only = FuzzReport {
        iterations: 1,
        crashes: Vec::new(),
        ..report
    };
    assert!(!dropped_only.is_clean());
}

#[test]
fn debug_never_shows_the_message_and_private_mode_hides_the_input() {
    let target = |input: &[u8], _: &mut _| {
        assert!(input.first() != Some(&173), "secret-text");
        FuzzOutcome::Pass
    };
    let open = fuzz_target(&[vec![173]], &options(0), target);
    let shown = format!("{open:?}");
    assert!(
        shown.contains("173") && !shown.contains("secret-text"),
        "{shown}"
    );

    let calls = Cell::new(0);
    let private = fuzz_target_with(
        &[vec![173, 201], vec![173]],
        &options(100),
        &FuzzLimits::default().private(),
        |input, coverage, _| {
            calls.set(calls.get() + 1);
            target(input, coverage)
        },
    )
    .expect("limits");
    // Stopped at the first panic: one execution, so one line from the hook.
    assert_eq!(calls.get(), 1);
    assert_eq!(private.iterations, 0);
    assert_eq!(private.crashes[0].minimal_input, vec![173, 201]);
    let shown = format!("{private:?}");
    assert!(!shown.contains("173") && !shown.contains("201"), "{shown}");
    assert!(!shown.contains("secret-text") && shown.contains("<private>"));
}

#[test]
fn private_mode_stops_mutating_at_the_first_panic() {
    let panics = Cell::new(0);
    let report = fuzz_target_with(
        &[vec![0]],
        &options(10_000),
        &FuzzLimits::default().private(),
        |input, _, _| {
            if input.len() > 1 {
                panics.set(panics.get() + 1);
                panic!("grew");
            }
            FuzzOutcome::Pass
        },
    )
    .expect("limits");
    assert_eq!(panics.get(), 1);
    assert!(report.iterations < 10_000);
    assert!(!report.is_clean());
}

/// Fault: payloads that are not strings, including one whose destructor
/// panics. Both are clean findings.
#[test]
fn fault_hostile_panic_payloads_are_findings_not_aborts() {
    struct Bomb;
    impl Drop for Bomb {
        fn drop(&mut self) {
            if !std::thread::panicking() {
                panic!("payload destructor");
            }
        }
    }
    let report = fuzz_target(&[vec![1]], &options(5), |_, _| std::panic::panic_any(Bomb));
    assert_eq!(
        report.crashes[0].panic_message(),
        Some("<non-string panic payload>")
    );
    let numbers = fuzz_target(&[vec![1]], &options(5), |_, _| std::panic::panic_any(5u8));
    assert_eq!(numbers.crashes.len(), 1);
}

/// Fault: a panic raised while already unwinding (as from a panic hook) cannot
/// be caught by anyone. The documented behaviour is that the process dies; a
/// child process shows that it dies loudly rather than reporting success.
#[test]
fn fault_a_panic_during_unwinding_aborts_the_process() {
    const CHILD: &str = "TFB_DOUBLE_PANIC_CHILD";
    if std::env::var_os(CHILD).is_some() {
        struct PanicOnDrop;
        impl Drop for PanicOnDrop {
            fn drop(&mut self) {
                panic!("second panic");
            }
        }
        let report = fuzz_target(&[vec![1]], &options(1), |_, _| {
            let _bomb = PanicOnDrop;
            panic!("first panic");
        });
        unreachable!("the process should have aborted: {report:?}");
    }
    let status = Command::new(std::env::current_exe().expect("test binary"))
        .args([
            "--exact",
            "fault_a_panic_during_unwinding_aborts_the_process",
        ])
        .env(CHILD, "1")
        .output()
        .expect("spawn the child");
    assert!(!status.status.success());
    let stderr = String::from_utf8_lossy(&status.stderr);
    assert!(!stderr.contains("should have aborted"), "{stderr}");
}

/// Runs `target` once on each seed and returns the panic records' first frames.
fn frames_of(seeds: &[Vec<u8>], mut target: impl FnMut(u8)) -> Vec<String> {
    let report = fuzz_target(seeds, &options(0), |input, coverage| {
        target(input[0]);
        coverage.record_edge(usize::from(input[0]));
        FuzzOutcome::Pass
    });
    report.crashes.iter().map(|c| c.frames[0].clone()).collect()
}

/// Review finding L1: an unclosed bracket or quote must not swallow the rest
/// of the message, which is what told the two defects apart.
#[test]
fn an_unbalanced_bracket_or_quote_keeps_two_defects_apart() {
    for opener in ["[", "{", "\""] {
        let frames = frames_of(&[vec![1], vec![2]], |byte| {
            let which = if byte == 1 { "alpha" } else { "beta" };
            panic!("unexpected {opener} in {which}");
        });
        assert_eq!(frames.len(), 2, "{opener}: {frames:?}");
    }
}

/// The engine's own 4 KiB cut also leaves brackets open. That message still
/// varies with the input only inside them, so it stays one signature and the
/// witness is still minimized.
#[test]
fn a_message_cut_by_the_engine_is_still_one_defect() {
    let report = fuzz_target(&[vec![200; 2000]], &options(0), |input, _| {
        assert!(input.is_empty(), "input {input:?}");
        FuzzOutcome::Pass
    });
    assert_eq!(report.crashes.len(), 1);
    assert_eq!(report.crashes[0].minimal_input.len(), 1);
}

/// Review finding L1: a payload that is not a string is not the same defect as
/// a string that happens to spell the placeholder.
#[test]
fn a_non_string_payload_has_its_own_signature() {
    let frames = frames_of(&[vec![1], vec![2]], |byte| {
        if byte == 1 {
            panic!("<non-string panic payload>");
        }
        std::panic::panic_any(5u8);
    });
    assert_eq!(frames.len(), 2, "{frames:?}");
    assert!(frames.contains(&"msg-nonstring".to_string()), "{frames:?}");
}

/// Review finding L2: a private campaign's signature is printed, so it must
/// not be a hash of a message that may quote the input.
#[test]
fn a_private_panic_signature_does_not_depend_on_the_message() {
    let report = |message: &'static str| {
        let limits = FuzzLimits::default().private();
        let report = fuzz_target_with(&[vec![1]], &options(0), &limits, |_, _, _| {
            panic!("{message}")
        })
        .expect("limits");
        assert_eq!(report.crashes[0].frames, ["msg-private"]);
        assert_eq!(report.crashes[0].panic_message(), Some(message));
        report.crashes[0].signature.clone()
    };
    assert_eq!(report("bad input SECRET"), report("something else"));
}

/// The signature is taken from the whole message, so what follows a bracket
/// that the stored copy cuts through still matches the uncut form.
#[test]
fn text_after_a_cut_bracket_does_not_stop_minimization() {
    let report = fuzz_target(&[vec![200; 2000]], &options(0), |input, _| {
        assert!(input.is_empty(), "input {input:?} rejected");
        FuzzOutcome::Pass
    });
    assert_eq!(report.crashes.len(), 1);
    assert_eq!(report.crashes[0].minimal_input.len(), 1);
}

/// Two long unbalanced messages that differ only at the end are two defects.
#[test]
fn long_unbalanced_messages_stay_apart() {
    for length in [4095, 10_000] {
        let frames = frames_of(&[vec![1], vec![2]], |byte| {
            let tail = if byte == 1 { "alpha" } else { "omega" };
            let fill = "-".repeat(length - 2 - tail.len());
            panic!("[ {fill}{tail}");
        });
        assert_eq!(frames.len(), 2, "{length}: {frames:?}");
    }
}
