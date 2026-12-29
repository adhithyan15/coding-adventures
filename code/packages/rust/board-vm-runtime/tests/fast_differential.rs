//! BVM25 verification 1: the stack interpreter and the fast form, run on the
//! same program with the same recording HAL, must agree on everything a host
//! can observe, under every budget, every slicing and every injected HAL
//! error.
//!
//! The harness **fails when it stops covering**: a generator change that
//! stops producing a case turns into a test failure, not a quieter pass. The
//! C leg is in `board-vm-eject/tests/differential.rs`, which can compile.

mod fast_common;

use std::collections::{BTreeMap, BTreeSet};

use board_vm_ir::*;
use board_vm_runtime::fast::{op, NoImage};
use board_vm_runtime::HalError;
use fast_common::*;

const ERRORS: [HalError; 4] = [
    HalError::InvalidPin,
    HalError::UnsupportedMode,
    HalError::ResourceBusy,
    HalError::BoardFault,
];

/// What the corpus of one test exercised.
#[derive(Default)]
struct Coverage {
    modules: u32,
    fast: u32,
    runs: u32,
    ops: BTreeSet<u8>,
    bridged: BTreeSet<u16>,
    reasons: BTreeMap<&'static str, u32>,
    faults: BTreeSet<&'static str>,
}

fn reason_name(reason: NoImage) -> &'static str {
    match reason {
        NoImage::NotBuilt => "NotBuilt",
        NoImage::NoLoop => "NoLoop",
        NoImage::TypeMismatchPossible => "TypeMismatchPossible",
        NoImage::TypePassLimit => "TypePassLimit",
        NoImage::HandleSetNotExact => "HandleSetNotExact",
        NoImage::ReturnTypeNotSingle => "ReturnTypeNotSingle",
        NoImage::OutsideFastSet => "OutsideFastSet",
        NoImage::UsesByteValues => "UsesByteValues",
        NoImage::TranslatorLimit => "TranslatorLimit",
        NoImage::ImageTooLarge => "ImageTooLarge",
        NoImage::JumpTooFar => "JumpTooFar",
        NoImage::ImageCheckFailed => "ImageCheckFailed",
    }
}

impl Coverage {
    fn image(&mut self, words: &[u32]) {
        for (index, [code, ..]) in operations(words) {
            self.ops.insert(code);
            if code == op::BRIDGE {
                self.bridged.insert(words[index + 1] as u16);
            }
        }
    }

    /// Run one module through every dimension of the table.
    fn exercise(&mut self, bench: &mut Bench, bytes: &[u8], sweep: bool) {
        self.modules += 1;
        let module = parse(bytes);
        let words = match bench.translate(&module) {
            Ok((_, words)) => words,
            Err(reason) => {
                // `ImageCheckFailed` from a generated program is a
                // translator bug caught by the checker.
                assert_ne!(reason, NoImage::ImageCheckFailed, "{bytes:02X?}");
                *self.reasons.entry(reason_name(reason)).or_default() += 1;
                return;
            }
        };
        self.fast += 1;
        self.image(&words);

        let full = Plan::budget(100_000);
        self.one(bench, bytes, full);
        self.one(bench, bytes, Plan::kept(100_000));
        let reference = run_stack(&module, full);
        let length = match reference.reports[0] {
            Ok(report) => report.instructions_executed,
            Err(error) => {
                self.faults.insert(kind_name(&error.kind));
                200
            }
        };
        let calls = reference.events.len() as u32;
        if !sweep {
            return;
        }
        // Every instruction budget from 0 to the run's length, ordinary and
        // background (the two spend the budget differently).
        for budget in 0..=length.min(400) {
            self.one(bench, bytes, Plan::budget(budget));
            self.one(bench, bytes, Plan::sliced(budget, 1));
        }
        // Slicing independence: every quantum, to the end.
        for quantum in 1..=length.min(60) {
            self.one(bench, bytes, Plan::sliced(quantum, 500));
        }
        // Every HAL error at every call index.
        for at in 0..calls.min(40) {
            for error in ERRORS {
                let mut plan = Plan::budget(100_000);
                plan.fail_at = Some((at, error));
                self.one(bench, bytes, plan);
                plan.fail_close = true;
                self.one(bench, bytes, plan);
                let mut kept = Plan::kept(100_000);
                kept.fail_at = Some((at, error));
                self.one(bench, bytes, kept);
            }
        }
        let mut plan = Plan::budget(100_000);
        plan.fail_close = true;
        self.one(bench, bytes, plan);
    }

    fn one(&mut self, bench: &mut Bench, bytes: &[u8], plan: Plan) {
        if bench.compare(bytes, plan).expect("translated a moment ago") {
            self.runs += 1;
        }
    }
}

fn kind_name(kind: &board_vm_runtime::RuntimeErrorKind) -> &'static str {
    use board_vm_runtime::RuntimeErrorKind::*;
    match kind {
        TypeMismatch => "TypeMismatch",
        ResourceBusy => "ResourceBusy",
        HandleNotFound => "HandleNotFound",
        BoardFault => "BoardFault",
        CleanupFailed => "CleanupFailed",
        _ => "other",
    }
}

/// Every fast operation the translator can emit.
fn every_op() -> BTreeSet<u8> {
    let mut all: BTreeSet<u8> = [
        op::COUNT,
        op::MOV,
        op::LOADK,
        op::LOADK32,
        op::NEZ,
        op::JMP,
        op::JZ,
        op::JNZ,
        op::GPIO_OPEN,
        op::GPIO_WRITE,
        op::GPIO_READ,
        op::GPIO_CLOSE,
        op::SLEEP,
        op::SLEEP_LAST,
        op::NOW,
        op::BRIDGE,
        op::HALT,
        op::RETURN,
    ]
    .into();
    for base in [op::BINARY_REG, op::BINARY_SMALL, op::BINARY_LITERAL] {
        all.extend(base..base + 10);
    }
    all
}

#[test]
fn generated_programs_agree_and_the_corpus_covers_what_it_claims() {
    let mut bench = Bench::new();
    let mut coverage = Coverage::default();
    for seed in 0..6000u64 {
        let Some(bytes) = generate(seed) else {
            continue;
        };
        coverage.exercise(&mut bench, &bytes, seed % 8 == 0);
    }
    println!(
        "modules {}, fast {}, compared runs {}, reasons {:?}, faults {:?}, bridged {:?}",
        coverage.modules,
        coverage.fast,
        coverage.runs,
        coverage.reasons,
        coverage.faults,
        coverage.bridged,
    );
    println!(
        "operations missed: {:?}",
        every_op().difference(&coverage.ops).collect::<Vec<_>>()
    );
    assert!(coverage.modules > 3000, "the generator stopped validating");
    assert!(
        coverage.fast * 100 >= coverage.modules * 50,
        "fewer than half of the inputs ran fast"
    );
    assert!(coverage.runs > 50_000, "the sweeps stopped running");
    assert!(
        coverage.ops.is_superset(&every_op()),
        "an operation is never exercised"
    );
    // Every capability that is bridged rather than dedicated, except those
    // with a byte result (which never has an image).
    for id in [
        CAP_PWM_WRITE,
        CAP_ADC_READ,
        CAP_DAC_WRITE_U12,
        CAP_I2C_OPEN,
        CAP_I2C_WRITE_U8,
        CAP_I2C_READ_U8,
        CAP_UART_OPEN,
        CAP_UART_WRITE,
        CAP_UART_READ,
        CAP_CAN_OPEN,
        CAP_CAN_WRITE,
        CAP_CAN_READ,
        CAP_LED_MATRIX_FRAME,
        CAP_RTC_NOW,
        CAP_RTC_SET,
        CAP_WATCHDOG_CONFIGURE,
        CAP_WATCHDOG_KICK,
        CAP_STORAGE_SIZE,
        CAP_NETWORK_TCP_OPEN,
        CAP_NETWORK_TCP_WRITE,
        CAP_NETWORK_TCP_CONNECTED,
        CAP_NETWORK_TCP_CLOSE,
        CAP_NETWORK_UDP_OPEN,
        CAP_NETWORK_UDP_WRITE,
        CAP_NETWORK_UDP_WRITE_BYTES,
        CAP_NETWORK_UDP_CLOSE,
        CAP_NETWORK_WIFI_STATUS,
        CAP_NETWORK_WIFI_DISCONNECT,
        CAP_NETWORK_DNS_RESOLVE,
    ] {
        assert!(coverage.bridged.contains(&id), "capability {id} never bridged");
    }
    for fault in ["TypeMismatch", "ResourceBusy", "HandleNotFound"] {
        assert!(coverage.faults.contains(fault), "no program faults {fault}");
    }
}
