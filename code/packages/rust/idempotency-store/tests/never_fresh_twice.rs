//! The point of the crate, under combined faults: **no request is told `Fresh`
//! twice**, so no effect runs twice.
//!
//! A caller asks for the same three requests in every process. It runs the
//! effect only on `Fresh` and never abandons, so two `Fresh` answers for one
//! key would be two effects. Every other answer (`InProgress`, `Replay`,
//! `Held`) tells it, visibly, not to.
//!
//! * The first process dies at every medium call (before, after, or with a
//!   torn append).
//! * The second process still sees the unsynced bytes (a process crash is not
//!   a power cut) and then loses power, or dies, at every one of its calls.
//! * A third process looks at what is left.
//! * After a single fault, every used byte is also rotted in turn, and the log
//!   salvaged if it is refused.

use fault_plan::FaultPlan;
use idempotency_store::{Begin, Fingerprint, Key, Note, Outcome, Retention, Store};
use record_log::{
    FaultyMedium, Geometry, Log, LogLimits, LogMedium, MediumEffect, MediumOp, MemoryMedium,
};

const GEOMETRY: Geometry = Geometry {
    segments: 7,
    segment_bytes: 1024,
    erased: 0xFF,
    write_unit: 1,
};
const LIMITS: LogLimits = LogLimits {
    max_record: 400,
    reserve_segments: 3,
};
const RETENTION: Retention = Retention {
    max_entries: 4,
    max_completed: 4,
    max_age: None,
    min_age: None,
};
const FP: Fingerprint = Fingerprint([1; 32]);
const OPS: [MediumOp; 4] = [
    MediumOp::Read,
    MediumOp::Append,
    MediumOp::Sync,
    MediumOp::Erase,
];
const EFFECTS: [MediumEffect; 5] = [
    MediumEffect::CrashBefore,
    MediumEffect::CrashAfter,
    MediumEffect::LoseUnsynced,
    MediumEffect::TornAppend { keep: 9 },
    MediumEffect::TornAppend { keep: 1000 },
];

/// How often each key was told `Fresh`.
type Grants = [u32; 3];

fn key(n: usize) -> Key {
    Key::new(&[b'k', n as u8]).unwrap()
}

/// One process: open, ask for each request, finish what was granted, compact
/// in the middle. Stops at the first error, as a crashed caller would.
fn process<M: LogMedium>(medium: M, grants: &mut Grants) {
    let Ok(mut store) = Store::open(medium, LIMITS, RETENTION) else {
        return;
    };
    for (n, granted) in grants.iter_mut().enumerate() {
        match store.begin(&key(n), &FP, Note::empty()) {
            Ok(Begin::Fresh) => {
                *granted += 1;
                // The effect runs here, once.
                if n != 1
                    && store
                        .complete(&key(n), &FP, Outcome::empty(), None)
                        .is_err()
                {
                    return;
                }
            }
            Ok(_) => {}
            Err(_) => return,
        }
        if n == 1 && store.compact().is_err() {
            return;
        }
    }
}

/// Every fault `(op, skip, effect)` that `run` can meet. `run` reports whether
/// the fault it was given fired.
fn every_fault(run: &mut dyn FnMut(MediumOp, u32, MediumEffect) -> bool) {
    for effect in EFFECTS {
        for op in OPS {
            if matches!(effect, MediumEffect::TornAppend { .. }) && op != MediumOp::Append {
                continue;
            }
            for skip in 0.. {
                if !run(op, skip, effect) {
                    break;
                }
            }
        }
    }
}

/// The first process, on an empty medium, under one fault. `None` if there is
/// no such call.
fn first_process(op: MediumOp, skip: u32, effect: MediumEffect) -> Option<(FaultyMedium, Grants)> {
    let mut faults = FaultPlan::new();
    faults.queue_after(op, skip, effect);
    let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), faults);
    let mut grants = [0; 3];
    process(&mut medium, &mut grants);
    (medium.faults().pending() == 0).then_some((medium, grants))
}

fn once(grants: Grants, what: &str) {
    assert!(grants.iter().all(|&g| g <= 1), "{what}: {grants:?}");
}

#[test]
fn a_process_crash_then_a_power_cut_never_grants_twice() {
    let mut cases = 0;
    every_fault(&mut |op, skip, effect| {
        if first_process(op, skip, effect).is_none() {
            return false;
        }
        every_fault(&mut |later_op, later, later_effect| {
            let Some((first, mut grants)) = first_process(op, skip, effect) else {
                return false;
            };
            let mut faults = FaultPlan::new();
            faults.queue_after(later_op, later, later_effect);
            // `restart` keeps the unsynced bytes visible.
            let mut second = first.restart(faults);
            process(&mut second, &mut grants);
            let fired = second.faults().pending() == 0;
            // Power is cut: what was never synced is gone.
            let mut left = second.reboot_keeping(&mut |_| false);
            process(&mut left, &mut grants);
            once(
                grants,
                &format!("{op:?} {skip} {effect:?} then {later_op:?} {later} {later_effect:?}"),
            );
            cases += 1;
            fired
        });
        true
    });
    assert!(cases > 1_000, "{cases}");
}

#[test]
fn rot_after_recovery_never_grants_twice() {
    let (mut refused, mut salvaged) = (0, 0);
    every_fault(&mut |op, skip, effect| {
        let Some((first, mut grants)) = first_process(op, skip, effect) else {
            return false;
        };
        let mut recovered = first.reboot();
        process(&mut recovered, &mut grants);
        once(grants, &format!("{op:?} {skip} {effect:?}"));
        for segment in 0..GEOMETRY.segments {
            let used = recovered.segment(segment).iter().rposition(|&b| b != 0xFF);
            for offset in 0..used.map_or(0, |u| u as u32 + 1) {
                let mut rotted = recovered.clone();
                rotted.flip_bit(segment, offset, (offset % 8) as u8);
                let mut grants = grants;
                if Store::open(&mut rotted.clone(), LIMITS, RETENTION).is_err() {
                    refused += 1;
                    if Log::open_salvage(&mut rotted, LIMITS, &mut |_, _| {}).is_ok() {
                        salvaged += 1;
                    }
                }
                process(&mut rotted, &mut grants);
                once(
                    grants,
                    &format!("{op:?} {skip} {effect:?}, rot {segment}:{offset}"),
                );
            }
        }
        true
    });
    assert!(refused > 0 && salvaged > 0, "{refused} {salvaged}");
}
