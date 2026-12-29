//! BR10 section 4: every fault of the one collaborator, at every call.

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

use gallery_corpus::manifest::read_verified;
use gallery_corpus::{CorpusError, Manifest, ManifestLimits, StoreError};
use support::{small_store, Fault, FaultStore, Rng, FAULTS};

/// The scenario: load the manifest, then read and verify every file.
fn scenario(store: &FaultStore) -> Result<usize, CorpusError> {
    let limits = ManifestLimits::default();
    let manifest = Manifest::load(store, "manifest.tsv", &limits)?;
    let mut bytes = 0;
    for case in manifest.cases() {
        bytes += read_verified(store, &case.input, &case.input_sha256, 16)?.len();
        bytes += read_verified(store, &case.reference, &case.reference_sha256, 16)?.len();
    }
    Ok(bytes)
}

fn expected(fault: Fault, call: usize) -> Option<CorpusError> {
    let limit = if call == 0 { 1 << 20 } else { 16 };
    Some(match fault {
        Fault::Missing => CorpusError::Store(StoreError::NotFound),
        Fault::Io => CorpusError::Store(StoreError::Io),
        Fault::TooLarge | Fault::Oversize => CorpusError::Store(StoreError::TooLarge { limit }),
        Fault::BadName => CorpusError::Store(StoreError::BadName),
        // A corrupted or short manifest may fail to parse, or parse to other
        // names; a data file must fail its digest.
        Fault::Short | Fault::Corrupt if call == 0 => return None,
        Fault::Short | Fault::Corrupt => CorpusError::DigestMismatch,
    })
}

#[test]
fn fault_bytestore_every_call_site() {
    let clean = FaultStore::clean(small_store());
    assert_eq!(scenario(&clean), Ok(4));
    let calls = clean.calls.borrow().clone();
    assert_eq!(calls, ["manifest.tsv", "in/a", "ref/a", "in/b", "ref/b"]);
    for call in 0..calls.len() {
        for fault in FAULTS {
            let mut store = FaultStore::clean(small_store());
            store.at = Some((call, fault));
            let result = scenario(&store);
            if let Some(error) = expected(fault, call) {
                assert_eq!(result, Err(error), "call {call} {fault:?}");
                // No work after the failure.
                assert_eq!(store.calls.borrow().len(), call + 1);
            } else {
                assert!(result.is_err() || result == Ok(4), "{fault:?} {result:?}");
            }
        }
    }
}

#[test]
fn fault_bytestore_seeded_schedules() {
    for seed in 0..32 {
        let run = || {
            let mut store = FaultStore::clean(small_store());
            store.seeded = Some(std::cell::RefCell::new(Rng::new(seed)));
            let result = scenario(&store);
            let calls = store.calls.borrow().len();
            (result, calls)
        };
        let (result, calls) = run();
        assert!(calls <= 5);
        assert!(result.is_err() || result == Ok(4), "seed {seed}");
        assert_eq!((result, calls), run(), "seed {seed} must replay");
    }
}
