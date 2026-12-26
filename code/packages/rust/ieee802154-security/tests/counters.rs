//! Outgoing frame counters across resets and store faults.

use ieee802154_core::{FrameType, KeyIdentifier, SecurityLevel};
use ieee802154_security::testing::{CounterWriteFault, InMemoryFrameCounterStore};
use ieee802154_security::{
    seal_frame, Aes128Key, CounterStoreError, FrameCounterStore, OutgoingFrameCounterLease,
    OutgoingFrameCounters, OutgoingHeader, SecuredFrameParts, SecurityError,
    MAX_OUTGOING_FRAME_COUNTER,
};
use std::num::NonZeroU32;

const SOURCE: u64 = 0x8877_6655_4433_2211;

/// A lease's counter cannot be read; spend it and look at the frame.
fn counter_on_air(lease: OutgoingFrameCounterLease) -> u32 {
    let header = OutgoingHeader {
        frame_type: FrameType::Data,
        frame_pending: false,
        ack_request: false,
        pan_id_compression: false,
        sequence_number: 0,
        destination_pan_id: None,
        destination: None,
        source_pan_id: Some(1),
        key_identifier: KeyIdentifier::Implicit,
    };
    let key = Aes128Key::new([1; 16]);
    let bytes = seal_frame(lease, &header, SecurityLevel::Mic32, b"", &key).unwrap();
    let parts = SecuredFrameParts::parse(&bytes).unwrap();
    assert_eq!(parts.context.source_address(), SOURCE);
    parts.context.frame_counter()
}

fn next<S: FrameCounterStore>(
    counters: &mut OutgoingFrameCounters<S>,
) -> Result<u32, SecurityError> {
    counters.reserve_next(SOURCE).map(counter_on_air)
}

fn block(size: u32) -> NonZeroU32 {
    NonZeroU32::new(size).unwrap()
}

fn provisioned(first: u32) -> InMemoryFrameCounterStore {
    let mut store = InMemoryFrameCounterStore::new();
    OutgoingFrameCounters::new(&mut store, block(1))
        .provision(SOURCE, first)
        .unwrap();
    store
}

#[test]
fn an_unknown_source_gets_no_counter() {
    // The old allocator started at zero here, which after a reset repeats
    // nonces.
    let mut counters = OutgoingFrameCounters::new(InMemoryFrameCounterStore::new(), block(8));
    assert_eq!(
        counters.reserve_next(SOURCE),
        Err(SecurityError::FrameCounterUnprovisioned)
    );
}

#[test]
fn counters_after_a_reset_are_above_every_used_value() {
    let mut store = provisioned(0);
    let mut highest = None;
    for _reset in 0..5 {
        let mut counters = OutgoingFrameCounters::new(&mut store, block(10));
        for _ in 0..3 {
            let value = next(&mut counters).unwrap();
            assert!(Some(value) > highest, "{value} after {highest:?}");
            highest = Some(value);
        }
    }
    // Five blocks of ten; the unused remainder of each was skipped.
    assert_eq!(highest, Some(42));
    assert_eq!(store.record(SOURCE), Some(50));
}

#[test]
fn provisioning_never_lowers_an_existing_record() {
    let mut store = provisioned(100);
    let mut counters = OutgoingFrameCounters::new(&mut store, block(4));
    assert_eq!(
        counters.provision(SOURCE, 0),
        Err(SecurityError::FrameCounterAlreadyProvisioned)
    );
    assert_eq!(next(&mut counters).unwrap(), 100);
}

#[test]
fn an_unavailable_store_fails_closed_and_recovers() {
    let mut store = provisioned(0);
    store.fail_next_load();
    let mut counters = OutgoingFrameCounters::new(&mut store, block(2));
    assert_eq!(
        counters.reserve_next(SOURCE),
        Err(SecurityError::FrameCounterStore(
            CounterStoreError::Unavailable
        ))
    );
    assert_eq!(next(&mut counters).unwrap(), 0);

    store.fail_next_write(CounterWriteFault::Unavailable);
    let mut counters = OutgoingFrameCounters::new(&mut store, block(2));
    assert!(counters.reserve_next(SOURCE).is_err());
    assert_eq!(next(&mut counters).unwrap(), 2);
}

#[test]
fn a_lost_acknowledgement_skips_the_block() {
    let mut store = provisioned(0);
    store.fail_next_write(CounterWriteFault::AcknowledgementLost);
    let mut counters = OutgoingFrameCounters::new(&mut store, block(16));
    assert!(counters.reserve_next(SOURCE).is_err());
    assert_eq!(next(&mut counters).unwrap(), 16);
}

#[test]
fn a_torn_reservation_stays_failed_until_repaired() {
    let mut store = provisioned(0);
    store.fail_next_write(CounterWriteFault::Torn);
    let mut counters = OutgoingFrameCounters::new(&mut store, block(16));
    assert!(counters.reserve_next(SOURCE).is_err());
    for _ in 0..3 {
        assert_eq!(
            counters.reserve_next(SOURCE),
            Err(SecurityError::FrameCounterStore(CounterStoreError::Corrupt))
        );
    }
    store.overwrite(SOURCE, 1_000);
    let mut counters = OutgoingFrameCounters::new(&mut store, block(16));
    assert_eq!(next(&mut counters).unwrap(), 1_000);
}

#[test]
fn a_write_that_did_not_stick_yields_no_counter() {
    let mut store = provisioned(0);
    store.fail_next_write(CounterWriteFault::SilentlyDropped);
    let mut counters = OutgoingFrameCounters::new(&mut store, block(4));
    assert_eq!(
        counters.reserve_next(SOURCE),
        Err(SecurityError::FrameCounterStoreRegressed)
    );
    assert_eq!(next(&mut counters).unwrap(), 0);
}

/// Another writer on the same record, used between two of our blocks.
#[test]
fn two_allocators_on_one_store_never_overlap_and_rollback_is_refused() {
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Clone)]
    struct Shared(Rc<RefCell<InMemoryFrameCounterStore>>);
    impl FrameCounterStore for Shared {
        fn load(&mut self, source: u64) -> Result<Option<u64>, CounterStoreError> {
            self.0.borrow_mut().load(source)
        }
        fn compare_and_store(
            &mut self,
            source: u64,
            expected: Option<u64>,
            value: u64,
        ) -> Result<(), CounterStoreError> {
            self.0
                .borrow_mut()
                .compare_and_store(source, expected, value)
        }
    }

    let shared = Shared(Rc::new(RefCell::new(provisioned(0))));
    let mut first = OutgoingFrameCounters::new(shared.clone(), block(2));
    let mut second = OutgoingFrameCounters::new(shared.clone(), block(2));
    let used: Vec<u32> = [true, false, true, true, false]
        .iter()
        .map(|&is_first| {
            let counters = if is_first { &mut first } else { &mut second };
            next(counters).unwrap()
        })
        .collect();
    assert_eq!(used, [0, 2, 1, 4, 3]);

    // The record is restored from an old backup while `first` is running.
    shared.0.borrow_mut().overwrite(SOURCE, 0);
    assert_eq!(next(&mut first).unwrap(), 5);
    assert_eq!(
        first.reserve_next(SOURCE),
        Err(SecurityError::FrameCounterStoreRegressed)
    );
}

#[test]
fn the_counter_never_wraps() {
    let mut store = provisioned(MAX_OUTGOING_FRAME_COUNTER - 1);
    let mut counters = OutgoingFrameCounters::new(&mut store, block(100));
    assert_eq!(next(&mut counters).unwrap(), MAX_OUTGOING_FRAME_COUNTER - 1);
    assert_eq!(next(&mut counters).unwrap(), MAX_OUTGOING_FRAME_COUNTER);
    for _ in 0..2 {
        assert_eq!(
            counters.reserve_next(SOURCE),
            Err(SecurityError::OutgoingFrameCounterExhausted)
        );
    }
    // Nor after a reset.
    let mut counters = OutgoingFrameCounters::new(&mut store, block(100));
    assert_eq!(
        counters.reserve_next(SOURCE),
        Err(SecurityError::OutgoingFrameCounterExhausted)
    );
}

/// Random resets and faults from fixed seeds. Whatever happens, no value is
/// ever issued twice or out of order.
#[test]
fn seeded_resets_and_faults_never_repeat_a_counter() {
    let mut issued_total = 0;
    for seed in 1..=200u64 {
        let mut state = seed;
        let mut roll = move |n: u64| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) % n
        };
        let mut store = provisioned(0);
        let mut highest = None;
        for _boot in 0..20 {
            let size = 1 + roll(5) as u32;
            match roll(6) {
                0 => store.fail_next_write(CounterWriteFault::Unavailable),
                1 => store.fail_next_write(CounterWriteFault::AcknowledgementLost),
                2 => store.fail_next_write(CounterWriteFault::SilentlyDropped),
                3 => store.fail_next_load(),
                _ => {}
            }
            let mut counters = OutgoingFrameCounters::new(&mut store, block(size));
            for _ in 0..roll(12) {
                if let Ok(value) = next(&mut counters) {
                    assert!(Some(value) > highest, "seed {seed}");
                    highest = Some(value);
                    issued_total += 1;
                }
            }
        }
    }
    assert!(issued_total > 5_000, "{issued_total}");
}
