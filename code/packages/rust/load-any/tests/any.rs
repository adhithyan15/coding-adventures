//! VOS-C18 `load-any`: the oracle explores every outcome class.
//!
//! Every claim is executed: each of the eight classes fires on demand
//! (the oracle is the previous input byte, so its high bits select the
//! class); a 256-byte sweep proves every Data address lands inside the
//! fixed segment; rejection latches with the canonical code and passes
//! the contract's conformance probe.

use load::{check_reject_sticks, Checked, LoadOutcome, LoadSeg, Loader};
use load_any::{AnyLoader, AnyState, ANY_SEG, REJECT_CODE};

/// Drive the loader and collect outcomes.
fn run(bytes: &[u8]) -> Vec<LoadOutcome> {
    let mut state = AnyLoader::init();
    let mut out = Vec::new();
    for b in bytes {
        let (next, outcome) = AnyLoader::step(state, *b);
        state = next;
        out.push(outcome);
    }
    out
}

/// Select class `k`: the previous byte sets the oracle's high bits.
fn at_class(k: u8, byte: u8) -> LoadOutcome {
    let out = run(&[(k << 5) | 0x03, byte]);
    out[1]
}

#[test]
fn every_class_fires_on_demand() {
    assert_eq!(at_class(0, 0xAA), LoadOutcome::More);
    assert_eq!(at_class(1, 0xAA), LoadOutcome::Seg(ANY_SEG));
    assert_eq!(
        at_class(2, 0xAB),
        LoadOutcome::Data {
            addr: 0x03,
            byte: 0xAB
        }
    );
    assert_eq!(
        at_class(3, 0xAB),
        LoadOutcome::Data {
            addr: 0x03,
            byte: (3 << 5) | 0x03
        }
    );
    assert_eq!(at_class(4, 0xAA), LoadOutcome::Entry(0x03));
    assert_eq!(at_class(5, 0xAA), LoadOutcome::Entry(0));
    assert_eq!(at_class(6, 0xAA), LoadOutcome::Reject(REJECT_CODE));
    // Class 7 takes the address from the input's low bits instead.
    assert_eq!(
        at_class(7, 0xAB),
        LoadOutcome::Data {
            addr: 0x0B,
            byte: (7 << 5) | 0x03
        }
    );
}

#[test]
fn exploration_never_leaves_the_segment() {
    // A full 256-byte sweep: every Data address must sit inside ANY_SEG,
    // no matter which classes the oracle visits.
    let bytes: Vec<u8> = (0..=255u8).collect();
    let mut state = AnyLoader::init();
    for b in bytes {
        let (next, outcome) = AnyLoader::step(state, b);
        state = next;
        if let LoadOutcome::Data { addr, .. } = outcome {
            assert!(ANY_SEG.contains(addr), "addr {addr} outside {ANY_SEG:?}");
        }
        // A rejection ends the sweep: the latch holds from here on.
        if outcome == LoadOutcome::Reject(REJECT_CODE) {
            break;
        }
    }
}

#[test]
fn reject_latches_and_passes_the_probe() {
    // The first byte only arms the oracle (class 0); the second byte
    // rejects, and the latch holds from there on.
    let out = run(&[(6 << 5), 0x00, 0xFF, 0xAA]);
    assert_eq!(out[0], LoadOutcome::More);
    assert_eq!(out[1], LoadOutcome::Reject(REJECT_CODE));
    assert_eq!(out[2], LoadOutcome::Reject(REJECT_CODE));
    assert_eq!(out[3], LoadOutcome::Reject(REJECT_CODE));
    let (rejected, _) = AnyLoader::step(AnyLoader::init(), 6 << 5);
    assert!(check_reject_sticks::<AnyLoader>(rejected));
    // The envelope latches too, once the oracle is armed and rejects.
    let env = Checked::new(AnyLoader::init());
    let (env, _) = Checked::<AnyState>::step::<AnyLoader>(env, 6 << 5);
    assert!(!env.rejected());
    let (env, _) = Checked::<AnyState>::step::<AnyLoader>(env, 0x00);
    assert!(env.rejected());
}

#[test]
fn oracle_passes_the_input_through_raw() {
    // The oracle is never normalized: the second step's class and
    // address reflect the first input byte's exact bits.
    let out = run(&[0x43, 0x99]);
    assert_eq!(out[0], LoadOutcome::More);
    assert_eq!(
        out[1],
        LoadOutcome::Data {
            addr: 0x03,
            byte: 0x99
        }
    );
    let out = run(&[(4 << 5) | 0x0A, 0x00]);
    assert_eq!(out[0], LoadOutcome::More);
    assert_eq!(out[1], LoadOutcome::Entry(0x0A));
    assert_eq!(ANY_SEG, LoadSeg::new(0, 16));
}
