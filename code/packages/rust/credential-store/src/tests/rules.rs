//! One test per property of RAD02 6.4.13 (RS-P1 to RS-P42).
//!
//! Each property is a function of a mutant set that returns `Ok` when the
//! property holds. The test runs it on the real code, where it must hold, and
//! with each of its mutants, where it must not. RS-P24 is a property of the
//! types: the `compile_fail` examples in `counter` and `replay` are its test.

use std::format;
use std::string::String;
use std::vec::Vec;

use super::explorer::*;
use super::rig::*;
use crate::attempts::{open_attempts, AttemptsError};
use crate::counter::{CounterConfig, CounterError, CounterRegion};
use crate::fake::{Block, FakeFlash, Fault, View};
use crate::flash::{FlashError, FlashGeometry, FlashRegion};
use crate::layout::{crc32, CHUNK, FORMAT, MAGIC};
use crate::mutant::Mutant;
use crate::replay::{empty_record, KeyRef, ReplayError, ReplayStore};
use crate::store::{FormatError, RotatingStore, WriteError};
use crate::wipe::{wipe, NotWiped};
use mono_clock::Wait;

type Check = Result<(), String>;

macro_rules! ensure {
    ($cond:expr, $($arg:tt)*) => {
        if !$cond {
            return Err(format!($($arg)*));
        }
    };
}

/// The property holds on the real code and fails for each mutant.
macro_rules! property {
    ($name:ident, $check:ident: $($mutant:ident),+) => {
        #[test]
        fn $name() {
            property!(@body $check: $($mutant),+);
        }
    };
    // The same, for a property checked by exploring.
    (explores $name:ident, $check:ident: $($mutant:ident),+) => {
        #[test]
        #[cfg_attr(debug_assertions, ignore = "explorer: run in release")]
        fn $name() {
            property!(@body $check: $($mutant),+);
        }
    };
    (@body $check:ident: $($mutant:ident),+) => {
        use Mutant::*;
        $check(&[]).unwrap();
        $(assert!(
            $check(&[$mutant]).is_err(),
            "mutant {} survived", stringify!($mutant)
        );)+
    };
}

/// How the marks of a hand-built record are left.
#[derive(Clone, Copy, PartialEq)]
pub enum Left {
    Clear,
    Set,
    /// Set bytes that were never synced: reads follow the plan.
    Torn,
}

/// Writes a record into slot `i` by hand.
pub fn put(rig: &mut Rig, i: u8, generation: u64, payload: &[u8], commit: Left, seal: Left) {
    let layout = rig.shape.layout();
    let block: &mut Block = &mut rig.flash.blocks[usize::from(i)];
    block.data.fill(0xFF);
    block.torn.fill(false);
    block.ghost = false;
    let len = payload.len();
    let d = &mut block.data;
    d[..4].copy_from_slice(&MAGIC);
    d[4] = FORMAT;
    d[5] = rig.shape.kind;
    d[6] = 0;
    d[7..15].copy_from_slice(&generation.to_le_bytes());
    d[15..17].copy_from_slice(&(len as u16).to_le_bytes());
    d[17..17 + len].copy_from_slice(payload);
    let crc = crc32(&d[..17 + len]);
    d[17 + len..21 + len].copy_from_slice(&crc.to_le_bytes());
    for (at, left) in [(layout.commit(), commit), (layout.seal(), seal)] {
        let at = at as usize;
        if left != Left::Clear {
            for k in 0..4 {
                block.data[at + k] = layout.mark_byte(k);
            }
            block.torn[at / 4] = left == Left::Torn;
        }
    }
}

fn shape(n: u8, keep: bool, mutants: &[Mutant]) -> Shape {
    Shape::store(n, keep).with(mutants)
}

fn text<T: std::fmt::Debug>(e: T) -> String {
    format!("{e:?}")
}

/// Three slots, no fallback, where recovery is blocked: the top is unsealed
/// and both other slots read valid.
fn blocked(mutants: &[Mutant]) -> Rig {
    let mut rig = Rig::blank(shape(3, false, mutants));
    put(&mut rig, 0, 3, &[3], Left::Set, Left::Clear);
    put(&mut rig, 1, 1, &[1], Left::Set, Left::Clear);
    put(&mut rig, 2, 2, &[2], Left::Set, Left::Clear);
    rig
}

fn p01(m: &[Mutant]) -> Check {
    let mut rig = Rig::new(shape(3, false, m));
    let target = (rig.top_slot() + 1) % 3;
    // A cut erase: the slot reads blank but is not reliably so.
    let block = &mut rig.flash.blocks[usize::from(target)];
    block.ghost = true;
    block.torn.fill(true);
    let result = rig.write(&[2]);
    ensure!(rig.flash.misuse == 0, "programmed without erasing");
    ensure!(result == Ok(SEALED), "{result:?}");
    Ok(())
}
property!(rs_p01_only_erased_slots_are_programmed, p01: TrustBlank);

fn p02_p17(m: &[Mutant]) -> Check {
    let mut rig = blocked(m);
    let before = rig.flash.blocks.clone();
    ensure!(rig.open() == Seen::Unknown, "blocked recovery answered");
    ensure!(
        rig.flash.erases == 0 && rig.flash.programs == 0,
        "touched flash"
    );
    ensure!(rig.flash.blocks == before, "changed flash");
    Ok(())
}
property!(rs_p02_a_valid_slot_is_never_the_target, p02_p17: EraseValid);
property!(rs_p17_blocked_recovery_touches_nothing, p02_p17: BlockedErases);

fn every_cut_recovers(m: &[Mutant]) -> Check {
    let found = Search::run(shape(3, false, m), bounds(3, 5, 2, 0));
    found.map(|_| ())
}
property!(explores rs_p03_no_valid_slot_is_erased_before_a_commit, every_cut_recovers: EraseFirst);
property!(explores rs_p04_one_answer_after_a_cut, every_cut_recovers: ReturnEarly);
property!(explores rs_p05_a_clean_open_is_true, every_cut_recovers: NoBusy, TrustBusy, NoSeal, SealEarly);
property!(explores rs_p30a_no_stale_scan, every_cut_recovers: StaleScan);

fn p06(m: &[Mutant]) -> Check {
    let mut rig = Rig::new(shape(3, false, m));
    let top = rig.top_slot();
    // Not the next target, which is erased anyway.
    let other = (top + 2) % 3;
    // Unsealed top, and a slot whose cut erase reads blank today.
    let at = rig.shape.layout().seal() as usize;
    rig.flash.blocks[usize::from(top)].data[at..at + 4].fill(0xFF);
    let block = &mut rig.flash.blocks[usize::from(other)];
    block.ghost = true;
    block.torn.fill(true);
    ensure!(rig.open() == recovered(&[1]), "not recovered");
    ensure!(
        !rig.flash.blocks[usize::from(other)].unstable(),
        "a slot that read blank was not erased before sealing"
    );
    Ok(())
}
property!(rs_p06_recovery_erases_blank_looking_slots, p06: SkipBlankE2);

fn p07(m: &[Mutant]) -> Check {
    let mut rig = Rig::blank(shape(3, false, m));
    // Generation 5 belongs in slot 2.
    put(&mut rig, 1, 5, &[9], Left::Set, Left::Set);
    ensure!(
        rig.open() == Seen::Corrupt,
        "a misplaced record was accepted"
    );
    Ok(())
}
property!(rs_p07_generation_locks_position, p07: NoPositionCheck);

fn p08(m: &[Mutant]) -> Check {
    let mut rig = Rig::new(shape(3, false, m));
    let (_, _, cuts) = rig.calls_of(|s| {
        let _ = s.write(&[2], W);
    });
    let layout = rig.shape.layout();
    let commit = layout.commit() as usize;
    for cut in cuts {
        for (i, block) in cut.iter().enumerate() {
            let set = !block.torn[commit / 4] && block.data[commit] == layout.mark_byte(0);
            ensure!(
                !set || rig.shape.holds_record(block, i as u8).is_some(),
                "COMMIT set over an incomplete body"
            );
        }
    }
    Ok(())
}
property!(rs_p08_commit_comes_after_the_body, p08: CommitFirst);

/// Under one bad call of each kind at every call of a write: a `Committed`
/// write is what a later open returns, and a `Failed` one never appears.
fn honest_write(m: &[Mutant]) -> Check {
    let mut rig = Rig::new(shape(3, false, m));
    let image = rig.flash.blocks.clone();
    let (from, to, _) = rig.calls_of(|s| {
        let _ = s.write(&[2], W);
    });
    for fault in [
        Fault::Ignored,
        HARD,
        Fault::Fail(FlashError::Timeout),
        Fault::Fail(FlashError::Disconnected),
    ] {
        for at in from..to {
            rig.flash.blocks = image.clone();
            rig.cycle();
            rig.fault(at, fault);
            let (result, again) = rig.with(|s| {
                s.open(W);
                (s.write(&[2], W), s.current().map(Vec::from))
            });
            let after = rig.open();
            let value = match &after {
                Seen::Current { record, .. } => Some(record.clone()),
                _ => None,
            };
            match result {
                Ok(_) => ensure!(
                    value.as_deref() == Some(&[2]),
                    "{fault:?} at {at}: committed, then {after:?}"
                ),
                Err(WriteError::Failed(_)) => {
                    ensure!(
                        value.as_deref() == Some(&[1]),
                        "{fault:?} at {at}: failed, then {after:?}"
                    );
                    ensure!(again.as_deref() == Some(&[1]), "the handle lost the record");
                }
                Err(WriteError::Unknown) => ensure!(
                    value.as_deref() == Some(&[1]) || value.as_deref() == Some(&[2]),
                    "{fault:?} at {at}: unknown, then {after:?}"
                ),
                other => return Err(format!("{other:?}")),
            }
        }
    }
    Ok(())
}
property!(rs_p09_committed_means_read_back, honest_write: SkipVerify);
property!(rs_p10a_failed_only_after_the_target_is_erased, honest_write: NoFailAErase);
property!(rs_p36_an_error_stops_the_procedure, honest_write: IgnoreErrors);

/// A commit that fails, with the source unreadable from then on, is
/// `Unknown`: it may not be reported rolled back. The first write on the
/// handle fails too, so that the BUSY pair is complete and the second write's
/// first program is its own record.
fn p10(m: &[Mutant]) -> Check {
    let mut rig = Rig::new(shape(3, false, m));
    let source = u16::from(rig.top_slot());
    // The last call whose failure rolls a write back is in the commit, long
    // after the pair.
    let (from, to, _) = rig.calls_of(|s| {
        let _ = s.write(&[2], W);
    });
    let at = (from..to)
        .rev()
        .find(|&at| {
            rig.flash.blocks = Search::initial(rig.shape);
            rig.cycle();
            rig.fault(at, HARD);
            let result = rig.with(|s| {
                s.open(W);
                s.write(&[2], W)
            });
            matches!(result, Err(WriteError::Failed(_)))
        })
        .expect("a fault that rolls back");
    let mut fired = 0;
    for next in 0..40 {
        rig.flash.blocks = Search::initial(rig.shape);
        rig.cycle();
        rig.fault(at, HARD);
        let (result, programmed) = rig.with(|s| {
            s.open(W);
            let first = s.write(&[2], W);
            assert!(matches!(first, Err(WriteError::Failed(_))), "{first:?}");
            let (programs, call) = s.io(|f| {
                f.faults.insert(f.calls + next, HARD);
                f.unreadable_from = Some((f.calls + next + 1, source));
                (f.programs, f.calls + next)
            });
            let result = s.write(&[3], W);
            (result, s.io(|f| f.programs > programs && f.calls > call))
        });
        rig.flash.unreadable.clear();
        rig.flash.unreadable_from = None;
        rig.flash.faults.clear();
        if programmed {
            fired += 1;
            ensure!(
                !matches!(result, Err(WriteError::Failed(_))),
                "call {next}: {result:?} without reading the source"
            );
        }
    }
    ensure!(fired > 0, "the scripted fault never fired");
    Ok(())
}
property!(rs_p10b_failed_only_after_the_source_is_read, p10: NoSourceReread);
property!(rs_p11_a_failed_commit_spares_the_source, honest_write: FailAErasesSource);

fn p12(m: &[Mutant]) -> Check {
    let mut rig = Rig::new(shape(3, false, m));
    ensure!(rig.write(&[2]) == Ok(SEALED), "write");
    ensure!(rig.records() == 1, "an earlier record is at rest");
    rig.damage(rig.top_slot(), 17);
    let after = rig.open();
    ensure!(
        after == Seen::Corrupt,
        "an earlier record returned: {after:?}"
    );
    Ok(())
}
property!(rs_p12_no_earlier_record_at_rest, p12: KeepSecond);
property!(rs_p13_no_return_of_an_earlier_record, p12: KeepSecond);

fn p14(m: &[Mutant]) -> Check {
    let mut rig = Rig::new(shape(4, true, m));
    ensure!(rig.write(&[2]) == Ok(SEALED), "write 2");
    ensure!(rig.write(&[3]) == Ok(SEALED), "write 3");
    ensure!(rig.records() == 2, "no fallback");
    rig.damage(rig.top_slot(), 17);
    let after = rig.open();
    ensure!(after == recovered(&[2]), "{after:?}");
    Ok(())
}
property!(
    rs_p14_the_fallback_is_one_write_old,
    p14: FallbackSecondHighest,
    NoRecovered,
    KeepOldFallback
);

fn p15(m: &[Mutant]) -> Check {
    let mut rig = Rig::blank(shape(3, false, m));
    ensure!(rig.open() == Seen::Unformatted, "blank read as something");
    Ok(())
}
property!(rs_p15_blank_is_never_empty, p15: BlankAsEmpty);

fn p16(m: &[Mutant]) -> Check {
    let mut rig = Rig::new(shape(3, false, m));
    let top = u16::from(rig.top_slot());
    rig.flash.unreadable.insert(top);
    let after = rig.open();
    ensure!(after == Seen::Unknown, "a failed read gave {after:?}");
    ensure!(rig.flash.erases == 0, "erased an unreadable store");
    rig.flash.unreadable.clear();
    ensure!(rig.open() == current(&[1]), "no recovery once reads work");
    Ok(())
}
property!(rs_p16_a_failed_read_is_not_blank_or_corrupt, p16: ReadFailAsInvalid);

fn p18(m: &[Mutant]) -> Check {
    search_format(shape(3, false, m), 3, 5)?;
    let mut rig = Rig::new(shape(3, false, m));
    let refused = rig.with(|s| s.format(W));
    ensure!(
        refused == Err(FormatError::HasRecord),
        "formatted a store with a record"
    );
    Ok(())
}
property!(explores rs_p18_format_is_repeatable_under_cuts, p18: FmtWriteFirst);

fn p19(m: &[Mutant]) -> Check {
    let mut rig = Rig::new(shape(4, true, m));
    let (_, _, cuts) = rig.calls_of(|s| {
        let _ = s.reset(W);
    });
    for cut in cuts {
        let mut after = Rig::blank(rig.shape);
        after.flash.blocks = cut;
        let seen = after.open();
        ensure!(
            matches!(&seen, Seen::Current { record, .. } if record.is_empty() || record == &[1]),
            "a cut reset left {seen:?}"
        );
    }
    let result = rig.with(|s| {
        s.open(W);
        s.reset(W)
    });
    ensure!(result == Ok(SEALED), "reset: {result:?}");
    ensure!(rig.records() == 1, "a record survived the reset");
    ensure!(rig.open() == current(&[]), "not empty");
    Ok(())
}
property!(rs_p19_reset_leaves_nothing_behind, p19: ResetKeeps);

fn p20(m: &[Mutant]) -> Check {
    let mut rig = Rig::new(shape(5, false, m));
    ensure!(rig.open() == current(&[1]), "open");
    ensure!(
        rig.flash.programs == 0 && rig.flash.erases == 0,
        "a clean open wrote"
    );
    let before = rig.flash.erases;
    ensure!(rig.write(&[2]) == Ok(SEALED), "write");
    ensure!(rig.flash.erases - before <= 5, "too many erases");
    Ok(())
}
property!(rs_p20_a_clean_open_is_read_only, p20: ScrubAlways);

fn p21(m: &[Mutant]) -> Check {
    let mut rig = Rig::blank(shape(3, false, m));
    // u64::MAX is divisible by 3, so it lives in slot 0.
    put(&mut rig, 0, u64::MAX, &[7], Left::Set, Left::Set);
    let result = rig.write(&[8]);
    ensure!(result == Err(WriteError::Full), "{result:?}");
    ensure!(
        rig.flash.programs == 0 && rig.flash.erases == 0,
        "touched flash"
    );
    ensure!(rig.open() == current(&[7]), "the record is gone");
    Ok(())
}
property!(rs_p21_generations_never_wrap, p21: WrapGen);

// ----- the counter region ---------------------------------------------------

fn counter_config() -> CounterConfig {
    CounterConfig {
        slots: 5,
        blocks_per_slot: 1,
        block: 10,
        limit: 1000,
    }
}

/// A provisioned region with first ceiling 0.
fn counter_rig(m: &[Mutant]) -> Rig {
    let mut shape = counter_shape(5);
    shape.mutants = shape.with(m).mutants;
    let mut rig = Rig::blank(shape);
    let clean = Shape {
        mutants: 0,
        ..shape
    };
    let mut work = [0; 256];
    let mut store = clean.open_store(&mut rig.flash, &mut work);
    store.format(W).unwrap();
    store.write(&counter_config().record(0), W).unwrap();
    drop(store);
    rig
}

fn region<T>(rig: &mut Rig, body: impl FnOnce(&mut CounterRegion<'_, &mut FakeFlash>) -> T) -> T {
    let mut work = [0; 256];
    let store = rig.shape.open_store(&mut rig.flash, &mut work);
    let mut region = CounterRegion::over(store, counter_config());
    body(&mut region)
}

fn p22(m: &[Mutant]) -> Check {
    let mut rig = counter_rig(m);
    rig.cycle();
    let (from, to) = region(&mut rig, |r| {
        r.open(W).unwrap();
        r.load(W).unwrap();
        let from = r.store.io(|f| f.calls);
        r.compare_and_store(10, 20, W).unwrap();
        (from, r.store.io(|f| f.calls))
    });
    let mut refused = 0;
    for at in from..to {
        let mut rig = counter_rig(m);
        rig.cycle();
        rig.fault(at, HARD);
        let stored = region(&mut rig, |r| {
            r.open(W).unwrap();
            r.load(W).unwrap();
            r.compare_and_store(10, 20, W)
        });
        if stored.is_ok() {
            rig.cycle();
            let ceiling = region(&mut rig, |r| {
                r.open(W)?;
                r.load(W)
            });
            ensure!(
                ceiling.is_ok_and(|c| c >= 30),
                "a value was used before its commit: {ceiling:?}"
            );
        } else {
            refused += 1;
        }
    }
    ensure!(refused > 0, "no fault fired");
    Ok(())
}
property!(rs_p22_values_follow_the_commit, p22: UseBeforeCommit);

fn p23(m: &[Mutant]) -> Check {
    let mut shape = counter_shape(4);
    shape.mutants = shape.with(m).mutants;
    search_counter(shape, bounds(1, 4, 1, 1)).map(|_| ())
}

#[test]
#[cfg_attr(debug_assertions, ignore = "explorer: run in release")]
fn rs_p23_no_counter_value_twice() {
    p23(&[]).unwrap();
    // Either defence alone holds; a cipher is not left with one.
    p23(&[Mutant::RaiseOnDoubtOnly]).unwrap();
    p23(&[Mutant::NoDoubt]).unwrap();
    assert!(p23(&[Mutant::RaiseOnDoubtOnly, Mutant::NoDoubt]).is_err());
    assert!(p23(&[Mutant::AlwaysA]).is_err());
}

fn p25(m: &[Mutant]) -> Check {
    for formatted in [false, true] {
        let mut shape = counter_shape(5);
        shape.mutants = shape.with(m).mutants;
        let mut rig = Rig::blank(shape);
        if formatted {
            let mut work = [0; 256];
            rig.shape
                .open_store(&mut rig.flash, &mut work)
                .format(W)
                .map_err(text)?;
        }
        rig.cycle();
        let got = region(&mut rig, |r| {
            r.open(W)?;
            r.load(W)
        });
        ensure!(got == Err(CounterError::NotProvisioned), "gave {got:?}");
    }
    Ok(())
}
property!(rs_p25_no_counter_from_nothing, p25: EmptyAsZero);

fn p26(m: &[Mutant]) -> Check {
    let mut rig = counter_rig(m);
    region(&mut rig, |r| {
        r.open(W).map_err(text)?;
        let first = r.load(W).map_err(text)?;
        let before = r.store.io(|f| f.programs);
        let second = r.load(W).map_err(text)?;
        ensure!(first == 10 && second == 10, "loads {first} {second}");
        ensure!(r.store.io(|f| f.programs) == before, "a second raise");
        Ok(())
    })
}
property!(rs_p26_one_raise_per_open, p26: Load2);

fn p27(m: &[Mutant]) -> Check {
    let mut rig = counter_rig(m);
    region(&mut rig, |r| {
        r.open(W).map_err(text)?;
        ensure!(r.load(W) == Ok(10), "load");
        for (expected, new) in [(10, 19), (10, 21), (10, 30), (0, 10), (10, 10), (10, 5)] {
            let got = r.compare_and_store(expected, new, W);
            ensure!(
                got == Err(CounterError::Refused),
                "{expected}->{new}: {got:?}"
            );
        }
        r.compare_and_store(10, 20, W).map_err(text)
    })
}
property!(rs_p27_every_write_raises_by_exactly_r, p27: BigR, AlwaysA);

fn p28(m: &[Mutant]) -> Check {
    let mut rig = Rig::new(shape(3, false, m));
    let at = rig.shape.layout().seal() as usize;
    let top = usize::from(rig.top_slot());
    rig.flash.blocks[top].data[at..at + 4].fill(0xFF);
    ensure!(rig.open() == recovered(&[1]), "not recovered");
    // Again, cleanly: the flag is in the record.
    ensure!(rig.open() == recovered(&[1]), "the duty to charge was lost");
    ensure!(rig.write(&[2]) == Ok(SEALED), "write");
    ensure!(
        rig.open() == current(&[2]),
        "a caller's write clears the flag"
    );
    Ok(())
}
property!(rs_p28_the_doubt_flag_survives, p28: ScrubCopiesDoubt);

/// Charges a one-byte count.
fn charge(old: &[u8], new: &mut [u8]) -> Option<usize> {
    new[0] = old.first().copied().unwrap_or(0).saturating_add(1);
    Some(1)
}

fn p29(m: &[Mutant]) -> Check {
    let mut rig = Rig::new(shape(4, true, m));
    ensure!(rig.write(&[2]) == Ok(SEALED), "write");
    ensure!(rig.write(&[3]) == Ok(SEALED), "write");
    rig.damage(rig.top_slot(), 17);
    rig.cycle();
    let got = rig.with(|s| {
        let mut spare = [0; 8];
        open_attempts(s, &mut spare, W, &mut charge).map(|()| s.current().map(Vec::from))
    });
    ensure!(
        got == Ok(Some([3].to_vec())),
        "not charged before open: {got:?}"
    );
    ensure!(rig.open() == current(&[3]), "the charge is not on flash");
    Ok(())
}
property!(rs_p29_attempts_are_charged_before_the_store_is_open, p29: DeferCharge);

// ----- the replay table -----------------------------------------------------

const A: [u8; 8] = [1; 8];
const B: [u8; 8] = [2; 8];

fn key(n: u8) -> KeyRef {
    KeyRef {
        id: n,
        check: [n; 8],
    }
}

type Table<'a> = ReplayStore<'a, &'a mut FakeFlash, 2, 1>;

fn replay_rig(m: &[Mutant]) -> Rig {
    let mut shape = replay_shape(3);
    shape.mutants = shape.with(m).mutants;
    let mut rig = Rig::blank(shape);
    let clean = Shape {
        mutants: 0,
        ..shape
    };
    let mut work = [0; 512];
    let mut store = clean.open_store(&mut rig.flash, &mut work);
    store.format(W).unwrap();
    store.write(&empty_record(), W).unwrap();
    drop(store);
    rig
}

/// A power cycle, then the body on an opened table.
fn table<T>(rig: &mut Rig, body: impl FnOnce(&mut Table<'_>) -> T) -> T {
    rig.cycle();
    let mut work = [0; 512];
    let mut encode = [0; 128];
    let store = rig.shape.open_store(&mut rig.flash, &mut work);
    let mut table = ReplayStore::over(store, 0, &mut encode).unwrap();
    table.open(W).unwrap();
    let out = body(&mut table);
    drop(table);
    out
}

fn p30_p31(m: &[Mutant]) -> Check {
    let mut rig = replay_rig(m);
    let result = table(&mut rig, |t| {
        t.admit(A, key(1), 5, W).map_err(text)?;
        // The slot the old table sits in will not erase: `sealed: false`.
        let old = t
            .store
            .io(|f| (0..3u16).find(|&b| f.blocks[usize::from(b)].data[0] == b'R'));
        t.store.io(|f| f.stuck.insert(old.expect("a table")));
        Ok::<_, String>(t.accept(A, key(1), 9, W))
    })?;
    ensure!(
        result == Err(ReplayError::NotCommitted),
        "delivered unsealed: {result:?}"
    );
    Ok(())
}
property!(rs_p30_nothing_is_delivered_unsealed, p30_p31: DeliverUnsealed);
property!(rs_p31_sealed_means_every_erase_verified, p30_p31: SealAfterFailedE2);

fn p32(m: &[Mutant]) -> Check {
    let shape = shape(3, false, m);
    let mut rig = Rig::new(shape);
    let stuck = u16::from(rig.top_slot());
    rig.cycle();
    rig.with(|s| {
        s.open(W);
        ensure!(s.write(&[2], W) == Ok(SEALED), "first write");
        ensure!(s.write(&[3], W) == Ok(SEALED), "second write");
        ensure!(s.current() == Some(&[3][..]), "current");
        // Each write is one generation on: a stale scan would reuse one.
        let shape_ = shape;
        let newest = s.io(|f| shape_.records(&f.blocks).iter().map(|r| r.1).max());
        ensure!(newest == Some(4), "generation {newest:?}");
        let top = s.io(|f| (0..3u16).find(|&b| f.blocks[usize::from(b)].data.get(17) == Some(&3)));
        s.io(|f| f.stuck.insert(top.unwrap_or(stuck)));
        let unsealed = s.write(&[4], W);
        ensure!(unsealed == Ok(UNSEALED), "{unsealed:?}");
        let calls = s.io(|f| f.calls);
        ensure!(s.write(&[5], W) == Err(WriteError::Closed), "not closed");
        ensure!(s.io(|f| f.calls) == calls, "a closed handle touched flash");
        Ok(())
    })
}
property!(rs_p32_the_handle_keeps_a_true_picture, p32: StaleScan, NoClose);

fn p33(m: &[Mutant]) -> Check {
    search_brownout(shape(3, false, m), 40).map(|_| ())
}
property!(explores rs_p33_a_completed_pair_is_not_spent_again, p33: NoAck);

fn p34(m: &[Mutant]) -> Check {
    Search::run(shape(4, true, m), bounds(3, 6, 4, 0)).map(|_| ())
}
property!(explores rs_p34_a_forced_reset_never_goes_back, p34: FormatUnknown);

fn p35(m: &[Mutant]) -> Check {
    // A flipped payload bit: the CRC catches it.
    let mut rig = Rig::new(shape(3, false, m));
    rig.damage(rig.top_slot(), 17);
    ensure!(rig.open() == Seen::Corrupt, "a bad CRC was accepted");
    // A half-written COMMIT is not set; a half-written SEAL is not sealed.
    for (commit, seal) in [(true, false), (false, true)] {
        let mut rig = Rig::blank(shape(3, false, m));
        put(&mut rig, 1, 1, &[1], Left::Set, Left::Set);
        let layout = rig.shape.layout();
        let at = if commit {
            layout.commit()
        } else {
            layout.seal()
        } as usize;
        rig.flash.blocks[1].data[at] = 0x00;
        let after = rig.open();
        if commit {
            ensure!(after == Seen::Corrupt, "torn COMMIT accepted: {after:?}");
        } else {
            ensure!(after == recovered(&[1]), "torn SEAL trusted: {after:?}");
        }
        let _ = seal;
    }
    Ok(())
}
property!(rs_p35_only_exact_marks_and_checksums, p35: NoCrc, TornMarkIsSet);

/// SEAL and a strike that read differently on the two reads of one scan.
fn p37(m: &[Mutant]) -> Check {
    let mut rig = Rig::blank(shape(3, false, m));
    put(&mut rig, 1, 1, &[1], Left::Set, Left::Torn);
    rig.cycle();
    let seal = rig.shape.layout().seal() / 4;
    rig.flash
        .plan
        .units
        .insert((1, seal), [View::Stored, View::Erased]);
    let after = rig.with(|s| seen(s.open(W)));
    ensure!(after == recovered(&[1]), "a flickering mark gave {after:?}");
    Ok(())
}
property!(rs_p37_a_flickering_mark_spares_the_record, p37: WholeSlot);

fn p38(m: &[Mutant]) -> Check {
    let mut rig = replay_rig(m);
    table(&mut rig, |t| {
        t.admit(A, key(1), 5, W).map_err(text)?;
        t.admit(B, key(2), 7, W).map_err(text)?;
        t.accept(A, key(1), 6, W).map_err(text)?;
        ensure!(t.highest(B, key(2)) == Some(7), "B vanished in memory");
        // A retirement that fails leaves the ceiling in force.
        t.store.io(|f| {
            let at = f.calls;
            (0..60).for_each(|k| {
                f.faults.insert(at + k, HARD);
            });
        });
        ensure!(
            t.retire(key(2), W) == Err(ReplayError::NotCommitted),
            "retired"
        );
        ensure!(t.highest(B, key(2)) == Some(7), "ceiling dropped early");
        Ok(())
    })?;
    table(&mut rig, |t| {
        ensure!(t.highest(B, key(2)) == Some(7), "B vanished on flash");
        ensure!(
            t.accept(B, key(2), 7, W) == Err(ReplayError::Replayed),
            "replayed"
        );
        Ok(())
    })
}
property!(rs_p38_entries_leave_only_by_retirement, p38: RaiseDropsOthers, DropBeforeCommit);

fn p39(m: &[Mutant]) -> Check {
    let mut rig = replay_rig(m);
    table(&mut rig, |t| {
        let got = t.accept(A, key(1), 5, W);
        ensure!(got == Err(ReplayError::NoEntry), "no entry, yet {got:?}");
        t.admit(A, key(1), 5, W).map_err(text)?;
        // Installing the same key again keeps its entry.
        t.accept(A, key(1), 9, W).map_err(text)?;
        let got = t.admit(
            A,
            KeyRef {
                id: 9,
                check: [1; 8],
            },
            0,
            W,
        );
        ensure!(got == Err(ReplayError::Exists), "a fresh entry: {got:?}");
        ensure!(t.highest(A, key(1)) == Some(9), "the ceiling moved");
        // Admission that cannot commit delivers nothing.
        t.store.io(|f| f.faults.insert(f.calls + 3, HARD));
        let got = t.admit(B, key(2), 3, W);
        ensure!(
            got == Err(ReplayError::NotCommitted),
            "delivered first: {got:?}"
        );
        Ok(())
    })?;
    table(&mut rig, |t| {
        t.retire(key(1), W).map_err(text)?;
        let got = t.admit(A, key(1), 100, W);
        ensure!(
            got == Err(ReplayError::Retired),
            "admitted under a retired key: {got:?}"
        );
        ensure!(
            t.accept(A, key(1), 100, W) == Err(ReplayError::Retired),
            "accepted"
        );
        Ok(())
    })?;
    table(&mut rig, |t| {
        let got = t.admit(A, key(1), 100, W);
        ensure!(
            got == Err(ReplayError::Retired),
            "the retirement was not recorded: {got:?}"
        );
        Ok(())
    })
}
property!(rs_p39_only_admission_makes_an_entry,
    p39: AbsentIsNew, AdmitRetired, DeliverBeforeAdmit, RemoveWithoutRecord, ReinstallIsFresh);

fn p40(m: &[Mutant]) -> Check {
    // Formatted first: the replay table is where a mutant shows.
    for formatted in [true, false] {
        let mut shape = replay_shape(3);
        shape.mutants = shape.with(m).mutants;
        let mut rig = Rig::blank(shape);
        let mut work = [0; 512];
        if formatted {
            rig.shape
                .open_store(&mut rig.flash, &mut work)
                .format(W)
                .map_err(text)?;
        }
        rig.cycle();
        let mut encode = [0; 128];
        let store = rig.shape.open_store(&mut rig.flash, &mut work);
        let mut t: Table<'_> = ReplayStore::over(store, 0, &mut encode).map_err(text)?;
        let got = t.open(W);
        ensure!(got == Err(ReplayError::NotProvisioned), "gave {got:?}");
        ensure!(
            t.accept(A, key(1), 1, W) == Err(ReplayError::NotOpen),
            "delivered"
        );
        drop(t);
        ensure!(
            formatted || rig.flash.programs == 0,
            "firmware formatted the region"
        );
        let mut shape = counter_shape(5);
        shape.mutants = shape.with(m).mutants;
        let mut rig = Rig::blank(shape);
        rig.cycle();
        let opened = region(&mut rig, |r| r.open(W));
        ensure!(opened == Err(CounterError::NotProvisioned), "{opened:?}");
        ensure!(rig.flash.programs == 0, "firmware formatted the region");
    }
    Ok(())
}
property!(rs_p40_nothing_before_provisioning, p40: EmptyAsZero, FormatOnUnformatted);

// ----- the forced reset and the floor -----------------------------------------

/// A forced reset on a store whose only record has every BUSY pair torn: the
/// reset can put no mark on it (RAD02 6.4.6). Returns the store as each cut
/// leaves it, with the readings F4 and F5 then allow: the torn pairs read
/// clear and the slots the cut damaged read blank.
pub fn pairless_cuts(m: &[Mutant]) -> Vec<Rig> {
    let mut rig = Rig::blank(shape(3, false, m));
    put(&mut rig, 2, 2, &[1], Left::Set, Left::Set);
    let layout = rig.shape.layout();
    for pair in 0..layout.pairs {
        let at = layout.strike(pair) as usize;
        for k in 0..4 {
            rig.flash.blocks[2].data[at + k] = layout.mark_byte(k);
        }
        rig.flash.blocks[2].torn[at / 4] = true;
    }
    rig.cycle();
    let image = rig.flash.blocks.clone();
    rig.flash.cuts = Some(Vec::new());
    rig.with(|s| s.forced_reset(W))
        .expect("the uncut forced reset");
    let cuts = rig.flash.cuts.take().unwrap_or_default();
    assert!(cuts.len() > 1 && image != rig.flash.blocks);
    cuts.into_iter()
        .map(|cut| {
            let mut after = Rig::blank(rig.shape);
            after.flash.blocks = cut;
            after.flash.cuts = None;
            after.cycle();
            for pair in 0..layout.pairs {
                let unit = layout.strike(pair) / 4;
                after.flash.plan.units.insert((2, unit), [View::Erased; 2]);
            }
            for block in 0..2 {
                after.flash.plan.blank.insert(block, [true; 2]);
            }
            after
        })
        .collect()
}

/// The empty record is alone: every other slot reads blank and reliably so.
pub fn alone_at_rest(rig: &Rig) -> Check {
    let top = rig.top_slot();
    for (i, block) in (0..).zip(&rig.flash.blocks) {
        let blank = !block.unstable() && block.data.iter().all(|&b| b == 0xFF);
        ensure!(i == top || blank, "slot {i} still holds something");
    }
    Ok(())
}

/// How many attempts the tests' owner allows one request.
pub const ATTEMPTS: u8 = 4;

fn p41(m: &[Mutant]) -> Check {
    let mut unproven = 0;
    for mut rig in pairless_cuts(m) {
        let seen = rig.with(|s| seen(s.open(W)));
        let damaged = (0..2).any(|i| rig.flash.blocks[i].unstable());
        if seen == current(&[1]) && damaged {
            unproven += 1;
        }
        // Whatever is in the other slots is not a record older than the top.
        for (i, block) in (0..2).zip(&rig.flash.blocks) {
            let held = rig.shape.holds_record(block, i);
            ensure!(held.is_none_or(|g| g > 2), "slot {i} holds {held:?}");
        }
        let done = rig.with(|s| wipe(s, ATTEMPTS, W));
        ensure!(done == Ok(()), "not wiped: {done:?}");
        alone_at_rest(&rig)?;
        let after = rig.open();
        ensure!(after == current(&[]), "after the wipe: {after:?}");
    }
    ensure!(unproven > 0, "no cut gave a sealed answer over damage");

    // The other answers: `Unknown` takes a forced reset, a blank region a
    // format.
    for mut rig in [blocked(m), Rig::blank(shape(3, false, m))] {
        rig.cycle();
        ensure!(rig.with(|s| wipe(s, ATTEMPTS, W)) == Ok(()), "not wiped");
        alone_at_rest(&rig)?;
    }

    // Attempts are bounded, and an unsealed write is never "done": here the
    // old record's block never erases.
    let mut rig = Rig::new(shape(3, false, m));
    let old = rig.top_slot();
    rig.flash.stuck.insert(u16::from(old));
    rig.cycle();
    let done = rig.with(|s| wipe(s, ATTEMPTS, W));
    ensure!(done == Err(NotWiped), "reported {done:?}");
    let mut rig = Rig::new(shape(3, false, m));
    let calls = rig.flash.calls;
    ensure!(rig.with(|s| wipe(s, 0, W)) == Err(NotWiped), "no attempts");
    ensure!(rig.flash.calls == calls, "touched flash");
    Ok(())
}
property!(
    rs_p41_only_the_reset_s_own_seal_ends_a_wipe,
    p41: WipeTrustsSealed,
    WipeAcceptsUnsealed
);

fn p42(m: &[Mutant]) -> Check {
    let mut rig = Rig::new(shape(3, false, m));
    ensure!(rig.write(&[2]) == Ok(SEALED), "write 2");
    // The next write cannot erase the record it replaces.
    let old = rig.top_slot();
    rig.flash.stuck.insert(u16::from(old));
    let written = rig.write(&[3]);
    let floor = match written {
        Ok(w) if w == SEALED => 3,
        Ok(w) if w == UNSEALED => 2,
        other => return Err(format!("{other:?}")),
    };
    rig.damage(rig.top_slot(), 17);
    // The block erases again from here: the lost record is what is under test.
    rig.flash.stuck.clear();
    let after = rig.open();
    let older = matches!(&after, Seen::Current { record, .. } if record[..] < [floor][..]);
    ensure!(!older, "{after:?} is below the floor {floor}");
    ensure!(
        matches!(&after, Seen::Current { record, .. } if record[..] == [2]),
        "the record before an unsealed answer may return: {after:?}"
    );
    Ok(())
}
property!(rs_p42_only_a_sealed_answer_sets_a_floor, p42: UnsealedIsFloor);

/// RS-P42 for an open: it scrubs, cannot erase the older record, and answers
/// `sealed: false`. That answer is no floor.
fn p42_open(m: &[Mutant]) -> Check {
    // [2] was written and sealed; a write of [3] was cut before its SEAL.
    let mut rig = Rig::blank(shape(3, false, m));
    put(&mut rig, 2, 2, &[2], Left::Set, Left::Set);
    put(&mut rig, 0, 3, &[3], Left::Set, Left::Clear);
    rig.flash.stuck.insert(2);
    let floor = match rig.open() {
        Seen::Current {
            record,
            sealed: true,
            ..
        } if record == [3] => 3,
        Seen::Current {
            record,
            sealed: false,
            ..
        } if record == [3] => 2,
        other => return Err(format!("{other:?}")),
    };
    rig.flash.stuck.clear();
    rig.damage(rig.top_slot(), 17);
    let after = rig.open();
    let older = matches!(&after, Seen::Current { record, .. } if record[..] < [floor][..]);
    ensure!(!older, "{after:?} is below the floor {floor}");
    ensure!(
        matches!(&after, Seen::Current { record, .. } if record[..] == [2]),
        "the earlier record may return: {after:?}"
    );
    Ok(())
}
property!(rs_p42_an_unsealed_open_sets_no_floor, p42_open: UnsealedOpenIsSealed);

// ----- record bytes on the stack --------------------------------------------

/// A driver that fills reads with a marker, and on one call fills half the
/// buffer and then fails.
struct HalfRead {
    geometry: FlashGeometry,
    reads: u32,
    fail_on: u32,
    error: FlashError,
}

impl FlashRegion for HalfRead {
    fn geometry(&self) -> FlashGeometry {
        self.geometry
    }
    fn read(&mut self, _: u32, buf: &mut [u8], _: Wait) -> Result<(), FlashError> {
        self.reads += 1;
        if self.reads == self.fail_on {
            let half = buf.len() / 2;
            buf[..half].fill(0x5A);
            return Err(self.error);
        }
        buf.fill(0x5A);
        Ok(())
    }
    fn blank_check(&mut self, _: u32, _: u32, _: Wait) -> Result<bool, FlashError> {
        Ok(true)
    }
    fn program(&mut self, _: u32, _: &[u8], _: Wait) -> Result<(), FlashError> {
        Ok(())
    }
    fn erase(&mut self, _: u16, _: Wait) -> Result<(), FlashError> {
        Ok(())
    }
    fn sync(&mut self, _: Wait) -> Result<(), FlashError> {
        Ok(())
    }
}

fn wiped(m: &[Mutant]) -> Check {
    let shape = shape(3, false, m);
    let port = |fail_on, error| HalfRead {
        geometry: shape.geometry(),
        reads: 0,
        fail_on,
        error,
    };
    let clean = |buf: &[u8; CHUNK]| buf.iter().all(|&b| b == 0);
    let mut work = [0; 256];
    // The second read of a comparison fails part way, or the first one does.
    for fail_on in [1, 2] {
        let flash = port(fail_on, FlashError::Disconnected);
        let mut store = RotatingStore::with_pairs(flash, shape.config(), &mut work, shape.pairs)
            .map_err(text)?;
        store.mutants = shape.mutants;
        let mut again = [0x5A; CHUNK];
        let got = store.read_twice(0, 0, 16, &mut again, W);
        ensure!(got.is_err(), "the fault never fired");
        ensure!(clean(&again), "read {fail_on}: bytes left after the error");
    }
    // A read-back fails part way, or reads something else.
    for (fail_on, error) in [
        (1, FlashError::Hardware),
        (2, FlashError::Timeout),
        (0, FlashError::Hardware),
    ] {
        let flash = port(fail_on, error);
        let mut store = RotatingStore::with_pairs(flash, shape.config(), &mut work, shape.pairs)
            .map_err(text)?;
        store.mutants = shape.mutants;
        let mut back = [0x5A; CHUNK];
        let got = store.verify(0, 16, &mut back, W);
        ensure!(got.is_err(), "the fault never fired");
        ensure!(clean(&back), "read {fail_on}: bytes left after the error");
    }
    Ok(())
}
property!(record_bytes_are_wiped_on_error_paths, wiped: SkipWipeOnError);

#[test]
fn attempts_refusals() {
    let mut spare = [0; 8];
    let mut rig = Rig::new(shape(3, false, &[]));
    let got = rig.with(|s| open_attempts(s, &mut spare, W, &mut charge));
    assert_eq!(got, Err(AttemptsError::Config));
    let mut rig = Rig::blank(shape(4, true, &[]));
    let got = rig.with(|s| open_attempts(s, &mut spare, W, &mut charge));
    assert_eq!(got, Err(AttemptsError::Unformatted));
    rig.flash.blocks[0].data[0] = 0;
    let got = rig.with(|s| open_attempts(s, &mut spare, W, &mut charge));
    assert_eq!(got, Err(AttemptsError::Corrupt));
    let mut rig = Rig::new(shape(4, true, &[]));
    rig.flash.unreadable.extend(0..4);
    let got = rig.with(|s| open_attempts(s, &mut spare, W, &mut charge));
    assert_eq!(got, Err(AttemptsError::Unknown));
    // A recovered record that cannot be charged leaves the store shut.
    let mut rig = Rig::new(shape(4, true, &[]));
    rig.damage(rig.top_slot(), 17);
    let got = rig.with(|s| open_attempts(s, &mut spare, W, &mut |_, _| None));
    assert_eq!(got, Err(AttemptsError::Charge));
    // And the duty is still there on the next open.
    let got = rig.with(|s| open_attempts(s, &mut spare, W, &mut charge));
    assert_eq!(got, Ok(()));
}
