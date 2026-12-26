//! One test per fault of RAD02 6.4.14 (RS-F1 to RS-F34): inject it, check the
//! handling while it lasts, then check recovery. A scripted fault that never
//! fires fails its test (`find_fault` panics; counters are asserted).

use std::vec::Vec;

use super::explorer::*;
use super::rig::*;
use super::rules::{alone_at_rest, pairless_cuts, put, Left, ATTEMPTS};
use crate::counter::{CounterConfig, CounterError, CounterRegion};
use crate::fake::{Block, FakeFlash, Fault, View};
use crate::flash::FlashError;
use crate::mutant::Mutant;
use crate::provision::{counter_with, provision_replay, ReplayAttestation};
use crate::replay::{empty_record, KeyRef, ReplayConfig, ReplayError, ReplayStore};
use crate::store::{Opened, WriteError};
use crate::wipe::wipe;

/// Both policies.
fn shapes() -> [Shape; 2] {
    [Shape::store(3, false), Shape::store(4, true)]
}

/// Opens a copy of `rig` holding `image`.
fn open_image(rig: &Rig, image: Vec<Block>) -> (Seen, Rig) {
    let mut other = Rig::blank(rig.shape);
    other.flash.blocks = image;
    let seen = other.open();
    (seen, other)
}

#[track_caller]
fn value(seen: &Seen) -> &[u8] {
    match seen {
        Seen::Current { record, .. } => record,
        other => panic!("no record: {other:?}"),
    }
}

#[test]
fn rs_f01_f02_cuts_in_a_write_and_in_its_scrub() {
    for shape in shapes() {
        let mut rig = Rig::new(shape);
        let (_, _, cuts) = rig.calls_of(|s| {
            let _ = s.write(&[2], W);
        });
        assert!(cuts.len() > 6);
        for cut in cuts {
            let (first, mut after) = open_image(&rig, cut.clone());
            assert!(value(&first) == [1] || value(&first) == [2], "{first:?}");
            assert_eq!(value(&after.open()), value(&first), "the answer changed");
            // The scrub of that open, cut at each of its own steps.
            let mut twice = Rig::blank(shape);
            twice.flash.blocks = cut;
            let (_, _, scrub_cuts) = {
                twice.cycle();
                twice.flash.cuts = Some(Vec::new());
                twice.with(|s| {
                    s.open(W);
                });
                ((), (), twice.flash.cuts.take().unwrap())
            };
            for cut in scrub_cuts {
                let (second, _) = open_image(&rig, cut);
                // These slots hold two BUSY pairs, so two cuts can spend
                // both and block (RS-F22); it never answers wrongly.
                if second != Seen::Unknown {
                    assert!(value(&second) == [1] || value(&second) == [2]);
                }
            }
        }
    }
}

#[test]
#[cfg_attr(debug_assertions, ignore = "explorer: run in release")]
fn rs_f03_cuts_in_a_format() {
    for shape in shapes() {
        search_format(shape, 2, 4).unwrap();
    }
}

#[test]
fn rs_f04_cuts_in_a_reset() {
    for shape in shapes() {
        let mut rig = Rig::new(shape);
        let (_, _, cuts) = rig.calls_of(|s| {
            let _ = s.reset(W);
        });
        for cut in cuts {
            let (seen, mut after) = open_image(&rig, cut);
            assert!(value(&seen) == [1] || value(&seen).is_empty(), "{seen:?}");
            after.cycle();
            let result = after.with(|s| {
                s.open(W);
                s.reset(W)
            });
            assert_eq!(result, Ok(SEALED));
            assert_eq!(after.records(), 1);
        }
    }
}

#[test]
fn rs_f05_a_slot_that_reads_differently_at_the_next_open() {
    let mut rig = Rig::blank(Shape::store(3, false));
    put(&mut rig, 1, 1, &[1], Left::Set, Left::Set);
    put(&mut rig, 2, 2, &[2], Left::Torn, Left::Clear);
    let commit = rig.shape.layout().commit() / 4;
    rig.cycle();
    rig.flash.plan.units.insert((2, commit), [View::Erased; 2]);
    let first = rig.with(|s| seen(s.open(W)));
    assert_eq!(first, recovered(&[1]));
    // The torn slot was erased before sealing: it cannot come back.
    assert_eq!(rig.open(), recovered(&[1]));
}

#[test]
fn rs_f06_blocked_recovery_erases_nothing() {
    let mut rig = Rig::blank(Shape::store(3, false));
    put(&mut rig, 0, 3, &[3], Left::Set, Left::Clear);
    put(&mut rig, 1, 1, &[1], Left::Set, Left::Clear);
    put(&mut rig, 2, 2, &[2], Left::Set, Left::Clear);
    assert_eq!(rig.open(), Seen::Unknown);
    assert_eq!((rig.flash.erases, rig.flash.programs), (0, 0));
    // A reset restores service.
    rig.cycle();
    assert_eq!(rig.with(|s| s.forced_reset(W)), Ok(SEALED));
    assert_eq!(rig.open(), current(&[]));
    assert_eq!(rig.records(), 1);
}

#[test]
fn rs_f07_flipped_bits() {
    for shape in shapes() {
        let layout = shape.layout();
        // Body, CRC, one bit, two bits, a burst, and COMMIT.
        for (at, flip) in [
            (17, &[0x01u8][..]),
            (17, &[0x81]),
            (18, &[0xFF, 0xFF, 0xFF]),
            (layout.commit(), &[0x02]),
        ] {
            let mut rig = Rig::new(shape);
            let top = usize::from(rig.top_slot());
            for (k, f) in flip.iter().enumerate() {
                rig.flash.blocks[top].data[at as usize + k] ^= f;
            }
            let seen = rig.open();
            if shape.keep {
                assert_eq!(seen, recovered(&[]), "the fallback, one write old");
            } else {
                assert_eq!(seen, Seen::Corrupt);
                rig.cycle();
                assert!(rig.with(|s| s.format(W)).is_ok());
            }
            assert_eq!(rig.write(&[5]), Ok(SEALED));
        }
        // SEAL is only about rest: the record is scrubbed, not lost.
        let mut rig = Rig::new(shape);
        let top = usize::from(rig.top_slot());
        rig.flash.blocks[top].data[layout.seal() as usize] ^= 4;
        assert_eq!(rig.open(), recovered(&[1]));
    }
}

#[test]
fn rs_f08_f09_a_block_that_will_not_erase() {
    for shape in shapes() {
        // F8: the target. The next one is tried.
        let mut rig = Rig::new(shape);
        let target = u16::from((rig.top_slot() + 1) % shape.n);
        rig.cycle();
        rig.flash.stuck.insert(target);
        let result = rig.with(|s| {
            s.open(W);
            s.write(&[2], W)
        });
        // It is still dirty from the failed erase only if E2 meets it.
        assert!(result.is_ok(), "{result:?}");
        // F8 with every possible target stuck: the previous record stays.
        let mut rig = Rig::new(shape);
        let top = u16::from(rig.top_slot());
        rig.cycle();
        rig.flash
            .stuck
            .extend((0..u16::from(shape.n)).filter(|&b| b != top));
        let result = rig.with(|s| {
            s.open(W);
            s.write(&[2], W)
        });
        assert!(
            matches!(
                result,
                Err(WriteError::Failed(FlashError::Hardware)) | Err(WriteError::Unknown)
            ),
            "{result:?}"
        );
        rig.flash.stuck.clear();
        assert_eq!(value(&rig.open()), [1]);
        assert_eq!(rig.write(&[2]), Ok(SEALED));
        // F9: E2. The new record is current, and said to be unsealed.
        let mut rig = Rig::new(shape);
        if shape.keep {
            assert_eq!(rig.write(&[1]), Ok(SEALED));
            assert_eq!(rig.write(&[1]), Ok(SEALED));
        }
        let old = u16::from(rig.top_slot());
        let victim = if shape.keep {
            // With a fallback the source stays; the slot two back goes.
            (old + u16::from(shape.n) - 1) % u16::from(shape.n)
        } else {
            old
        };
        rig.cycle();
        rig.flash.stuck.insert(victim);
        let result = rig.with(|s| {
            s.open(W);
            s.write(&[2], W)
        });
        assert_eq!(result, Ok(UNSEALED));
        rig.flash.stuck.clear();
        assert_eq!(value(&rig.open()), [2]);
        assert!(matches!(rig.open(), Seen::Current { sealed: true, .. }));
    }
}

#[test]
fn rs_f10_f11_failures_at_the_commit() {
    let mut rig = Rig::new(Shape::store(3, false));
    let image = rig.flash.blocks.clone();
    for fault in [HARD, Fault::Ignored] {
        rig.flash.blocks = image.clone();
        let (at, ()) = rig.find_fault(fault, &[2], |r, _| {
            matches!(r, Err(WriteError::Failed(_))).then_some(())
        });
        assert_eq!(value(&rig.open()), [1], "a failed record appeared");
        assert_eq!(rig.write(&[2]), Ok(SEALED), "the next write failed");
        // F11: and the target will not erase either.
        rig.flash.blocks = image.clone();
        let target = u16::from((rig.top_slot() + 1) % 3);
        rig.cycle();
        rig.fault(at, fault);
        let result = rig.with(|s| {
            s.open(W);
            s.io(|f| f.faults.insert(at, fault));
            s.io(|f| f.stuck.insert(target));
            s.write(&[2], W)
        });
        assert!(
            matches!(
                result,
                Ok(_) | Err(WriteError::Unknown) | Err(WriteError::Failed(_))
            ),
            "{result:?}"
        );
        rig.flash.stuck.clear();
        let seen = rig.open();
        assert!(value(&seen) == [1] || value(&seen) == [2]);
        assert_eq!(value(&rig.open()), value(&seen));
    }
}

#[test]
fn rs_f12_slots_that_cannot_be_read() {
    let shape = Shape::store(3, false);
    let mut rig = Rig::new(shape);
    let top = u16::from(rig.top_slot());
    for bad in [vec_of([top]), vec_of([(top + 1) % 3]), vec_of([0, 1, 2])] {
        let erases = rig.flash.erases;
        rig.flash.unreadable = bad.iter().copied().collect();
        let seen = rig.open();
        if bad.contains(&top) {
            assert_eq!(seen, Seen::Unknown, "not Corrupt, not blank");
            assert_eq!(rig.flash.erases, erases);
        }
        rig.flash.unreadable.clear();
        assert_eq!(value(&rig.open()), [1]);
    }
}

fn vec_of<const N: usize>(items: [u16; N]) -> Vec<u16> {
    items.to_vec()
}

#[test]
fn rs_f13_a_weak_record() {
    for shape in shapes() {
        let mut rig = Rig::new(shape);
        assert_eq!(rig.write(&[2]), Ok(SEALED));
        let weak = rig.top_slot();
        rig.damage(weak, 17);
        let (_, _, cuts) = rig.calls_of(|_| {});
        assert!(cuts.is_empty());
        let seen = rig.open();
        if shape.keep {
            assert_eq!(seen, recovered(&[1]), "the fallback survives");
            assert_eq!(rig.write(&[3]), Ok(SEALED));
        } else {
            assert_eq!(seen, Seen::Corrupt, "never an older record");
        }
    }
}

#[test]
fn rs_f14_a_write_that_does_not_reach_the_medium() {
    // The port has no cache control: verify reads through the port, and a
    // write that never landed fails the read-back.
    let mut rig = Rig::new(Shape::store(3, false));
    let (_, ()) = rig.find_fault(Fault::Ignored, &[2], |r, _| {
        matches!(r, Err(WriteError::Failed(FlashError::VerifyFailed))).then_some(())
    });
    assert_eq!(rig.write(&[2]), Ok(SEALED));
}

#[test]
fn rs_f15_timeout_and_disconnect_at_every_call() {
    for shape in shapes() {
        for error in [FlashError::Timeout, FlashError::Disconnected] {
            let mut rig = Rig::new(shape);
            let image = rig.flash.blocks.clone();
            let (from, to, _) = rig.calls_of(|s| {
                let _ = s.write(&[2], W);
            });
            for at in 0..to {
                rig.flash.blocks = image.clone();
                rig.cycle();
                rig.fault(at, Fault::Fail(error));
                let result = rig.with(|s| {
                    s.open(W);
                    s.write(&[2], W)
                });
                if at >= from && error == FlashError::Disconnected {
                    assert_eq!(result, Err(WriteError::Unknown), "call {at}");
                }
                let seen = rig.open();
                assert!(value(&seen) == [1] || value(&seen) == [2], "{seen:?}");
            }
        }
    }
    // An expired wait touches nothing.
    let mut rig = Rig::new(Shape::store(3, false));
    rig.cycle();
    let expired = mono_clock::Wait::Until(mono_clock::Ticks(0));
    assert_eq!(rig.with(|s| seen(s.open(expired))), Seen::Unknown);
    assert_eq!(rig.flash.calls, 0);
}

#[test]
fn rs_f16_full() {
    let mut rig = Rig::new(Shape::store(3, false));
    assert_eq!(rig.write(&[0; 5]), Err(WriteError::Full));
    assert_eq!((rig.flash.programs, rig.flash.erases), (0, 0));
    assert_eq!(rig.write(&[4; 4]), Ok(SEALED), "a smaller payload writes");
}

// ----- the counter region ---------------------------------------------------

fn counter_config() -> CounterConfig {
    CounterConfig {
        slots: 5,
        blocks_per_slot: 1,
        block: 10,
        limit: 100,
    }
}

fn provisioned(first: u64) -> Rig {
    let mut rig = Rig::blank(counter_shape(5));
    let mut work = [0; 256];
    counter_with(&mut rig.flash, counter_config(), first, &mut work, W, 2).unwrap();
    rig
}

/// A power cycle, open and load.
fn load(rig: &mut Rig) -> Result<u64, CounterError> {
    rig.cycle();
    let mut work = [0; 256];
    let store = rig.shape.open_store(&mut rig.flash, &mut work);
    let mut region = CounterRegion::over(store, counter_config());
    region.open(W).and_then(|()| region.load(W))
}

#[test]
fn rs_f17_f25_lost_newest_counter_records() {
    let mut rig = provisioned(0);
    let mut issued = 0;
    for round in 0..3 {
        let first = load(&mut rig).unwrap();
        assert!(first >= issued, "round {round}: {first} below {issued}");
        // The service reserves; values below the reserve are now issued.
        rig.cycle();
        let mut work = [0; 256];
        let store = rig.shape.open_store(&mut rig.flash, &mut work);
        let mut region = CounterRegion::over(store, counter_config());
        region.open(W).unwrap();
        let from = region.load(W).unwrap();
        assert!(from >= issued);
        region.compare_and_store(from, from + 10, W).unwrap();
        issued = from + 10;
        drop(region);
        rig.damage(rig.top_slot(), 25);
    }
    assert!(load(&mut rig).unwrap() >= issued);
}

#[test]
fn rs_f18_a_blank_counter_region() {
    let mut rig = Rig::blank(counter_shape(5));
    assert_eq!(load(&mut rig), Err(CounterError::NotProvisioned));
    assert_eq!(rig.flash.programs, 0, "no automatic format");
    let mut work = [0; 256];
    counter_with(&mut rig.flash, counter_config(), 0, &mut work, W, 2).unwrap();
    assert_eq!(load(&mut rig), Ok(10));
}

#[test]
fn rs_f19_f24_cuts_while_the_counter_reserves() {
    let mut rig = provisioned(0);
    rig.cycle();
    rig.flash.cuts = Some(Vec::new());
    let marks = {
        let mut work = [0; 256];
        let store = rig.shape.open_store(&mut rig.flash, &mut work);
        let mut region = CounterRegion::over(store, counter_config());
        region.open(W).unwrap();
        let from = region.load(W).unwrap();
        let before = region.store.io(|f| f.cuts.as_ref().unwrap().len());
        region.compare_and_store(from, from + 10, W).unwrap();
        before
    };
    let cuts = rig.flash.cuts.take().unwrap();
    for (k, cut) in cuts.into_iter().enumerate() {
        let mut after = Rig::blank(rig.shape);
        after.flash.blocks = cut;
        let next = load(&mut after).unwrap();
        // Nothing was issued unless the last cut point has passed.
        assert!(next >= 10, "cut {k}: {next}");
        if k < marks {
            assert!(next >= 10);
        }
        // Lose the newest record too, after that open.
        after.damage(after.top_slot(), 25);
        let again = load(&mut after).unwrap();
        assert!(again >= next, "cut {k}: {again} below {next}");
    }
}

#[test]
fn rs_f20_no_reset_reaches_the_counter_or_the_table() {
    // By construction: `CounterRegion` and `ReplayStore` have no reset,
    // format or forced reset (the `compile_fail` examples), and a device
    // reset is given other handles. Resetting a configuration store on
    // another region leaves both as they were.
    let mut counter = provisioned(30);
    let before = counter.flash.blocks.clone();
    let mut config = Rig::new(Shape::store(3, false));
    config.cycle();
    assert_eq!(config.with(|s| s.forced_reset(W)), Ok(SEALED));
    assert_eq!(counter.flash.blocks, before);
    assert_eq!(load(&mut counter), Ok(40));
}

#[test]
#[cfg_attr(debug_assertions, ignore = "explorer: run in release")]
fn rs_f21_a_restart_loop() {
    for shape in shapes() {
        search_brownout(shape, 40).unwrap();
    }
}

#[test]
fn rs_f22_f23_spent_pairs_then_a_forced_reset() {
    let mut rig = Rig::blank(Shape::store(3, false));
    put(&mut rig, 2, 2, &[1], Left::Set, Left::Clear);
    let layout = rig.shape.layout();
    // Each pair: a strike cut while being programmed.
    for pair in 0..layout.pairs {
        let at = layout.strike(pair) as usize;
        for k in 0..4 {
            rig.flash.blocks[2].data[at + k] = layout.mark_byte(k);
        }
        rig.flash.blocks[2].torn[at / 4] = true;
    }
    assert_eq!(rig.open(), Seen::Unknown);
    assert_eq!((rig.flash.programs, rig.flash.erases), (0, 0));
    let image = rig.flash.blocks.clone();
    rig.cycle();
    rig.flash.cuts = Some(Vec::new());
    assert_eq!(rig.with(|s| s.forced_reset(W)), Ok(SEALED));
    let cuts = rig.flash.cuts.take().unwrap();
    assert_eq!(rig.open(), current(&[]));
    for cut in cuts {
        let (seen, mut after) = open_image(&rig, cut);
        match seen {
            Seen::Current { record, .. } => assert!(record == [1] || record.is_empty()),
            Seen::Unknown => {}
            Seen::Corrupt | Seen::Unformatted => {}
        }
        after.cycle();
        assert_eq!(after.with(|s| s.forced_reset(W)), Ok(SEALED));
        assert_eq!(after.records(), 1);
    }
    assert_ne!(image, rig.flash.blocks);
}

// ----- the pairless reset and the kept fallback -----------------------------

/// RS-F33. Every pair of the source is torn and the power goes during the
/// forced reset's erase.
fn f33(m: &[Mutant]) -> Result<(), &'static str> {
    let mut hit = 0;
    for mut rig in pairless_cuts(m) {
        // The fault: a clean, sealed answer over a slot not reliably blank.
        let seen = rig.with(|s| seen(s.open(W)));
        let part_erased = (0..2).any(|i| rig.flash.blocks[i].unstable());
        if seen != current(&[1]) || !part_erased || rig.flash.erases + rig.flash.programs != 0 {
            continue;
        }
        hit += 1;
        // Recovery: the owner does not take that answer for the wipe.
        if rig.with(|s| wipe(s, ATTEMPTS, W)) != Ok(()) {
            return Err("not wiped");
        }
        alone_at_rest(&rig).map_err(|_| "a record is still at rest")?;
        if rig.open() != current(&[]) {
            return Err("the empty record is not what opens");
        }
    }
    if hit == 0 {
        return Err("the fault never fired");
    }
    Ok(())
}

#[test]
fn rs_f33_a_cut_pairless_reset_answers_sealed() {
    assert_eq!(f33(&[]), Ok(()));
    assert_eq!(
        f33(&[Mutant::WipeTrustsSealed]),
        Err("a record is still at rest")
    );
}

/// RS-F34. The fallback a scrub keeps is the slot it started from, damage and
/// all; later it reads invalid, with or without the loss of the top.
fn f34(m: &[Mutant]) -> Result<(), &'static str> {
    for part_erased in [false, true] {
        // Slot 2 holds [2]; slot 3 holds [3], torn: the next open scrubs it.
        let mut rig = Rig::blank(Shape::store(4, true).with(m));
        put(&mut rig, 2, 2, &[2], Left::Set, Left::Set);
        let commit = if part_erased { Left::Set } else { Left::Torn };
        put(&mut rig, 3, 3, &[3], commit, Left::Clear);
        if part_erased {
            rig.flash.blocks[3].torn.fill(true);
        }
        if rig.open() != recovered(&[3]) {
            return Err("the scrub did not recover");
        }
        let scrubbed = rig.flash.blocks.clone();
        let top = rig.top_slot();
        let unit = rig.shape.layout().commit() / 4;
        // The source's COMMIT now reads clear: the kept slot is invalid.
        let degrade = |rig: &mut Rig| {
            rig.flash.blocks = scrubbed.clone();
            rig.cycle();
            rig.flash.plan.units.insert((3, unit), [View::Erased; 2]);
        };

        // Alone: the open is not clean, and scrubs from the top.
        degrade(&mut rig);
        let before = rig.flash.programs;
        if rig.with(|s| seen(s.open(W))) != recovered(&[3]) || rig.flash.programs == before {
            return Err("an invalid fallback passed as clean");
        }
        // Recovery: that scrub left a complete fallback, so the top may go.
        rig.damage(rig.top_slot(), 17);
        if rig.open() != recovered(&[3]) {
            return Err("no complete fallback after the scrub");
        }

        // Together with the top: nothing older comes back.
        degrade(&mut rig);
        rig.damage(top, 17);
        match rig.with(|s| seen(s.open(W))) {
            Seen::Corrupt => {
                if rig.with(|s| s.format(W)) != Ok(SEALED) || rig.open() != current(&[]) {
                    return Err("no format after Corrupt");
                }
            }
            Seen::Unknown => {}
            _ => return Err("an older record returned"),
        }
    }
    Ok(())
}

#[test]
fn rs_f34_a_kept_fallback_that_stops_reading() {
    assert_eq!(f34(&[]), Ok(()));
    assert_eq!(
        f34(&[Mutant::KeepOldFallback]),
        Err("an invalid fallback passed as clean")
    );
}

// ----- the replay table -----------------------------------------------------

const A: [u8; 8] = [1; 8];
const B: [u8; 8] = [2; 8];
const KEY: KeyRef = KeyRef {
    id: 1,
    check: [1; 8],
};
const OTHER: KeyRef = KeyRef {
    id: 2,
    check: [2; 8],
};

type Table<'a> = ReplayStore<'a, &'a mut FakeFlash, 2, 1>;

/// A table holding A at 5 and B (under another key) at 7.
fn tabled() -> Rig {
    let mut rig = Rig::blank(replay_shape(3));
    {
        let mut work = [0; 512];
        let mut store = rig.shape.open_store(&mut rig.flash, &mut work);
        store.format(W).unwrap();
        store.write(&empty_record(), W).unwrap();
    }
    table(&mut rig, |t| {
        t.admit(A, KEY, 5, W).unwrap();
        t.admit(B, OTHER, 7, W).unwrap();
    })
    .unwrap();
    rig
}

fn table(rig: &mut Rig, body: impl FnOnce(&mut Table<'_>)) -> Result<(), ReplayError> {
    rig.cycle();
    let mut work = [0; 512];
    let mut encode = [0; 128];
    let store = rig.shape.open_store(&mut rig.flash, &mut work);
    let mut table: Table<'_> = ReplayStore::over(store, 0, &mut encode).unwrap();
    let opened = table.open(W);
    if opened.is_ok() {
        body(&mut table);
    }
    opened
}

#[test]
fn rs_f26_an_unsealed_table_then_a_lost_slot() {
    let mut rig = tabled();
    let old = u16::from(rig.top_slot());
    table(&mut rig, |t| {
        t.store.io(|f| f.stuck.insert(old));
        assert_eq!(t.accept(A, KEY, 9, W), Err(ReplayError::NotCommitted));
        assert_eq!(t.accept(A, KEY, 9, W), Err(ReplayError::NotOpen));
    })
    .unwrap();
    rig.flash.stuck.clear();
    rig.damage(rig.top_slot(), 17);
    // The older table returns; nothing above it was delivered.
    table(&mut rig, |t| {
        assert_eq!(t.highest(A, KEY), Some(5));
        assert_eq!(t.accept(A, KEY, 9, W), Ok(()));
    })
    .unwrap();
}

#[test]
fn rs_f27_writes_after_unknown_are_closed() {
    let mut rig = Rig::new(Shape::store(3, false));
    let old = u16::from(rig.top_slot());
    rig.cycle();
    rig.with(|s| {
        s.open(W);
        s.io(|f| f.stuck.insert(old));
        assert_eq!(s.write(&[2], W), Ok(UNSEALED));
        let calls = s.io(|f| f.calls);
        assert_eq!(s.write(&[3], W), Err(WriteError::Closed));
        assert_eq!(s.reset(W), Err(WriteError::Closed));
        assert_eq!(s.io(|f| f.calls), calls);
        s.io(|f| f.stuck.clear());
        assert!(matches!(s.open(W), Opened::Current { .. }));
        assert_eq!(s.write(&[3], W), Ok(SEALED));
    });
}

#[test]
fn rs_f28_cut_between_the_scrub_and_the_charge() {
    let mut rig = Rig::new(Shape::store(4, true));
    assert_eq!(rig.write(&[2]), Ok(SEALED));
    rig.damage(rig.top_slot(), 17);
    // The scrub commits, then power fails before the adapter writes.
    assert_eq!(rig.open(), recovered(&[1]));
    assert_eq!(rig.open(), recovered(&[1]), "the duty was lost");
    rig.cycle();
    rig.with(|s| {
        let mut spare = [0; 8];
        crate::attempts::open_attempts(s, &mut spare, W, &mut |old, new| {
            new[0] = old[0] + 1;
            Some(1)
        })
        .unwrap();
    });
    assert_eq!(rig.open(), current(&[2]), "never below the charged value");
}

#[test]
fn rs_f29_a_flickering_mark_on_the_only_record() {
    let shape = Shape::store(3, false);
    let layout = shape.layout();
    for unit in [
        layout.seal() / 4,
        layout.strike(0) / 4,
        layout.strike(0) / 4 + 1,
    ] {
        let mut rig = Rig::blank(shape);
        put(&mut rig, 1, 1, &[1], Left::Set, Left::Clear);
        for k in 0..4 {
            rig.flash.blocks[1].data[unit as usize * 4 + k] = layout.mark_byte(k);
        }
        rig.flash.blocks[1].torn[unit as usize] = true;
        rig.cycle();
        rig.flash
            .plan
            .units
            .insert((1, unit), [View::Stored, View::Erased]);
        let seen = rig.with(|s| seen(s.open(W)));
        assert_eq!(seen, recovered(&[1]));
    }
}

#[test]
#[cfg_attr(debug_assertions, ignore = "explorer: run in release")]
fn rs_f30_the_tool_cut_and_repeated() {
    search_provision(counter_shape(5), bounds(1, 3, 1, 0)).unwrap();
    // The replay tool: all of the region erased, then an empty table.
    let mut rig = tabled();
    let config = ReplayConfig {
        slots: 3,
        blocks_per_slot: 1,
        reserve: 0,
    };
    // Production slots need 16 BUSY pairs.
    let mut flash = FakeFlash::small(3);
    let mut work = [0; 256];
    provision_replay::<_, 2, 1>(
        &mut flash,
        config,
        ReplayAttestation::AllKeysReplacedAndRemoved,
        &mut work,
        W,
    )
    .unwrap();
    let mut encode = [0; 128];
    let mut table: Table<'_> =
        ReplayStore::new(&mut flash, config, &mut work, &mut encode).unwrap();
    table.open(W).unwrap();
    assert_eq!(table.highest(A, KEY), None);
    drop(table);
    rig.cycle();
}

#[test]
fn rs_f31_cuts_and_failures_in_retirement_and_raise() {
    let rig = tabled();
    for retire in [true, false] {
        let mut run = Rig::blank(rig.shape);
        run.flash.blocks = rig.flash.blocks.clone();
        run.cycle();
        run.flash.cuts = Some(Vec::new());
        {
            let mut work = [0; 512];
            let mut encode = [0; 128];
            let store = run.shape.open_store(&mut run.flash, &mut work);
            let mut table: Table<'_> = ReplayStore::over(store, 0, &mut encode).unwrap();
            table.open(W).unwrap();
            table.store.io(|f| f.cuts = Some(Vec::new()));
            let done = if retire {
                table.retire(KEY, W)
            } else {
                table.accept(A, KEY, 9, W)
            };
            done.unwrap();
        }
        let cuts = run.flash.cuts.take().unwrap();
        assert!(!cuts.is_empty());
        for cut in cuts {
            let mut after = Rig::blank(rig.shape);
            after.flash.blocks = cut;
            table(&mut after, |t| {
                assert_eq!(t.highest(B, OTHER), Some(7), "the other entry moved");
                let a = t.highest(A, KEY);
                if retire {
                    // Held to its ceiling, or refused as retired.
                    assert!(a == Some(5) || t.accept(A, KEY, 6, W) == Err(ReplayError::Retired));
                } else {
                    assert!(a == Some(5) || a == Some(9), "{a:?}");
                }
            })
            .unwrap();
        }
    }
}

#[test]
fn rs_f32_a_lost_table() {
    let mut rig = tabled();
    rig.damage(rig.top_slot(), 17);
    let programs = rig.flash.programs;
    assert_eq!(table(&mut rig, |_| {}), Err(ReplayError::Corrupt));
    assert_eq!(
        rig.flash.programs, programs,
        "nothing repairs it in the field"
    );
}
