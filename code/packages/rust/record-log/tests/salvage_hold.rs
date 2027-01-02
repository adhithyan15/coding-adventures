//! DQ00: a salvaged log stays marked until the caller appends a record.
//!
//! `open_salvage` throws records away, any number of them, so a user that
//! guards an irreversible effect must take its salvage hold before anything
//! else. The mark is on the medium (a segment header flagged `SALVAGED`,
//! written and synced before anything is erased), so no crash can turn a
//! salvaged log into a clean one. The main test here says exactly that:
//!
//! > crash `open_salvage` at every medium call; every later `open` either
//! > refuses the log or says it was salvaged.
//!
//! and then recovers: salvage again, append the hold, reopen clean.

mod common;

use common::{header, image, record, DATA, END, FIRST, LIMITS, PART, SALVAGED, SNAPSHOT};
use fault_plan::FaultPlan;
use record_log::{
    Entry, FaultyMedium, Geometry, Log, LogError, LogMedium, MediumEffect, MediumError, MediumOp,
    MemoryMedium, Position, RecordReader, SnapshotSource,
};

type Error = LogError<MediumError>;
type Entries = Vec<Vec<u8>>;

const GEOMETRY: Geometry = Geometry {
    segments: 6,
    ..common::GEOMETRY
};

/// Snapshots the payloads it is given.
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

/// `(entries, salvaged)` of an ordinary open, on a copy.
fn look(medium: &MemoryMedium) -> Result<(Entries, bool), Error> {
    let mut entries = Vec::new();
    let (_, recovery) = Log::open(&mut medium.clone(), LIMITS, &mut |_, e| {
        let (Entry::Snapshot(p) | Entry::Record(p)) = e;
        entries.push(p.to_vec());
    })?;
    Ok((entries, recovery.salvaged))
}

/// Salvages in place.
fn salvage<M: LogMedium>(medium: M) -> Result<(Entries, bool), LogError<M::Error>> {
    let mut entries = Vec::new();
    let (_, recovery) = Log::open_salvage(medium, LIMITS, &mut |_, e| {
        let (Entry::Snapshot(p) | Entry::Record(p)) = e;
        entries.push(p.to_vec());
    })?;
    Ok((entries, recovery.salvaged))
}

fn append(medium: &mut MemoryMedium, record: &[u8]) {
    let (mut log, _) = Log::open(medium, LIMITS, &mut |_, _| {}).unwrap();
    log.append(record).unwrap();
}

/// Six ways a log can be damaged beyond what `open` accepts.
fn damaged_images() -> Vec<(&'static str, MemoryMedium)> {
    let data = |g, lsn, s: &str| record(g, DATA, lsn, s.as_bytes());
    let spoil = |mut bytes: Vec<u8>| {
        *bytes.last_mut().unwrap() ^= 1;
        bytes
    };
    let join = |parts: &[Vec<u8>]| parts.concat();
    vec![
        (
            "damage followed by a record",
            image(
                GEOMETRY,
                &[join(&[
                    header(0, 1, 0, 0),
                    data(1, 1, "a"),
                    spoil(data(1, 2, "b")),
                    data(1, 3, "c"),
                ])],
            ),
        ),
        (
            "damage in an older segment",
            image(
                GEOMETRY,
                &[
                    join(&[header(0, 1, 0, 0), data(1, 1, "a"), spoil(data(1, 2, "b"))]),
                    join(&[header(0, 2, 1, 90), data(2, 3, "c")]),
                    join(&[header(0, 3, 2, 65), data(3, 4, "d")]),
                ],
            ),
        ),
        (
            "a damaged snapshot with nothing older",
            image(
                GEOMETRY,
                &[join(&[
                    header(SNAPSHOT | FIRST, 5, 4, 0),
                    record(5, PART, 1, b"p"),
                    spoil(record(5, PART, 2, b"q")),
                    record(5, END, 3, b""),
                ])],
            ),
        ),
        (
            "the beginning is lost",
            image(GEOMETRY, &[join(&[header(0, 3, 2, 0), data(3, 1, "a")])]),
        ),
        (
            "a generation is missing",
            image(
                GEOMETRY,
                &[
                    join(&[header(0, 1, 0, 0), data(1, 1, "a")]),
                    join(&[header(0, 3, 2, 40), data(3, 2, "c")]),
                    join(&[header(0, 4, 3, 65), data(4, 3, "d")]),
                ],
            ),
        ),
        (
            "unexplained bytes beside the log",
            image(
                GEOMETRY,
                &[
                    join(&[header(0, 1, 0, 0), data(1, 1, "a")]),
                    b"junk".to_vec(),
                ],
            ),
        ),
    ]
}

const EFFECTS: [MediumEffect; 8] = [
    MediumEffect::CrashBefore,
    MediumEffect::CrashAfter,
    MediumEffect::LoseUnsynced,
    MediumEffect::SyncError,
    MediumEffect::TornAppend { keep: 0 },
    MediumEffect::TornAppend { keep: 5 },
    MediumEffect::TornAppend { keep: 24 },
    MediumEffect::TornAppend { keep: 31 },
];

const OPS: [MediumOp; 4] = [
    MediumOp::Read,
    MediumOp::Append,
    MediumOp::Sync,
    MediumOp::Erase,
];

fn applies(effect: MediumEffect, op: MediumOp) -> bool {
    match effect {
        MediumEffect::TornAppend { .. } => op == MediumOp::Append,
        MediumEffect::SyncError => op == MediumOp::Sync,
        _ => true,
    }
}

/// Runs `operation` with each fault at each call, and hands every state a
/// restart could find to `check`. Returns how many states that was.
fn every_crash(
    start: &MemoryMedium,
    operation: &dyn Fn(&mut FaultyMedium),
    check: &mut dyn FnMut(MemoryMedium, &str),
) -> u32 {
    let mut states = 0;
    for effect in EFFECTS {
        for op in OPS.into_iter().filter(|&op| applies(effect, op)) {
            for skip in 0.. {
                // The unsynced bytes all arrive, none do, or every other unit.
                let mut fired = true;
                for pattern in 0..3 {
                    let mut faults = FaultPlan::new();
                    faults.queue_after(op, skip, effect);
                    let mut faulty = FaultyMedium::new(start.clone(), faults);
                    operation(&mut faulty);
                    if faulty.faults().pending() > 0 {
                        fired = false;
                        break;
                    }
                    let left = faulty.reboot_keeping(&mut |unit| match pattern {
                        0 => true,
                        1 => false,
                        _ => unit % 2 == 0,
                    });
                    check(left, &format!("{op:?} {skip} {effect:?} {pattern}"));
                    states += 1;
                    if op == MediumOp::Read {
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

/// The invariant, then recovery: nothing is both readable and unmarked;
/// salvaging again gives what an undisturbed salvage gives; the hold ends the
/// mark.
fn assert_marked_and_recoverable(left: MemoryMedium, expected: &Entries, context: &str) {
    match look(&left) {
        Ok((entries, salvaged)) => {
            assert!(salvaged, "{context}: opens unmarked");
            assert_eq!(&entries, expected, "{context}");
        }
        Err(Error::Corrupt { .. }) => {}
        Err(other) => panic!("{context}: {other:?}"),
    }
    let mut medium = left;
    let (entries, salvaged) = salvage(&mut medium).unwrap_or_else(|e| panic!("{context}: {e:?}"));
    assert_eq!(&entries, expected, "{context}");
    assert!(salvaged, "{context}");
    assert_eq!(look(&medium), Ok((expected.clone(), true)), "{context}");
    append(&mut medium, b"hold");
    let mut with_hold = expected.clone();
    with_hold.push(b"hold".to_vec());
    assert_eq!(look(&medium), Ok((with_hold, false)), "{context}");
}

/// `open_salvage` crashed at every call, and then crashed again at every call
/// of the second attempt for the states it left.
#[test]
fn a_crash_during_salvage_never_leaves_an_unmarked_log() {
    for (name, damaged) in damaged_images() {
        assert!(
            matches!(look(&damaged), Err(Error::Corrupt { .. })),
            "{name}"
        );
        let mut clean = damaged.clone();
        let (expected, salvaged) = salvage(&mut clean).unwrap();
        assert!(salvaged, "{name}");
        let run = |m: &mut FaultyMedium| {
            let _ = salvage(m);
        };
        let states = every_crash(&damaged, &run, &mut |left, at| {
            assert_marked_and_recoverable(left, &expected, &format!("{name}: {at}"));
        });
        assert!(states > 50, "{name}: {states}");
        // Twice unlucky.
        every_crash(&damaged, &run, &mut |left, at| {
            if look(&left).is_ok() || at.contains("Read") {
                return;
            }
            every_crash(&left, &run, &mut |again, second| {
                if second.contains("Read") {
                    return;
                }
                let context = format!("{name}: {at} then {second}");
                assert_marked_and_recoverable(again, &expected, &context);
            });
        });
    }
}

/// The same for rot at every byte of a log with rollover and a snapshot.
#[test]
fn salvage_of_any_rotted_byte_is_marked_at_every_crash() {
    let mut healthy = MemoryMedium::new(GEOMETRY);
    let (mut log, _) = Log::open(&mut healthy, LIMITS, &mut |_, _| {}).unwrap();
    log.append(&[b'a'; 40]).unwrap();
    log.compact(&mut Keep(&[vec![b'A'; 40], vec![b'B'; 40]], 0))
        .unwrap();
    for r in *b"cd" {
        log.append(&[r; 30]).unwrap();
    }
    drop(log);
    let (mut damaged_cases, mut states) = (0, 0);
    for seg in 0..GEOMETRY.segments {
        for offset in 0..GEOMETRY.segment_bytes {
            let mut damaged = healthy.clone();
            damaged.flip_bit(seg, offset, (offset % 8) as u8);
            if !matches!(look(&damaged), Err(Error::Corrupt { .. })) {
                continue;
            }
            damaged_cases += 1;
            let mut clean = damaged.clone();
            let (expected, _) =
                salvage(&mut clean).unwrap_or_else(|e| panic!("{seg}:{offset}: {e:?}"));
            for op in [MediumOp::Append, MediumOp::Sync, MediumOp::Erase] {
                for skip in 0.. {
                    let mut faults = FaultPlan::new();
                    faults.queue_after(op, skip, MediumEffect::CrashAfter);
                    let mut faulty = FaultyMedium::new(damaged.clone(), faults);
                    let _ = salvage(&mut faulty);
                    if faulty.faults().pending() > 0 {
                        break;
                    }
                    let context = format!("{seg}:{offset} {op:?} {skip}");
                    assert_marked_and_recoverable(faulty.reboot(), &expected, &context);
                    states += 1;
                }
            }
        }
    }
    assert!(
        damaged_cases > 100 && states > 500,
        "{damaged_cases} {states}"
    );
}

/// A log just salvaged, holding `["a"]`.
fn salvaged_log() -> MemoryMedium {
    let (_, mut medium) = damaged_images().remove(0);
    assert_eq!(salvage(&mut medium), Ok((vec![b"a".to_vec()], true)));
    medium
}

/// Only the caller's own record ends the mark: a crash at any call of that
/// append leaves it marked unless the record is there.
#[test]
fn the_mark_lasts_until_the_callers_record_is_durable() {
    let salvaged = salvaged_log();
    assert_eq!(look(&salvaged), Ok((vec![b"a".to_vec()], true)));
    let run = |m: &mut FaultyMedium| {
        if let Ok((mut log, _)) = Log::open(m, LIMITS, &mut |_, _| {}) {
            let _ = log.append(b"hold");
        }
    };
    every_crash(&salvaged, &run, &mut |left, at| {
        let (entries, mark) = look(&left).unwrap_or_else(|e| panic!("{at}: {e:?}"));
        assert_eq!(mark, entries.len() == 1, "{at}");
        // A torn hold moves to a new segment, which is marked as well.
        let mut medium = left;
        if mark {
            append(&mut medium, b"hold");
        }
        assert_eq!(look(&medium).map(|(_, m)| m), Ok(false), "{at}");
    });
}

/// A compaction made while still salvaged carries the mark into its snapshot,
/// at every crash point and after the old segments are gone.
#[test]
fn compaction_keeps_the_mark() {
    let salvaged = salvaged_log();
    let kept = [b"a".to_vec()];
    let compact = |m: &mut FaultyMedium| {
        if let Ok((mut log, _)) = Log::open(m, LIMITS, &mut |_, _| {}) {
            let _ = log.compact(&mut Keep(&kept, 0));
        }
    };
    every_crash(&salvaged, &compact, &mut |left, at| {
        assert_eq!(look(&left), Ok((kept.to_vec(), true)), "{at}");
    });
    let mut medium = salvaged;
    for kept in [&kept[..], &[]] {
        let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
        log.compact(&mut Keep(kept, 0)).unwrap();
        drop(log);
        assert_eq!(look(&medium), Ok((kept.to_vec(), true)));
    }
    append(&mut medium, b"hold");
    assert_eq!(look(&medium), Ok((vec![b"hold".to_vec()], false)));
    // And once cleared, a compaction does not bring it back.
    let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    log.compact(&mut Keep(&[], 0)).unwrap();
    drop(log);
    assert_eq!(look(&medium), Ok((vec![], false)));
}

/// The closing `SNAP_END` salvage writes itself does not end the mark, and the
/// flag is in the header bytes DQ00 names.
#[test]
fn salvages_own_records_do_not_end_the_mark() {
    let (_, mut medium) = damaged_images().remove(2);
    assert_eq!(salvage(&mut medium), Ok((vec![b"p".to_vec()], true)));
    assert_eq!(look(&medium), Ok((vec![b"p".to_vec()], true)));
    let flagged = (0..GEOMETRY.segments)
        .filter(|&s| medium.segment(s).starts_with(b"RLG1"))
        .any(|s| u16::from(medium.segment(s)[6]) & SALVAGED != 0);
    assert!(flagged);
}

/// Nothing but a marked compaction can follow an empty marked segment. Any
/// other follower was written before the salvage, so the log is damaged.
#[test]
fn an_older_segment_cannot_end_the_mark() {
    let marker = header(SALVAGED, 2, 1, 65);
    let older = [header(0, 3, 2, 40), record(3, DATA, 2, b"old")].concat();
    let first = [header(0, 1, 0, 0), record(1, DATA, 1, b"a")].concat();
    let medium = image(GEOMETRY, &[first, marker, older]);
    assert_eq!(
        look(&medium),
        Err(Error::Corrupt {
            segment: 2,
            offset: 0
        })
    );
    let mut medium = medium;
    assert_eq!(salvage(&mut medium), Ok((vec![b"a".to_vec()], true)));
}

/// The same when the marked segment is not empty, because it closes a snapshot.
/// An unflagged follower is still older than the mark, even if it agrees about
/// where the marked segment ended.
#[test]
fn an_older_segment_cannot_end_the_mark_after_a_closed_snapshot() {
    let marker = [
        header(SNAPSHOT | FIRST | SALVAGED, 1, 0, 0),
        record(1, END, 1, b""),
    ]
    .concat();
    let older = [header(0, 2, 1, 64), record(2, DATA, 2, b"old")].concat();
    let medium = image(GEOMETRY, &[marker, older]);
    assert_eq!(
        look(&medium),
        Err(Error::Corrupt {
            segment: 1,
            offset: 0
        })
    );
}

/// With no free segment there is nowhere to write the mark, so nothing is
/// erased at all.
#[test]
fn salvage_without_room_for_the_mark_changes_nothing() {
    let mut medium = damaged_images().remove(1).1;
    // Fill the three free segments with segments to be discarded.
    for (slot, g) in [(3u16, 4u64), (4, 5), (5, 6)] {
        medium.overwrite(slot, 0, &header(0, g, g - 1, 40));
    }
    let before: Vec<Vec<u8>> = (0..6).map(|s| medium.segment(s).to_vec()).collect();
    assert_eq!(salvage(&mut medium), Err(Error::Full));
    let after: Vec<Vec<u8>> = (0..6).map(|s| medium.segment(s).to_vec()).collect();
    assert_eq!(before, after);
}

/// One free segment is enough even if the first attempt tore its header: the
/// remnant holds nothing and is used again.
#[test]
fn a_torn_mark_in_the_last_free_segment_can_be_retried() {
    let mut damaged = damaged_images().remove(1).1;
    for (slot, g) in [(3u16, 4u64), (4, 5)] {
        damaged.overwrite(slot, 0, &header(0, g, g - 1, 40));
    }
    let mut faults = FaultPlan::new();
    faults.queue(MediumOp::Append, MediumEffect::TornAppend { keep: 9 });
    let mut faulty = FaultyMedium::new(damaged, faults);
    assert!(salvage(&mut faulty).is_err());
    let mut medium = faulty.reboot();
    assert_eq!(salvage(&mut medium), Ok((vec![b"a".to_vec()], true)));
}

/// If the only erased segment rots, there is nowhere to write the mark and
/// salvage refuses. Nothing is lost: the segments, copied to a medium with
/// room, salvage there.
#[test]
fn rot_in_the_only_free_segment_needs_a_larger_medium() {
    let small = Geometry {
        segments: 2,
        ..common::GEOMETRY
    };
    let limits = record_log::LogLimits {
        reserve_segments: 0,
        ..LIMITS
    };
    let mut medium = MemoryMedium::new(small);
    let (mut log, _) = Log::open(&mut medium, limits, &mut |_, _| {}).unwrap();
    log.append(b"a").unwrap();
    drop(log);
    medium.flip_bit(1, 0, 0);
    let got = Log::open_salvage(&mut medium, limits, &mut |_, _| {}).map(|_| ());
    assert_eq!(got, Err(Error::Full));

    let mut larger = MemoryMedium::new(GEOMETRY);
    for seg in 0..2 {
        larger.overwrite(seg, 0, medium.segment(seg));
    }
    assert_eq!(salvage(&mut larger), Ok((vec![b"a".to_vec()], true)));
}

/// A healthy or merely torn log is not marked by `open_salvage`.
#[test]
fn salvage_marks_only_what_it_cut() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    append(&mut medium, b"a");
    assert_eq!(salvage(&mut medium), Ok((vec![b"a".to_vec()], false)));
}

/// With no valid prefix, only an empty marker is taken for one left by an
/// earlier attempt. Flagged segments that hold records, or that are a
/// snapshot, are old data and are dropped with the rest.
#[test]
fn old_flagged_segments_are_not_taken_for_the_mark() {
    let lost = [header(0, 3, 2, 0), record(3, DATA, 1, b"a")].concat();
    for (name, old) in [
        ("another generation chain", header(SALVAGED, 6, 5, 40)),
        ("a snapshot", header(SALVAGED | SNAPSHOT, 7, 0, 0)),
        (
            "a record",
            [header(SALVAGED, 8, 0, 0), record(8, DATA, 2, b"z")].concat(),
        ),
    ] {
        let mut medium = image(GEOMETRY, &[lost.clone(), old]);
        assert_eq!(salvage(&mut medium), Ok((vec![], true)), "{name}");
        let headers = (0..GEOMETRY.segments)
            .filter(|&s| medium.segment(s).starts_with(b"RLG1"))
            .count();
        assert_eq!(headers, 1, "{name}: only the new marker is left");
        append(&mut medium, b"hold");
        assert_eq!(look(&medium), Ok((vec![b"hold".to_vec()], false)), "{name}");
    }
}

/// Once the caller has appended, later rollover into unflagged segments is an
/// ordinary log again.
#[test]
fn rollover_after_the_hold_is_unflagged_and_clean() {
    let mut medium = salvaged_log();
    let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    for r in *b"xyz" {
        log.append(&[r; 40]).unwrap();
    }
    drop(log);
    let (entries, salvaged) = look(&medium).unwrap();
    assert_eq!((entries.len(), salvaged), (4, false));
}
