//! BR10 section 4: every fault and lie of the three collaborators.

// Test code may relax the BR10 no-panic and numeric sets (section 3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::integer_division_remainder_used,
    clippy::let_underscore_must_use,
    clippy::panic_in_result_fn
)]

mod support;

use std::cell::Cell;

use gallery_corpus::{CorpusError, StoreError};
use image_oracle::{
    check_corpus, CommittedReference, KnownList, Reference, ReferenceError, Refusal, Report,
    RunLimits, Verdict,
};
use pixel_container::PixelContainer;
use support::{clean, grey, one_case, FaultStore, Fixed, Rng, Scripted};

/// What a well-behaved decoder of the one-case corpus does.
fn good(bytes: &[u8]) -> Result<image_oracle::Decoded, Refusal> {
    if bytes == b"IN" {
        clean(grey(2, 1, 7))
    } else {
        Err(Refusal::new("cut"))
    }
}

/// Faults and lies a codec can commit on any call.
#[derive(Clone, Copy, Debug)]
enum CodecFault {
    Refuse,
    Panic,
    WrongPixels,
    WrongSize,
    ShortBuffer,
    Huge,
    FlagDamage,
}

const CODEC_FAULTS: [CodecFault; 7] = [
    CodecFault::Refuse,
    CodecFault::Panic,
    CodecFault::WrongPixels,
    CodecFault::WrongSize,
    CodecFault::ShortBuffer,
    CodecFault::Huge,
    CodecFault::FlagDamage,
];

fn commit(fault: CodecFault) -> Result<image_oracle::Decoded, Refusal> {
    match fault {
        CodecFault::Refuse => Err(Refusal::new("injected")),
        CodecFault::Panic => panic!("injected"),
        CodecFault::WrongPixels => clean(grey(2, 1, 8)),
        CodecFault::WrongSize => clean(grey(1, 2, 7)),
        CodecFault::ShortBuffer => clean(PixelContainer {
            width: 2,
            height: 1,
            data: vec![7],
        }),
        CodecFault::Huge => clean(PixelContainer {
            width: u32::MAX,
            height: u32::MAX,
            data: Vec::new(),
        }),
        CodecFault::FlagDamage => {
            let mut d = clean(grey(2, 1, 7))?;
            d.damaged = true;
            Ok(d)
        }
    }
}

fn run(codec: &Scripted, reference: &Fixed) -> Report {
    let (store, manifest) = one_case();
    check_corpus(
        &manifest,
        &store,
        &[codec],
        reference,
        &KnownList::default(),
        RunLimits::default(),
    )
}

fn truth() -> Fixed {
    Fixed::new(Ok(Reference::Image(grey(2, 1, 7))))
}

#[test]
fn fault_codecundertest_every_call_site() {
    let clean_codec = Scripted::new(|_, b| good(b));
    assert!(run(&clean_codec, &truth()).passed());
    let calls = clean_codec.calls.get();
    // pixels 1, determinism 2, prefixes: the full file and lengths 0 and 1.
    assert_eq!(calls, 1 + 2 + 3);
    for at in 0..calls {
        for fault in CODEC_FAULTS {
            let codec =
                Scripted::new(move |call, b| if call == at { commit(fault) } else { good(b) });
            let report = run(&codec, &truth());
            // The run finishes and the fault is noticed, except where the
            // lie is itself a correct answer: call 3 is the full-file decode
            // that prefixes are compared with (only a panic matters there,
            // since a good codec refuses every prefix), and a prefix may be
            // refused or flagged as damaged.
            assert_eq!(report.outcomes.len(), 3, "{at} {fault:?}");
            let harmless = (at == 3 && !matches!(fault, CodecFault::Panic))
                || (at > 3 && matches!(fault, CodecFault::Refuse | CodecFault::FlagDamage));
            assert_eq!(
                report.passed(),
                harmless,
                "{at} {fault:?} {}",
                report.render()
            );
        }
    }
}

#[test]
fn fault_codecundertest_seeded_schedules() {
    for seed in 0..32u64 {
        let schedule = move |call: usize, bytes: &[u8]| {
            let mut rng = Rng::new(seed.wrapping_add(call as u64 * 977));
            if rng.below(4) == 0 {
                commit(CODEC_FAULTS[rng.below(CODEC_FAULTS.len())])
            } else {
                good(bytes)
            }
        };
        let once = run(&Scripted::new(schedule), &truth());
        let twice = run(&Scripted::new(schedule), &truth());
        assert_eq!(once, twice, "seed {seed}");
    }
}

#[test]
fn fault_referencedecoder_every_call_site() {
    let answers: [(Result<Reference, ReferenceError>, Verdict); 6] = [
        (Err(ReferenceError::Unavailable), Verdict::Inconclusive),
        (
            Err(ReferenceError::Corpus(CorpusError::DigestMismatch)),
            Verdict::Inconclusive,
        ),
        (Err(ReferenceError::Size), Verdict::Inconclusive),
        // Lies: damage on a good file, another size, a broken buffer.
        (Ok(Reference::Damaged), Verdict::Inconclusive),
        (Ok(Reference::Image(grey(9, 9, 7))), Verdict::Mismatch),
        (
            Ok(Reference::Image(PixelContainer {
                width: 2,
                height: 1,
                data: Vec::new(),
            })),
            Verdict::Mismatch,
        ),
    ];
    for (answer, verdict) in answers {
        let reference = Fixed::new(answer);
        let report = run(&Scripted::new(|_, b| good(b)), &reference);
        assert_eq!(reference.calls.borrow().as_slice(), ["one"]);
        assert_eq!(report.outcomes[0].verdict, verdict);
        assert!(!report.passed());
    }
}

#[test]
fn fault_referencedecoder_seeded_schedules() {
    for seed in 0..32 {
        let mut rng = Rng::new(seed);
        let answer = match rng.below(3) {
            0 => Err(ReferenceError::Unavailable),
            1 => Ok(Reference::Damaged),
            _ => Ok(Reference::Image(grey(2, 1, rng.next() as u8))),
        };
        let agrees = answer == Ok(Reference::Image(grey(2, 1, 7)));
        let report = run(&Scripted::new(|_, b| good(b)), &Fixed::new(answer));
        assert_eq!(report.passed(), agrees, "seed {seed}");
    }
}

fn run_store(at: usize, error: Option<StoreError>) -> (Report, usize) {
    let (store, manifest) = one_case();
    let store = FaultStore {
        inner: store,
        calls: Cell::new(0),
        at,
        error,
    };
    let report = check_corpus(
        &manifest,
        &store,
        &[&Scripted::new(|_, b| good(b))],
        &CommittedReference::new(&store, 64, 4),
        &KnownList::default(),
        RunLimits::default(),
    );
    (report, store.calls.get())
}

#[test]
fn fault_bytestore_every_call_site() {
    let (report, calls) = run_store(usize::MAX, None);
    assert!(report.passed());
    assert_eq!(calls, 2); // the input, then the reference
    for at in 0..calls {
        for error in [
            Some(StoreError::NotFound),
            Some(StoreError::Io),
            Some(StoreError::BadName),
            Some(StoreError::TooLarge { limit: 1 }),
            None,
        ] {
            let (report, _) = run_store(at, error);
            assert!(!report.passed(), "{at} {error:?}");
            assert_eq!(report.outcomes[0].verdict, Verdict::Inconclusive);
        }
    }
}

#[test]
fn fault_bytestore_seeded_schedules() {
    for seed in 0..32 {
        let mut rng = Rng::new(seed);
        let at = rng.below(4);
        let (report, _) = run_store(at, Some(StoreError::Io));
        assert_eq!(report.passed(), at >= 2, "seed {seed}");
    }
}
