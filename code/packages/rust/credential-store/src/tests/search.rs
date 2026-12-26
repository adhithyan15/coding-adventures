//! Runs the explorer. `quick_*` run in every `cargo test`; `full_*` carry the
//! model's bounds and are run in release by `BUILD` (`--ignored`).

use super::explorer::*;
use crate::mutant::Mutant;

/// Explores, and fails if the search visits fewer than `floor` states: a
/// search that stopped exploring must not pass for one that found nothing.
fn store(n: u8, keep: bool, c: u8, o: u8, w: u8, f: u8, floor: u64) {
    match Search::run(Shape::store(n, keep), bounds(c, o, w, f)) {
        Ok(s) => assert!(s.states >= floor, "only {} states", s.states),
        Err(v) => panic!("store {n} {keep} {c} {o} {w} {f}: {v}"),
    }
}

#[test]
#[cfg_attr(debug_assertions, ignore = "explorer: run in release")]
fn quick_store() {
    store(3, false, 2, 3, 1, 0, 600);
    store(4, true, 2, 3, 1, 0, 900);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "explorer: run in release")]
fn quick_store_faults() {
    store(3, false, 1, 3, 1, 1, 1600);
    store(4, true, 1, 3, 1, 1, 3000);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "explorer: run in release")]
fn quick_format_and_brownout() {
    for (n, keep) in [(3, false), (4, true)] {
        search_format(Shape::store(n, keep), 2, 4).unwrap();
        search_brownout(Shape::store(n, keep), 8).unwrap();
    }
}

#[test]
#[cfg_attr(debug_assertions, ignore = "explorer: run in release")]
fn quick_counter_provision_replay() {
    search_counter(counter_shape(4), bounds(1, 3, 1, 1)).unwrap();
    search_counter(counter_shape(5), bounds(1, 3, 1, 0)).unwrap();
    search_provision(counter_shape(5), bounds(1, 2, 1, 0)).unwrap();
    search_replay(replay_shape(3), bounds(1, 3, 1, 1)).unwrap();
}

/// The model's bounds (run_all3.sh of the drafting model), on the real code.
#[test]
#[ignore = "long: BUILD runs it in release"]
fn full_store_no_media_fault() {
    store(3, false, 4, 6, 2, 0, 220_000);
    store(4, true, 4, 6, 2, 0, 630_000);
    store(4, true, 3, 6, 4, 0, 530_000);
}

#[test]
#[ignore = "long: BUILD runs it in release"]
fn full_store_media_faults() {
    store(3, false, 3, 5, 2, 1, 500_000);
    store(4, true, 3, 5, 2, 1, 2_000_000);
}

#[test]
#[ignore = "long: BUILD runs it in release"]
fn full_store_two_faults() {
    // One cut, in seconds: what `BUILD` runs.
    store(3, false, 1, 4, 1, 2, 22_000);
    store(4, true, 1, 4, 1, 2, 68_000);
}

/// Two cuts and two faults, with four opens and one write: minutes, so it is
/// run by hand (README) and not by `BUILD`.
#[test]
#[ignore = "long: run by hand"]
fn full_store_two_cuts_two_faults() {
    store(3, false, 2, 4, 1, 2, 118_000);
    store(4, true, 2, 4, 1, 2, 470_000);
}

// ----- the model's mutants (run_all3.sh): each must be found -----------------

fn caught(name: &str, result: Result<impl Sized, std::string::String>) {
    match result {
        Ok(_) => panic!("mutant {name} survived"),
        Err(v) => assert!(!v.is_empty(), "mutant {name}: no violation text"),
    }
}

fn mutant(n: u8, keep: bool, b: (u8, u8, u8, u8), mutants: &[Mutant]) {
    let shape = Shape::store(n, keep).with(mutants);
    caught(
        &std::format!("{mutants:?} {n} {keep}"),
        Search::run(shape, bounds(b.0, b.1, b.2, b.3)),
    );
}

#[test]
#[cfg_attr(debug_assertions, ignore = "explorer: run in release")]
fn mutant_whole_slot() {
    mutant(3, false, (2, 3, 1, 0), &[Mutant::WholeSlot]);
    mutant(4, true, (2, 3, 1, 0), &[Mutant::WholeSlot]);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "explorer: run in release")]
fn mutants_of_the_rule() {
    for m in [
        Mutant::NoBusy,
        Mutant::NoSeal,
        Mutant::TrustBusy,
        Mutant::EraseFirst,
        Mutant::SkipE2,
        Mutant::ReturnEarly,
        Mutant::StaleScan,
        Mutant::EraseValid,
    ] {
        mutant(3, false, (3, 5, 2, 0), &[m]);
    }
    mutant(3, false, (2, 4, 2, 1), &[Mutant::NoFailAErase]);
    mutant(4, true, (3, 6, 4, 0), &[Mutant::FormatUnknown]);
}

#[test]
#[cfg_attr(debug_assertions, ignore = "explorer: run in release")]
fn mutants_brownout_and_format() {
    let shape = Shape::store(3, false);
    caught("noack", search_brownout(shape.with(&[Mutant::NoAck]), 40));
    caught(
        "fmt_write_first",
        search_format(shape.with(&[Mutant::FmtWriteFirst]), 3, 5),
    );
}

#[test]
#[cfg_attr(debug_assertions, ignore = "explorer: run in release")]
fn mutants_counter_and_provision() {
    let with = |m: &[Mutant]| counter_shape(4).with(m);
    // The model showed each of the raise and the doubt flag passes alone;
    // without both, a value is used twice.
    caught(
        "cur+dflag0",
        search_counter(
            with(&[Mutant::RaiseOnDoubtOnly, Mutant::NoDoubt]),
            bounds(1, 4, 1, 1),
        ),
    );
    for m in [Mutant::AlwaysA, Mutant::BigR, Mutant::Load2] {
        caught(
            &std::format!("{m:?}"),
            search_counter(with(&[m]), bounds(1, 4, 1, 1)),
        );
    }
    caught(
        "empty_as_zero",
        search_provision(
            counter_shape(5).with(&[Mutant::EmptyAsZero]),
            bounds(1, 3, 0, 0),
        ),
    );
}

#[test]
#[cfg_attr(debug_assertions, ignore = "explorer: run in release")]
fn mutants_replay() {
    let shape = replay_shape(3);
    for (m, b) in [
        (Mutant::DeliverUnsealed, bounds(2, 4, 2, 2)),
        (Mutant::SealAfterFailedE2, bounds(2, 4, 2, 2)),
        (Mutant::RaiseDropsOthers, bounds(1, 3, 1, 0)),
        (Mutant::DropBeforeCommit, bounds(2, 4, 2, 2)),
    ] {
        caught(&std::format!("{m:?}"), search_replay(shape.with(&[m]), b));
    }
}

/// The counter and replay runs of the model.
#[test]
#[ignore = "long: BUILD runs it in release"]
fn full_counter() {
    for (b, n, floor) in [
        (bounds(2, 5, 1, 2), 4, 70_000),
        (bounds(3, 5, 1, 1), 4, 260_000),
        (bounds(2, 5, 1, 1), 5, 26_000),
    ] {
        let states = search_counter(counter_shape(n), b).unwrap();
        assert!(states >= floor, "only {states} states");
    }
    // Either defence alone holds.
    for (mutant, floor) in [
        (Mutant::NoDoubt, 23_000),
        (Mutant::RaiseOnDoubtOnly, 17_000),
    ] {
        let found = search_counter(counter_shape(4).with(&[mutant]), bounds(2, 5, 1, 1));
        let states = found.unwrap();
        assert!(states >= floor, "only {states} states");
    }
}

#[test]
#[ignore = "long: BUILD runs it in release"]
fn full_format_brownout_provision() {
    for (n, keep, floor) in [(3, false, 5_000), (4, true, 15_000)] {
        let states = search_format(Shape::store(n, keep), 4, 7).unwrap();
        assert!(states >= floor, "only {states} states");
        let states = search_brownout(Shape::store(n, keep), 40).unwrap();
        assert!(states >= 6, "only {states} states");
    }
    let states = search_provision(counter_shape(5), bounds(1, 3, 1, 0)).unwrap();
    assert!(states >= 3_000, "only {states} states");
}

#[test]
#[ignore = "long: BUILD runs it in release"]
fn full_replay() {
    for (b, floor) in [
        (bounds(3, 5, 2, 0), 26_000),
        (bounds(2, 5, 2, 1), 47_000),
        (bounds(2, 4, 2, 2), 80_000),
    ] {
        let states = search_replay(replay_shape(3), b).unwrap();
        assert!(states >= floor, "only {states} states");
    }
}
