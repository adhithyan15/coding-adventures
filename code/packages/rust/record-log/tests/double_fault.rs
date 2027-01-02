//! Two faults: the process dies, then the power does.
//!
//! A process crash keeps unsynced bytes visible in a cache. The next process
//! reads them and may act on them, so before it erases anything it must have
//! made what its decision rests on durable. Each test crashes a first process
//! at every medium call, restarts it *without* losing the cache, cuts the power
//! at every call of the second process, and checks what is left.

mod common;

use common::{header, image, record, DATA, LIMITS};
use fault_plan::FaultPlan;
use record_log::{
    Entry, FaultyMedium, Geometry, Log, LogError, LogMedium, MediumEffect, MediumError, MediumOp,
    MemoryMedium, Position, RecordReader, SnapshotSource,
};

type Error = LogError<MediumError>;

const GEOMETRY: Geometry = Geometry {
    segments: 6,
    ..common::GEOMETRY
};

const OPS: [MediumOp; 4] = [
    MediumOp::Read,
    MediumOp::Append,
    MediumOp::Sync,
    MediumOp::Erase,
];

/// Snapshots the payloads it is given.
struct Keep<'a>(&'a [&'a [u8]]);

impl SnapshotSource<MediumError> for Keep<'_> {
    fn next(
        &mut self,
        _old: &mut dyn RecordReader<MediumError>,
        out: &mut Vec<u8>,
    ) -> Result<bool, Error> {
        let Some((first, rest)) = self.0.split_first() else {
            return Ok(false);
        };
        out.extend_from_slice(first);
        self.0 = rest;
        Ok(true)
    }

    fn placed(&mut self, _at: Position) {}
}

fn look(medium: &MemoryMedium) -> Result<(Vec<Vec<u8>>, bool), Error> {
    let mut entries = Vec::new();
    let (_, recovery) = Log::open(&mut medium.clone(), LIMITS, &mut |_, e| {
        let (Entry::Snapshot(p) | Entry::Record(p)) = e;
        entries.push(p.to_vec());
    })?;
    Ok((entries, recovery.salvaged))
}

/// Runs `first` with a crash at every call, restarts, runs `second` with a
/// power cut at every call (and once after it), and hands over the durable
/// state.
fn double_fault(
    start: &MemoryMedium,
    first: &dyn Fn(&mut FaultyMedium),
    second: &dyn Fn(&mut FaultyMedium),
    check: &mut dyn FnMut(MemoryMedium, &str),
) -> u32 {
    let mut states = 0;
    for crash in [MediumEffect::CrashBefore, MediumEffect::CrashAfter] {
        for op in OPS {
            for skip in 0.. {
                let mut fired = true;
                for again in OPS {
                    for later in 0.. {
                        let mut faults = FaultPlan::new();
                        faults.queue_after(op, skip, crash);
                        let mut medium = FaultyMedium::new(start.clone(), faults);
                        first(&mut medium);
                        if medium.faults().pending() > 0 {
                            fired = false;
                            break;
                        }
                        let mut faults = FaultPlan::new();
                        faults.queue_after(again, later, MediumEffect::LoseUnsynced);
                        let mut medium = medium.restart(faults);
                        second(&mut medium);
                        let cut = medium.faults().pending() == 0;
                        // Whatever was never synced is gone now.
                        let left = medium.reboot_keeping(&mut |_| false);
                        check(left, &format!("{op:?} {skip} {crash:?}, {again:?} {later}"));
                        states += 1;
                        if !cut {
                            break;
                        }
                    }
                    if !fired {
                        break;
                    }
                }
                if !fired {
                    break;
                }
            }
        }
    }
    states
}

fn reopen(m: &mut FaultyMedium) {
    let _ = Log::open(m, LIMITS, &mut |_, _| {});
}

#[test]
fn a_compaction_survives_a_process_crash_and_then_a_power_cut() {
    let mut start = MemoryMedium::new(GEOMETRY);
    let (mut log, _) = Log::open(&mut start, LIMITS, &mut |_, _| {}).unwrap();
    log.append(b"committed").unwrap();
    drop(log);
    let compact = |m: &mut FaultyMedium| {
        if let Ok((mut log, _)) = Log::open(m, LIMITS, &mut |_, _| {}) {
            let _ = log.compact(&mut Keep(&[b"committed"]));
        }
    };
    let states = double_fault(&start, &compact, &reopen, &mut |left, at| {
        assert_eq!(
            look(&left),
            Ok((vec![b"committed".to_vec()], false)),
            "{at}"
        );
    });
    assert!(states > 200, "{states}");
}

#[test]
fn appends_survive_a_process_crash_and_then_a_power_cut() {
    let start = MemoryMedium::new(GEOMETRY);
    let append = |m: &mut FaultyMedium| {
        if let Ok((mut log, _)) = Log::open(m, LIMITS, &mut |_, _| {}) {
            for r in [[b'a'; 30], [b'b'; 30], [b'c'; 30]] {
                if log.append(&r).is_err() {
                    break;
                }
            }
        }
    };
    double_fault(&start, &append, &reopen, &mut |left, at| {
        let (entries, _) = look(&left).unwrap_or_else(|e| panic!("{at}: {e:?}"));
        let all = [vec![b'a'; 30], vec![b'b'; 30], vec![b'c'; 30]];
        assert!(all.starts_with(&entries), "{at}");
    });
}

#[test]
fn salvage_survives_a_process_crash_and_then_a_power_cut() {
    let mut spoiled = record(1, DATA, 2, b"b");
    *spoiled.last_mut().unwrap() ^= 1;
    let damaged = image(
        GEOMETRY,
        &[
            [header(0, 1, 0, 0), record(1, DATA, 1, b"a"), spoiled].concat(),
            [header(0, 2, 1, 90), record(2, DATA, 3, b"c")].concat(),
        ],
    );
    let salvage = |m: &mut FaultyMedium| {
        let _ = Log::open_salvage(m, LIMITS, &mut |_, _| {});
    };
    for second in [&salvage as &dyn Fn(&mut FaultyMedium), &reopen] {
        double_fault(&damaged, &salvage, second, &mut |mut left, at| {
            match look(&left) {
                Ok(seen) => assert_eq!(seen, (vec![b"a".to_vec()], true), "{at}"),
                Err(Error::Corrupt { .. }) => {}
                Err(other) => panic!("{at}: {other:?}"),
            }
            Log::open_salvage(&mut left, LIMITS, &mut |_, _| {})
                .unwrap_or_else(|e| panic!("{at}: {e:?}"));
            assert_eq!(look(&left), Ok((vec![b"a".to_vec()], true)), "{at}");
        });
    }
}

/// A torn append sits in the page cache like any unsynced write: the next
/// process reads it, and only a power cut can take it away again.
#[test]
fn a_torn_append_is_visible_until_power_is_lost() {
    let mut faults = FaultPlan::new();
    faults.queue(MediumOp::Append, MediumEffect::TornAppend { keep: 3 });
    let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), faults);
    assert_eq!(medium.append(0, 0, b"abcdef"), Err(MediumError::Crashed));

    let mut restarted = medium.restart(FaultPlan::new());
    let mut seen = [0; 6];
    restarted.read(0, 0, &mut seen).unwrap();
    assert_eq!(seen, [b'a', b'b', b'c', 0xFF, 0xFF, 0xFF]);

    let cut = restarted.reboot_keeping(&mut |_| false);
    assert_eq!(cut.segment(0)[..6], [0xFF; 6]);
}
