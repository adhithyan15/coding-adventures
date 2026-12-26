//! One test per fault `FaultyMedium` can inject. Each test
//!
//! 1. injects the fault, at every medium call it can apply to,
//! 2. asserts the typed error or state the log answers with, and
//! 3. recovers (reboot and reopen) and asserts that nothing acknowledged is
//!    lost, nothing appears twice, and the log accepts new records again.
//!
//! The scenario is: open, three appends (with rollover), a compaction that
//! keeps everything, one more append.

mod common;

use common::LIMITS;
use fault_plan::FaultPlan;
use record_log::{
    Entry, FaultyMedium, Geometry, Log, LogError, LogMedium, MediumEffect, MediumError, MediumOp,
    MemoryMedium, Position, RecordReader, SnapshotSource, Tail,
};

type Error = LogError<MediumError>;

/// Six segments of two records each, so that a torn segment still leaves one
/// to go on with.
const GEOMETRY: Geometry = Geometry {
    segments: 6,
    ..common::GEOMETRY
};

const RECORDS: [&[u8]; 4] = [&[b'a'; 20], &[b'b'; 20], &[b'c'; 20], &[b'd'; 10]];

/// Snapshots the records it is given.
struct Keep<'a>(&'a [Vec<u8>], usize);

impl SnapshotSource<MediumError> for Keep<'_> {
    fn next(
        &mut self,
        _old: &mut dyn RecordReader<MediumError>,
        out: &mut Vec<u8>,
    ) -> Result<bool, Error> {
        let Some(r) = self.0.get(self.1) else {
            return Ok(false);
        };
        out.extend_from_slice(r);
        self.1 += 1;
        Ok(true)
    }

    fn placed(&mut self, _at: Position) {}
}

/// What happened when the scenario met the fault.
struct Outcome {
    /// Payloads whose `append` returned `Ok`, in order.
    acked: Vec<Vec<u8>>,
    /// The payload of the append that failed, if it was an append.
    in_flight: Option<Vec<u8>>,
    /// The first error, from whichever operation met it.
    error: Option<Error>,
    /// Every later call on the same log answered `Poisoned`.
    poisoned_after: bool,
    medium: FaultyMedium,
}

fn scenario(op: MediumOp, skip: u32, effect: MediumEffect) -> Outcome {
    let mut faults = FaultPlan::new();
    faults.queue_after(op, skip, effect);
    let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), faults);
    let mut acked: Vec<Vec<u8>> = Vec::new();
    let mut in_flight = None;
    let mut error = None;
    let mut poisoned_after = true;
    match Log::open(&mut medium, LIMITS, &mut |_, _| {}) {
        Err(e) => error = Some(e),
        Ok((mut log, _)) => {
            for (i, record) in RECORDS.iter().enumerate() {
                if i == 3 {
                    let kept = acked.clone();
                    if let Err(e) = log.compact(&mut Keep(&kept, 0)) {
                        error = Some(e);
                        break;
                    }
                }
                match log.append(record) {
                    Ok(_) => acked.push(record.to_vec()),
                    Err(e) => {
                        error = Some(e);
                        in_flight = Some(record.to_vec());
                        break;
                    }
                }
            }
            if error.is_some() {
                poisoned_after = log.append(b"later") == Err(LogError::Poisoned);
            }
        }
    }
    Outcome {
        acked,
        in_flight,
        error,
        poisoned_after,
        medium,
    }
}

fn replay(medium: &mut MemoryMedium) -> Result<(Vec<Vec<u8>>, Tail), Error> {
    let mut entries = Vec::new();
    let (_, recovery) = Log::open(&mut *medium, LIMITS, &mut |_, e| {
        let (Entry::Snapshot(p) | Entry::Record(p)) = e;
        entries.push(p.to_vec());
    })?;
    Ok((entries, recovery.tail))
}

/// Nothing acknowledged is missing, nothing is there twice, and at most the
/// record in flight is extra. Then the log takes a new record and keeps it.
fn assert_recovers(
    mut medium: MemoryMedium,
    acked: &[Vec<u8>],
    in_flight: Option<&Vec<u8>>,
) -> Tail {
    let (entries, tail) = replay(&mut medium).expect("a fault of this kind is never corruption");
    let mut expected = acked.to_vec();
    if entries.len() > acked.len() {
        expected.extend(in_flight.cloned());
    }
    assert_eq!(entries, expected);
    let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    log.append(b"again").expect("the log works after recovery");
    drop(log);
    expected.push(b"again".to_vec());
    assert_eq!(replay(&mut medium).unwrap().0, expected);
    tail
}

/// How many calls of `op` the undisturbed scenario makes.
fn calls(op: MediumOp) -> u32 {
    let clean = scenario(op, u32::MAX, MediumEffect::ReadError);
    assert_eq!(clean.error, None);
    assert_eq!(clean.acked.len(), RECORDS.len());
    let n = clean
        .medium
        .faults()
        .trace()
        .iter()
        .filter(|e| e.op == op)
        .count();
    assert!(n > 0, "{op:?} is exercised");
    n as u32
}

/// Runs the scenario with `effect` at every call of every op in `ops`.
fn at_every_call(ops: &[MediumOp], effect: MediumEffect, check: impl Fn(MediumOp, u32, Outcome)) {
    for &op in ops {
        for skip in 0..calls(op) {
            check(op, skip, scenario(op, skip, effect));
        }
    }
}

const MUTATING: [MediumOp; 3] = [MediumOp::Append, MediumOp::Sync, MediumOp::Erase];
const EVERY: [MediumOp; 4] = [
    MediumOp::Read,
    MediumOp::Append,
    MediumOp::Sync,
    MediumOp::Erase,
];

fn crash_is_survived(effect: MediumEffect, ops: &[MediumOp]) {
    at_every_call(ops, effect, |op, skip, o| {
        assert_eq!(
            o.error,
            Some(LogError::Medium(MediumError::Crashed)),
            "{op:?} {skip}"
        );
        assert!(
            o.poisoned_after || matches!(op, MediumOp::Read),
            "{op:?} {skip}"
        );
        assert_recovers(o.medium.reboot(), &o.acked, o.in_flight.as_ref());
    });
}

#[test]
fn crash_before_a_call() {
    crash_is_survived(MediumEffect::CrashBefore, &EVERY);
}

#[test]
fn crash_after_a_call() {
    crash_is_survived(MediumEffect::CrashAfter, &EVERY);
}

#[test]
fn lost_unsynced_tail() {
    crash_is_survived(MediumEffect::LoseUnsynced, &EVERY);
    // Losing the unsynced bytes leaves no trace: the record is simply absent.
    at_every_call(&[MediumOp::Sync], MediumEffect::LoseUnsynced, |_, _, o| {
        let mut medium = o.medium.reboot();
        assert_eq!(replay(&mut medium).unwrap().0, o.acked);
    });
}

#[test]
fn torn_append() {
    for keep in [0, 1, 4, 19, 20, 21, 31, 40] {
        at_every_call(
            &[MediumOp::Append],
            MediumEffect::TornAppend { keep },
            |_, skip, o| {
                assert_eq!(o.error, Some(LogError::Medium(MediumError::Crashed)));
                assert!(o.poisoned_after);
                let tail = assert_recovers(o.medium.reboot(), &o.acked, o.in_flight.as_ref());
                // The shortest record, `SNAP_END`, is 24 bytes: keeping that
                // much of one keeps all of it.
                if (1..24).contains(&keep) {
                    assert_ne!(tail, Tail::Clean, "{skip} {keep}: the discard is reported");
                }
            },
        );
    }
}

#[test]
fn sync_error() {
    at_every_call(&[MediumOp::Sync], MediumEffect::SyncError, |_, skip, o| {
        assert_eq!(
            o.error,
            Some(LogError::Medium(MediumError::SyncFailed)),
            "{skip}"
        );
        assert!(o.poisoned_after, "{skip}");
        // The unsynced record may or may not have reached the medium.
        let lose = scenario(MediumOp::Sync, skip, MediumEffect::SyncError);
        assert_recovers(o.medium.reboot(), &o.acked, o.in_flight.as_ref());
        let lost = lose.medium.reboot_keeping(&mut |_| false);
        assert_recovers(lost, &lose.acked, lose.in_flight.as_ref());
    });
}

#[test]
fn medium_full() {
    at_every_call(&[MediumOp::Append], MediumEffect::Full, |_, skip, o| {
        // The device's own "full" is a medium error, distinct from the log's
        // `Full`, and poisons: part of a segment switch may have happened.
        assert_eq!(o.error, Some(LogError::Medium(MediumError::Full)), "{skip}");
        assert!(o.poisoned_after);
        assert_recovers(o.medium.reboot(), &o.acked, o.in_flight.as_ref());
    });
}

#[test]
fn read_error() {
    at_every_call(&[MediumOp::Read], MediumEffect::ReadError, |_, skip, o| {
        assert_eq!(
            o.error,
            Some(LogError::Medium(MediumError::ReadFailed)),
            "{skip}"
        );
        assert_recovers(o.medium.reboot(), &o.acked, o.in_flight.as_ref());
    });
    // A read error outside compaction does not poison: the same open log
    // succeeds once the fault has passed.
    let mut faults = FaultPlan::new();
    let mut plain = MemoryMedium::new(GEOMETRY);
    let (mut log, _) = Log::open(&mut plain, LIMITS, &mut |_, _| {}).unwrap();
    let at = log.append(b"kept").unwrap();
    drop(log);
    let mut probe = FaultyMedium::new(plain.clone(), FaultPlan::new());
    Log::open(&mut probe, LIMITS, &mut |_, _| {}).unwrap();
    let reads = probe
        .faults()
        .trace()
        .iter()
        .filter(|e| e.op == MediumOp::Read);
    faults.queue_after(
        MediumOp::Read,
        reads.count() as u32,
        MediumEffect::ReadError,
    );
    let (mut log, _) = Log::open(FaultyMedium::new(plain, faults), LIMITS, &mut |_, _| {}).unwrap();
    let mut out = Vec::new();
    assert_eq!(
        log.read(at, &mut out),
        Err(LogError::Medium(MediumError::ReadFailed))
    );
    assert_eq!(log.read(at, &mut out), Ok(()));
    assert_eq!(out, b"kept");
    assert!(log.append(b"more").is_ok());
}

/// Damage is the one fault that may cost data, and then only loudly: `open`
/// refuses, and `open_salvage` keeps a prefix. A flip is applied to every
/// byte of every segment of a finished log.
#[test]
fn bit_flip() {
    let clean = scenario(MediumOp::Read, u32::MAX, MediumEffect::ReadError);
    let healthy = clean.medium.reboot();
    let all = clean.acked;
    let (mut corrupt, mut torn) = (0, 0);
    for seg in 0..GEOMETRY.segments {
        for offset in 0..GEOMETRY.segment_bytes {
            // Flip through the faulty medium, as rot found by the first read.
            let mut faults = FaultPlan::new();
            faults.queue(MediumOp::Read, MediumEffect::FlipBit { offset, bit: 3 });
            let mut faulty = FaultyMedium::new(healthy.clone(), faults);
            let mut buf = [0u8; 1];
            faulty.read(seg, offset, &mut buf).unwrap();
            let mut medium = faulty.reboot();

            match replay(&mut medium.clone()) {
                Ok((entries, _)) => {
                    // Harmless (erased space) or the very last record.
                    assert!(all.starts_with(&entries), "{seg} {offset}");
                    assert!(entries.len() + 1 >= all.len(), "{seg} {offset}");
                    torn += usize::from(entries.len() < all.len());
                }
                Err(LogError::Corrupt { .. }) => {
                    corrupt += 1;
                    let mut entries = Vec::new();
                    Log::open_salvage(&mut medium, LIMITS, &mut |_, e| {
                        let (Entry::Snapshot(p) | Entry::Record(p)) = e;
                        entries.push(p.to_vec());
                    })
                    .unwrap();
                    assert!(all.starts_with(&entries), "{seg} {offset}");
                    assert_recovers(medium, &entries, None);
                }
                Err(other) => panic!("{seg} {offset}: {other:?}"),
            }
        }
    }
    assert!(corrupt > 0 && torn > 0, "{corrupt} {torn}");
}

/// Every mutating operation was covered by name above.
#[test]
fn the_scenario_exercises_every_operation() {
    for op in MUTATING {
        assert!(calls(op) > 0);
    }
}

/// Power cuts that each tear a record waste the rest of its segment. Appends
/// stop with `Full` while the reserve is still intact, and compaction, which
/// may use the reserve, gives the space back.
#[test]
fn repeated_torn_appends_end_in_full_and_compaction_recovers() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut acked: Vec<Vec<u8>> = Vec::new();
    for round in 0..20u8 {
        let mut faults = FaultPlan::new();
        // The header of a new segment may come first; tear the record after it.
        let skip = u32::from(round > 0);
        faults.queue_after(MediumOp::Append, skip, MediumEffect::TornAppend { keep: 3 });
        let mut faulty = FaultyMedium::new(medium, faults);
        let (mut log, _) = Log::open(&mut faulty, LIMITS, &mut |_, _| {}).unwrap();
        let record = vec![round; 20];
        let first = log.append(&record);
        match first {
            Ok(_) => acked.push(record),
            Err(LogError::Full) => {
                assert!(round > 2, "several rounds fit first");
                drop(log);
                // Restart without the fault and compact.
                let mut medium = faulty.reboot();
                let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
                log.compact(&mut Keep(&acked, 0))
                    .expect("the reserve is free");
                log.append(b"again").expect("space is back");
                drop(log);
                acked.push(b"again".to_vec());
                assert_eq!(replay(&mut medium).unwrap().0, acked);
                return;
            }
            Err(LogError::Medium(MediumError::Crashed)) => {}
            Err(other) => panic!("{other:?}"),
        }
        drop(log);
        medium = faulty.reboot();
        assert_eq!(replay(&mut medium).unwrap().0, acked);
    }
    panic!("twenty torn records cannot fit six segments");
}

/// Recovery writes too (it erases what a crash left behind), so it must
/// survive a second crash. Every crashed state of the scenario is reopened
/// with a power cut at every call of that reopening.
#[test]
fn crash_during_recovery() {
    let mut second_crashes = 0;
    for op in MUTATING {
        for skip in 0..calls(op) {
            let o = scenario(op, skip, MediumEffect::CrashAfter);
            let left = o.medium.reboot();
            let mut probe = FaultyMedium::new(left.clone(), FaultPlan::new());
            Log::open(&mut probe, LIMITS, &mut |_, _| {}).unwrap();
            for again in EVERY {
                let n = probe
                    .faults()
                    .trace()
                    .iter()
                    .filter(|e| e.op == again)
                    .count();
                for second in 0..n as u32 {
                    let mut faults = FaultPlan::new();
                    faults.queue_after(again, second, MediumEffect::CrashAfter);
                    let mut faulty = FaultyMedium::new(left.clone(), faults);
                    let got = Log::open(&mut faulty, LIMITS, &mut |_, _| {}).map(|_| ());
                    assert_eq!(got, Err(LogError::Medium(MediumError::Crashed)));
                    assert_recovers(faulty.reboot(), &o.acked, o.in_flight.as_ref());
                    second_crashes += 1;
                }
            }
        }
    }
    assert!(second_crashes > 100, "{second_crashes}");
}

/// A bit that rots under an open log is reported by `read` as `Corrupt`; the
/// next `open` refuses too, and salvage keeps what came before.
#[test]
fn bit_flip_under_an_open_log() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    log.append(b"first").unwrap();
    let at = log.append(b"second").unwrap();
    log.append(b"third").unwrap();
    drop(log);
    let mut probe = FaultyMedium::new(medium.clone(), FaultPlan::new());
    Log::open(&mut probe, LIMITS, &mut |_, _| {}).unwrap();
    let reads = probe
        .faults()
        .trace()
        .iter()
        .filter(|e| e.op == MediumOp::Read);
    let mut faults = FaultPlan::new();
    faults.queue_after(
        MediumOp::Read,
        reads.count() as u32,
        MediumEffect::FlipBit {
            offset: at.offset + 20,
            bit: 0,
        },
    );
    let mut faulty = FaultyMedium::new(medium, faults);
    let (mut log, _) = Log::open(&mut faulty, LIMITS, &mut |_, _| {}).unwrap();
    let mut out = Vec::new();
    let corrupt = LogError::Corrupt {
        segment: at.segment,
        offset: at.offset,
    };
    assert_eq!(log.read(at, &mut out), Err(corrupt));
    drop(log);
    let mut medium = faulty.reboot();
    assert_eq!(replay(&mut medium), Err(corrupt));
    let (_, recovery) = Log::open_salvage(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    assert!(recovery.discarded_bytes > 0, "the loss is reported");
    assert_recovers(medium, &[b"first".to_vec()], None);
}

/// A bit that flips *while* the log is being opened or read, after the
/// analysis has passed it: the open fails, or it replays everything that was
/// there (the last record may be taken for torn). No record in the middle is
/// ever silently left out, and no changed payload is delivered.
#[test]
fn bit_flip_during_recovery_never_loses_a_record_silently() {
    let clean = scenario(MediumOp::Read, u32::MAX, MediumEffect::ReadError);
    assert_eq!(clean.error, None);
    let image = clean.medium.reboot();
    let whole = replay(&mut image.clone()).unwrap().0;
    let without_last = whole[..whole.len() - 1].to_vec();
    let mut fired = 0;
    for offset in 0..GEOMETRY.segment_bytes {
        for skip in 0.. {
            let mut faults = FaultPlan::new();
            let bit = (offset % 8) as u8;
            faults.queue_after(MediumOp::Read, skip, MediumEffect::FlipBit { offset, bit });
            let mut medium = FaultyMedium::new(image.clone(), faults);
            let mut entries = Vec::new();
            let opened = Log::open(&mut medium, LIMITS, &mut |_, e| {
                let (Entry::Snapshot(p) | Entry::Record(p)) = e;
                entries.push(p.to_vec());
            })
            .map(|_| ());
            if medium.faults().pending() > 0 {
                break;
            }
            fired += 1;
            match opened {
                Ok(()) => assert!(
                    entries == whole || entries == without_last,
                    "offset {offset}, read {skip}: {} of {}",
                    entries.len(),
                    whole.len()
                ),
                Err(e) => assert!(
                    matches!(
                        e,
                        LogError::Corrupt { .. }
                            | LogError::Unformatted
                            | LogError::VersionUnsupported(_)
                    ),
                    "{e:?}"
                ),
            }
        }
    }
    assert!(fired > 1_000, "{fired}");
}
