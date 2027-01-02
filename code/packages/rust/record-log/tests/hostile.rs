//! Hand-made and hostile images, impossible geometries and exhausted
//! counters. Injected medium faults are in `fault_matrix.rs`.

mod common;

use common::*;
use fault_plan::FaultPlan;
use record_log::{
    Entry, FaultyMedium, Geometry, Log, LogError, LogLimits, LogMedium, Lsn, MediumEffect,
    MediumError, MediumOp, MemoryMedium, Position, RecordReader, SnapshotSource, Tail,
};

type Error = LogError<MediumError>;

/// Snapshot entries are marked `true`.
type Entries = Vec<(bool, Vec<u8>)>;

/// `(entries, tail, discarded bytes)`.
fn open(medium: &mut MemoryMedium) -> Result<(Entries, Tail, u32), Error> {
    let mut entries = Vec::new();
    let (_, recovery) = Log::open(&mut *medium, LIMITS, &mut |_, e| {
        entries.push(match e {
            Entry::Snapshot(p) => (true, p.to_vec()),
            Entry::Record(p) => (false, p.to_vec()),
        })
    })?;
    assert_eq!(recovery.records as usize, entries.len());
    Ok((entries, recovery.tail, recovery.discarded_bytes))
}

fn salvage(medium: &mut MemoryMedium) -> Result<(Entries, u32), Error> {
    let mut entries = Vec::new();
    let (_, recovery) = Log::open_salvage(&mut *medium, LIMITS, &mut |_, e| {
        entries.push(match e {
            Entry::Snapshot(p) => (true, p.to_vec()),
            Entry::Record(p) => (false, p.to_vec()),
        })
    })?;
    // Whatever salvage leaves, an ordinary open accepts and agrees with.
    assert_eq!(open(medium)?.0, entries);
    Ok((entries, recovery.discarded_bytes))
}

fn data(s: &str) -> (bool, Vec<u8>) {
    (false, s.as_bytes().to_vec())
}

fn part(s: &str) -> (bool, Vec<u8>) {
    (true, s.as_bytes().to_vec())
}

fn join(parts: &[Vec<u8>]) -> Vec<u8> {
    parts.concat()
}

/// A snapshot source that yields fixed records, or fails when told to.
struct Source {
    records: Vec<Vec<u8>>,
    fail_after: Option<usize>,
    at: usize,
}

impl Source {
    fn of(records: &[&[u8]]) -> Source {
        Source {
            records: records.iter().map(|r| r.to_vec()).collect(),
            fail_after: None,
            at: 0,
        }
    }
}

impl SnapshotSource<MediumError> for Source {
    fn next(
        &mut self,
        _old: &mut dyn RecordReader<MediumError>,
        out: &mut Vec<u8>,
    ) -> Result<bool, Error> {
        if self.fail_after == Some(self.at) {
            return Err(LogError::BadPosition);
        }
        let Some(r) = self.records.get(self.at) else {
            return Ok(false);
        };
        out.extend_from_slice(r);
        self.at += 1;
        Ok(true)
    }

    fn placed(&mut self, _at: Position) {}
}

#[test]
fn the_crate_writes_and_reads_the_documented_format() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    let at = log.append(b"abc").unwrap();
    assert_eq!(
        at,
        Position {
            lsn: Lsn(1),
            segment: 0,
            offset: 40
        }
    );
    let expected = join(&[header(0, 1, 0, 0), record(1, DATA, 1, b"abc")]);
    assert_eq!(&medium.segment(0)[..expected.len()], &expected[..]);
    assert!(medium.segment(0)[expected.len()..]
        .iter()
        .all(|&b| b == 0xFF));
    assert_eq!(open(&mut medium), Ok((vec![data("abc")], Tail::Clean, 0)));
}

#[test]
fn impossible_geometries_are_refused() {
    let limits = |max_record, reserve_segments| LogLimits {
        max_record,
        reserve_segments,
    };
    let with = |change: fn(&mut Geometry)| {
        let mut g = GEOMETRY;
        change(&mut g);
        g
    };
    let cases = [
        (with(|g| g.segments = 0), limits(8, 0)),
        (with(|g| g.write_unit = 0), limits(8, 0)),
        (with(|g| g.erased = 0x55), limits(8, 0)),
        (with(|g| g.segment_bytes = 32), limits(0, 0)),
        (with(|g| g.write_unit = u16::MAX), limits(8, 0)),
        (GEOMETRY, limits(41, 1)),
        (GEOMETRY, limits(u32::MAX, 1)),
        (GEOMETRY, limits(8, 4)),
    ];
    for (geometry, limits) in cases {
        let medium = MemoryMedium::new(geometry);
        let got = Log::open(medium, limits, &mut |_, _| {}).map(|_| ());
        assert_eq!(got, Err(LogError::BadGeometry), "{geometry:?} {limits:?}");
    }
    // The largest record that exactly fills a segment beside its header and a
    // mark record (40 + 24 + 24 + 40 = 128) is fine.
    let medium = MemoryMedium::new(GEOMETRY);
    let (mut log, _) = Log::open(medium, limits(40, 1), &mut |_, _| {}).unwrap();
    assert!(log.append(&[7; 40]).is_ok());
}

#[test]
fn one_segment_can_be_appended_to_but_not_compacted() {
    let geometry = Geometry {
        segments: 1,
        ..GEOMETRY
    };
    let limits = LogLimits {
        max_record: 40,
        reserve_segments: 0,
    };
    let medium = MemoryMedium::new(geometry);
    let (mut log, _) = Log::open(medium, limits, &mut |_, _| {}).unwrap();
    assert!(log.free_bytes() > 0);
    while log.append(&[1; 40]).is_ok() {}
    assert_eq!(log.append(&[1; 40]), Err(LogError::Full));
    assert_eq!(log.compact(&mut Source::of(&[])), Err(LogError::Full));
    // Nothing was written by either refusal, so the log still works.
    assert!(log.append(b"").is_ok());
}

#[test]
fn the_reserve_is_kept_for_compaction() {
    let medium = MemoryMedium::new(GEOMETRY);
    let (mut log, _) = Log::open(medium, LIMITS, &mut |_, _| {}).unwrap();
    let mut appended = 0;
    while log.append(&[2; 40]).is_ok() {
        appended += 1;
    }
    assert_eq!(appended, 3, "one per segment, the fourth is the reserve");
    assert!(log.free_bytes() < 64);
    assert_eq!(log.append(&[0; 41]), Err(LogError::TooLarge));
    assert_eq!(log.compact(&mut Source::of(&[b"live"])), Ok(()));
    assert!(log.append(&[2; 40]).is_ok());
}

#[test]
fn a_compaction_that_fails_part_way_poisons_and_is_undone() {
    let big: &[u8] = &[3; 40];
    for (mut source, error) in [
        (
            Source {
                fail_after: Some(1),
                ..Source::of(&[b"a", b"b"])
            },
            LogError::BadPosition,
        ),
        (Source::of(&[b"a", &[0; 41]]), LogError::TooLarge),
        (Source::of(&[big, big, big, big]), LogError::Full),
    ] {
        let mut medium = MemoryMedium::new(GEOMETRY);
        let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
        log.append(b"old").unwrap();
        assert_eq!(log.compact(&mut source), Err(error));
        assert_eq!(log.append(b"x"), Err(LogError::Poisoned));
        drop(log);
        let (entries, tail, _) = open(&mut medium).unwrap();
        assert_eq!(
            (entries, tail),
            (vec![data("old")], Tail::AbandonedSnapshot)
        );
    }
    // A source that fails before anything was written does not poison.
    let medium = MemoryMedium::new(GEOMETRY);
    let (mut log, _) = Log::open(medium, LIMITS, &mut |_, _| {}).unwrap();
    let mut source = Source {
        fail_after: Some(0),
        ..Source::of(&[])
    };
    assert_eq!(log.compact(&mut source), Err(LogError::BadPosition));
    assert!(log.append(b"x").is_ok());
}

#[test]
fn positions_are_checked() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    let at = log.append(b"one").unwrap();
    let mut out = Vec::new();
    assert_eq!(log.read(at, &mut out), Ok(()));
    assert_eq!(out, b"one");
    let bad = [
        Position { lsn: Lsn(2), ..at },
        Position { segment: 1, ..at },
        Position {
            segment: u16::MAX,
            ..at
        },
        Position { offset: 0, ..at },
        Position { offset: 33, ..at },
        Position {
            offset: u32::MAX,
            ..at
        },
    ];
    for position in bad {
        assert_eq!(log.read(position, &mut out), Err(LogError::BadPosition));
    }
    log.compact(&mut Source::of(&[b"one"])).unwrap();
    assert_eq!(log.read(at, &mut out), Err(LogError::BadPosition));
}

#[test]
fn fake_media_enforce_the_contract() {
    let mut medium = MemoryMedium::new(Geometry {
        write_unit: 4,
        ..GEOMETRY
    });
    let mut buf = [0; 4];
    assert_eq!(medium.read(4, 0, &mut buf), Err(MediumError::OutOfBounds));
    assert_eq!(
        medium.read(0, u32::MAX, &mut buf),
        Err(MediumError::OutOfBounds)
    );
    assert_eq!(medium.erase(4), Err(MediumError::OutOfBounds));
    assert_eq!(medium.append(0, 2, &[0; 4]), Err(MediumError::Misaligned));
    assert_eq!(medium.append(0, 0, &[0; 3]), Err(MediumError::Misaligned));
    assert_eq!(medium.append(0, 0, &[0; 4]), Ok(()));
    assert_eq!(medium.append(0, 0, &[0; 4]), Err(MediumError::NotErased));
    medium.flip_bit(9, 0, 0);
    medium.overwrite(9, 0, &[1]);
    assert_eq!(medium.segment(9), &[] as &[u8]);
}

// ── Images no writer would produce ──────────────────────────────────────────

#[test]
fn a_newer_format_is_left_alone() {
    let mut h = header(0, 1, 0, 0);
    h[4] = 3;
    let crc = record_log::crc32(&h[..36]);
    h[36..].copy_from_slice(&crc.to_le_bytes());
    let mut medium = image(GEOMETRY, &[h]);
    assert_eq!(open(&mut medium), Err(LogError::VersionUnsupported(3)));
    assert_eq!(salvage(&mut medium), Err(LogError::VersionUnsupported(3)));
}

#[test]
fn foreign_bytes_are_unformatted_not_erased() {
    for bytes in [b"some other file".to_vec(), vec![0; 100]] {
        let mut medium = image(GEOMETRY, std::slice::from_ref(&bytes));
        assert_eq!(open(&mut medium), Err(LogError::Unformatted));
        assert_eq!(salvage(&mut medium), Err(LogError::Unformatted));
        assert_eq!(&medium.segment(0)[..bytes.len()], &bytes[..]);
    }
    // Two half-written headers cannot both be interrupted creations.
    let half = header(0, 1, 0, 0)[..10].to_vec();
    let mut medium = image(GEOMETRY, &[half.clone(), half]);
    assert_eq!(open(&mut medium), Err(LogError::Unformatted));
}

#[test]
fn a_torn_first_header_is_a_new_log() {
    for keep in [1, 3, 6, 20, 31] {
        let mut medium = image(GEOMETRY, &[header(0, 1, 0, 0)[..keep].to_vec()]);
        assert_eq!(open(&mut medium), Ok((vec![], Tail::Torn, keep as u32)));
        assert_eq!(open(&mut medium), Ok((vec![], Tail::Clean, 0)));
    }
}

#[test]
fn an_absurd_length_is_not_allocated() {
    let bad = record_claiming(1, DATA, 2, u32::MAX, b"");
    let segment = join(&[header(0, 1, 0, 0), record(1, DATA, 1, b"ok"), bad]);
    let mut medium = image(GEOMETRY, &[segment]);
    let (entries, tail, _) = open(&mut medium).unwrap();
    assert_eq!((entries, tail), (vec![data("ok")], Tail::Torn));
}

#[test]
fn sequence_numbers_and_generations_run_out_cleanly() {
    let near = u64::MAX - 2;
    let segment = join(&[header(0, 1, 0, 0), record(1, DATA, near, b"a")]);
    let medium = image(GEOMETRY, &[segment]);
    let (mut log, _) = Log::open(medium, LIMITS, &mut |_, _| {}).unwrap();
    assert_eq!(log.append(b"b").map(|at| at.lsn), Ok(Lsn(u64::MAX - 1)));
    assert_eq!(log.append(b"c"), Err(LogError::Full));

    let last = join(&[header(0, 1, 0, 0), record(1, DATA, u64::MAX, b"a")]);
    assert_eq!(open(&mut image(GEOMETRY, &[last])), Err(LogError::Full));

    // Generation `u64::MAX` can be read but no segment can follow it.
    let segment = join(&[
        header(FIRST | SNAPSHOT, u64::MAX, u64::MAX - 1, 40),
        record(u64::MAX, END, 1, b""),
    ]);
    let medium = image(GEOMETRY, &[segment]);
    let (mut log, _) = Log::open(medium, LIMITS, &mut |_, _| {}).unwrap();
    assert!(log.append(&[0; 40]).is_ok());
    assert_eq!(log.append(&[0; 40]), Err(LogError::Full));
}

/// Each image breaks one rule of the chain; all are `Corrupt`, and salvage
/// keeps the stated prefix.
#[test]
fn broken_chains_are_corrupt_and_salvage_keeps_the_prefix() {
    let one = |lsn, s: &str| record(1, DATA, lsn, s.as_bytes());
    let first = join(&[header(0, 1, 0, 0), one(1, "a"), one(2, "b")]);
    let end = first.len() as u32;
    let second = |flags, generation, prev, prev_end, kind, lsn| {
        let body: &[u8] = if kind == END { b"" } else { b"c" };
        join(&[
            header(flags, generation, prev, prev_end),
            record(generation, kind, lsn, body),
        ])
    };
    let ab = vec![data("a"), data("b")];
    let cases: Vec<(&str, Vec<Vec<u8>>, Entries)> = vec![
        (
            "missing generation",
            vec![first.clone(), second(0, 3, 2, 40, DATA, 3)],
            ab.clone(),
        ),
        (
            "predecessor shorter than recorded",
            vec![first.clone(), second(0, 2, 1, end + 30, DATA, 3)],
            ab.clone(),
        ),
        (
            "end inside a record",
            vec![first.clone(), second(0, 2, 1, end - 1, DATA, 3)],
            vec![data("a")],
        ),
        (
            "end inside the header",
            vec![first.clone(), second(0, 2, 1, 0, DATA, 3)],
            vec![],
        ),
        (
            "LSN goes backwards",
            vec![first.clone(), second(0, 2, 1, end, DATA, 2)],
            ab.clone(),
        ),
        (
            "snapshot record outside a snapshot",
            vec![first.clone(), second(0, 2, 1, end, PART, 3)],
            ab.clone(),
        ),
        (
            "continuation of no snapshot",
            vec![first.clone(), second(SNAPSHOT, 2, 1, end, PART, 3)],
            ab.clone(),
        ),
        (
            "two segments of one generation",
            vec![first.clone(), join(&[header(0, 1, 0, 0), one(3, "c")])],
            ab.clone(),
        ),
        (
            "junk beyond a header",
            vec![first.clone(), vec![7; 64]],
            ab.clone(),
        ),
        (
            "the oldest segment is gone",
            vec![vec![], second(0, 2, 1, 40, DATA, 3)],
            vec![],
        ),
    ];
    for (name, segments, prefix) in cases {
        let mut medium = image(GEOMETRY, &segments);
        let before: Vec<Vec<u8>> = (0..4).map(|i| medium.segment(i).to_vec()).collect();
        assert!(
            matches!(open(&mut medium), Err(LogError::Corrupt { .. })),
            "{name}"
        );
        let after: Vec<Vec<u8>> = (0..4).map(|i| medium.segment(i).to_vec()).collect();
        assert_eq!(before, after, "{name}: a corrupt log must not be changed");
        let (entries, _) = salvage(&mut medium).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!(entries, prefix, "{name}");
    }
}

#[test]
fn a_damaged_snapshot_end_is_not_mistaken_for_an_abandoned_snapshot() {
    // Compaction finished (the old segment is gone) and then SNAP_END rotted.
    let mut end = record(2, END, 3, b"");
    end[20] ^= 1;
    let snapshot = join(&[
        header(FIRST | SNAPSHOT, 2, 1, 70),
        record(2, PART, 2, b"state"),
        end,
    ]);
    let mut medium = image(GEOMETRY, &[vec![], snapshot]);
    assert!(matches!(
        open(&mut medium),
        Err(LogError::Corrupt { segment: 1, .. })
    ));
    // Salvage keeps what is left of the snapshot and closes it.
    let (entries, _) = salvage(&mut medium).unwrap();
    assert_eq!(entries, vec![part("state")]);
}

#[test]
fn a_snapshot_with_a_lost_first_segment_is_corrupt() {
    let second = join(&[header(SNAPSHOT, 3, 2, 70), record(3, END, 9, b"")]);
    let mut medium = image(GEOMETRY, &[vec![], second]);
    assert!(matches!(open(&mut medium), Err(LogError::Corrupt { .. })));
    assert_eq!(salvage(&mut medium).map(|(e, _)| e), Ok(vec![]));
}

#[test]
fn interrupted_erases_of_old_segments_are_finished() {
    let old = join(&[header(0, 1, 0, 0), record(1, DATA, 1, b"old")]);
    let snapshot = join(&[
        header(FIRST | SNAPSHOT, 2, 1, old.len() as u32),
        record(2, PART, 2, b"new"),
        record(2, END, 3, b""),
        record(2, DATA, 4, b"more"),
    ]);
    let mut medium = image(GEOMETRY, &[old, snapshot]);
    assert_eq!(
        open(&mut medium),
        Ok((vec![part("new"), data("more")], Tail::Clean, 0))
    );
    assert!(medium.segment(0).iter().all(|&b| b == 0xFF));
}

#[test]
fn salvage_of_a_healthy_log_changes_nothing() {
    let segment = join(&[header(0, 1, 0, 0), record(1, DATA, 1, b"a")]);
    let mut medium = image(GEOMETRY, &[segment]);
    assert_eq!(salvage(&mut medium), Ok((vec![data("a")], 0)));
}

#[test]
fn salvage_needs_a_free_segment_to_fence_off_damage() {
    let limits = LogLimits {
        max_record: 40,
        reserve_segments: 0,
    };
    let mut medium = MemoryMedium::new(Geometry {
        segments: 1,
        ..GEOMETRY
    });
    let (mut log, _) = Log::open(&mut medium, limits, &mut |_, _| {}).unwrap();
    log.append(b"a").unwrap();
    log.append(b"b").unwrap();
    drop(log);
    medium.flip_bit(0, 52, 0);
    let got = Log::open_salvage(&mut medium, limits, &mut |_, _| {}).map(|_| ());
    assert_eq!(got, Err(LogError::Full));
}

/// A torn segment takes no more records, so it offers no free space.
#[test]
fn a_torn_segment_offers_no_space() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    log.append(b"a").unwrap();
    let whole = log.free_bytes();
    drop(log);
    medium.overwrite(0, 65, &[0]);
    let (log, recovery) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    assert_eq!(recovery.tail, Tail::Torn);
    let spare = u64::from(GEOMETRY.segment_bytes - 40);
    assert_eq!(
        log.free_bytes(),
        whole - (u64::from(GEOMETRY.segment_bytes) - 65)
    );
    assert_eq!(log.free_bytes() % spare, 0);
}

/// The fake medium keeps each segment's unsynced bytes apart, and stays dead.
#[test]
fn the_faulty_medium_tracks_segments_apart_and_stays_dead() {
    let mut faults = FaultPlan::new();
    faults.queue(MediumOp::Read, MediumEffect::CrashBefore);
    let mut medium = FaultyMedium::new(MemoryMedium::new(GEOMETRY), faults);
    medium.append(0, 0, b"lost").unwrap();
    medium.append(1, 0, b"kept").unwrap();
    medium.sync(1).unwrap();
    let mut buf = [0; 4];
    assert_eq!(medium.read(0, 0, &mut buf), Err(MediumError::Crashed));
    assert_eq!(medium.read(0, 0, &mut buf), Err(MediumError::Crashed));
    assert_eq!(medium.sync(0), Err(MediumError::Crashed));
    assert_eq!(medium.erase(1), Err(MediumError::Crashed));
    let after = medium.reboot_keeping(&mut |_| false);
    assert_eq!(&after.segment(0)[..4], &[0xFF; 4]);
    assert_eq!(&after.segment(1)[..4], b"kept");
}

/// Two half-written headers cannot come from one crash, so `open` refuses;
/// salvage clears them, marked, even when one of them must hold the mark.
#[test]
fn surplus_half_headers_are_salvaged() {
    let half = b"RLG1".to_vec();
    for (segments, spare) in [(4u16, true), (3, false)] {
        let geometry = Geometry {
            segments,
            ..GEOMETRY
        };
        let mut medium = image(
            geometry,
            &[
                [header(0, 1, 0, 0), record(1, DATA, 1, b"a")].concat(),
                half.clone(),
                half.clone(),
            ],
        );
        assert_eq!(
            open(&mut medium),
            Err(LogError::Corrupt {
                segment: 2,
                offset: 0
            }),
            "{spare}"
        );
        let limits = LogLimits {
            reserve_segments: 1,
            ..LIMITS
        };
        // With no erased segment and nothing else wrong, erasing a remnant
        // alone would make the log open unmarked: refuse.
        let got = Log::open_salvage(&mut medium, limits, &mut |_, _| {}).map(|x| x.1.salvaged);
        assert_eq!(
            got,
            if spare { Ok(true) } else { Err(LogError::Full) },
            "{spare}"
        );
    }
}

/// A snapshot whose first segment is gone is never taken for a whole one, and
/// salvage goes back to what is older and complete.
#[test]
fn a_headless_snapshot_is_skipped() {
    let mut medium = image(
        GEOMETRY,
        &[
            [header(0, 1, 0, 0), record(1, DATA, 1, b"a")].concat(),
            [header(SNAPSHOT, 3, 2, 40), record(3, END, 9, b"")].concat(),
        ],
    );
    assert!(matches!(open(&mut medium), Err(LogError::Corrupt { .. })));
    let (entries, _) = salvage(&mut medium).unwrap();
    assert_eq!(entries, vec![data("a")]);
}

/// A good record with an older number after a bad one is left-over bytes, not
/// a later write: the bad one is a torn tail.
#[test]
fn an_older_record_after_a_torn_one_is_not_damage() {
    let mut bad = record(1, DATA, 8, b"torn");
    *bad.last_mut().unwrap() ^= 1;
    let mut medium = image(
        GEOMETRY,
        &[[
            header(0, 1, 0, 0),
            record(1, DATA, 7, b"a"),
            bad,
            record(1, DATA, 3, b"old"),
        ]
        .concat()],
    );
    let (entries, tail, _) = open(&mut medium).unwrap();
    assert_eq!((entries, tail), (vec![data("a")], Tail::Torn));
}
