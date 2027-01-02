//! DQ00: `open` keeps reporting [`Tail::Torn`] until a record has been
//! appended after the discard.
//!
//! A user that guards an irreversible effect answers `Torn` by making a hold
//! durable. A crash can strike before that hold lands, so the warning must
//! still be there afterwards: each test injects a second fault between the
//! discard and the hold, and checks the next `open`.

mod common;

use common::LIMITS;
use fault_plan::FaultPlan;
use record_log::{
    FaultyMedium, Geometry, Log, LogError, MediumEffect, MediumError, MediumOp, MemoryMedium,
    Position, RecordReader, SnapshotSource, Tail,
};

type Error = LogError<MediumError>;

const GEOMETRY: Geometry = Geometry {
    segments: 6,
    ..common::GEOMETRY
};

/// An empty snapshot.
struct Nothing;

impl SnapshotSource<MediumError> for Nothing {
    fn next(
        &mut self,
        _old: &mut dyn RecordReader<MediumError>,
        _out: &mut Vec<u8>,
    ) -> Result<bool, Error> {
        Ok(false)
    }

    fn placed(&mut self, _at: Position) {}
}

fn tail(medium: &mut MemoryMedium) -> Tail {
    let (_, recovery) = Log::open(medium, LIMITS, &mut |_, _| {}).expect("never corrupt");
    recovery.tail
}

/// One acknowledged record, then an append torn after `keep` bytes.
fn torn_log(keep: u32) -> MemoryMedium {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    log.append(b"acknowledged").unwrap();
    drop(log);
    let mut faults = FaultPlan::new();
    faults.queue(MediumOp::Append, MediumEffect::TornAppend { keep });
    let mut faulty = FaultyMedium::new(medium, faults);
    let (mut log, _) = Log::open(&mut faulty, LIMITS, &mut |_, _| {}).unwrap();
    assert!(log.append(b"interrupted").is_err());
    drop(log);
    faulty.reboot()
}

/// Opens `medium`, appends the hold with the fault at call `skip` of `op`, and
/// restarts. `None` if the fault never fired.
fn hold_under_fault(
    medium: &MemoryMedium,
    (op, skip, effect): (MediumOp, u32, MediumEffect),
) -> Option<(bool, MemoryMedium)> {
    let mut faults = FaultPlan::new();
    faults.queue_after(op, skip, effect);
    let mut faulty = FaultyMedium::new(medium.clone(), faults);
    let acked = match Log::open(&mut faulty, LIMITS, &mut |_, _| {}) {
        Ok((mut log, _)) => log.append(b"hold").is_ok(),
        Err(_) => false,
    };
    (faulty.faults().pending() == 0).then(|| (acked, faulty.reboot()))
}

const EFFECTS: [MediumEffect; 5] = [
    MediumEffect::CrashBefore,
    MediumEffect::CrashAfter,
    MediumEffect::LoseUnsynced,
    MediumEffect::TornAppend { keep: 3 },
    MediumEffect::SyncError,
];

const OPS: [MediumOp; 4] = [
    MediumOp::Read,
    MediumOp::Append,
    MediumOp::Sync,
    MediumOp::Erase,
];

/// The crash between the new segment's header and the hold record, and every
/// other one: while the hold is not on the medium, the log is still torn.
#[test]
fn a_crash_before_the_hold_is_durable_keeps_the_warning() {
    let torn = torn_log(7);
    let mut warned = 0;
    for effect in EFFECTS {
        for op in OPS {
            if matches!(effect, MediumEffect::TornAppend { .. }) && op != MediumOp::Append
                || effect == MediumEffect::SyncError && op != MediumOp::Sync
            {
                continue;
            }
            for skip in 0.. {
                let Some((acked, mut left)) = hold_under_fault(&torn, (op, skip, effect)) else {
                    break;
                };
                let mut entries = 0;
                let (_, recovery) =
                    Log::open(&mut left.clone(), LIMITS, &mut |_, _| entries += 1).unwrap();
                if entries == 1 {
                    assert!(!acked);
                    assert_eq!(recovery.tail, Tail::Torn, "{op:?} {skip} {effect:?}");
                    // And it stays, however often the log is reopened.
                    assert_eq!(tail(&mut left), Tail::Torn);
                    assert_eq!(tail(&mut left), Tail::Torn);
                    warned += 1;
                }
                // Recovery: the hold lands and the warning is over.
                let (mut log, _) = Log::open(&mut left, LIMITS, &mut |_, _| {}).unwrap();
                log.append(b"hold again").unwrap();
                drop(log);
                assert_eq!(tail(&mut left), Tail::Clean, "{op:?} {skip} {effect:?}");
            }
        }
    }
    assert!(warned > 10, "{warned}");
}

/// Several torn holds in a row stack up segments; the warning survives all.
#[test]
fn repeated_torn_holds_keep_the_warning() {
    let mut medium = torn_log(7);
    for _ in 0..3 {
        let fault = (MediumOp::Append, 1, MediumEffect::TornAppend { keep: 5 });
        let (acked, left) = hold_under_fault(&medium, fault).unwrap();
        assert!(!acked);
        medium = left;
        assert_eq!(tail(&mut medium), Tail::Torn);
    }
}

/// A compaction interrupted while the warning is outstanding must not report
/// itself instead of the warning.
#[test]
fn an_interrupted_compaction_does_not_hide_the_warning() {
    let torn = torn_log(7);
    for skip in 0.. {
        let mut faults = FaultPlan::new();
        faults.queue_after(MediumOp::Append, skip, MediumEffect::CrashBefore);
        let mut faulty = FaultyMedium::new(torn.clone(), faults);
        let (mut log, _) = Log::open(&mut faulty, LIMITS, &mut |_, _| {}).unwrap();
        let done = log.compact(&mut Nothing).is_ok();
        drop(log);
        if done {
            assert!(skip > 0);
            break;
        }
        let mut left = faulty.reboot();
        assert_eq!(tail(&mut left), Tail::Torn, "{skip}");
        assert_eq!(tail(&mut left), Tail::Torn, "{skip}");
    }
}
