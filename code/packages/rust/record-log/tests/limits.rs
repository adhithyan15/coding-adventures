//! `Full` from a number running out leaves the medium exactly as it was: the
//! check comes before the first write or erase.

mod common;

use common::{header, image, record, DATA, FIRST, LIMITS, PART, SNAPSHOT};
use record_log::{
    Geometry, Log, LogError, MediumError, MemoryMedium, Position, RecordReader, SnapshotSource,
};

type Error = LogError<MediumError>;

const GEOMETRY: Geometry = Geometry {
    segments: 6,
    ..common::GEOMETRY
};

fn bytes(medium: &MemoryMedium) -> Vec<Vec<u8>> {
    (0..GEOMETRY.segments)
        .map(|s| medium.segment(s).to_vec())
        .collect()
}

fn salvage_is_full_and_changes_nothing(segments: &[Vec<u8>]) {
    let mut medium = image(GEOMETRY, segments);
    let before = bytes(&medium);
    let got = Log::open_salvage(&mut medium, LIMITS, &mut |_, _| {}).map(|_| ());
    assert_eq!(got, Err(Error::Full));
    assert_eq!(bytes(&medium), before);
}

#[test]
fn salvage_with_no_generation_left() {
    salvage_is_full_and_changes_nothing(&[
        [
            header(0, u64::MAX, 0, 0),
            record(u64::MAX, DATA, 1, b"a"),
            b"junk".to_vec(),
        ]
        .concat(),
        // Something unexplained, so that there is damage to cut.
        b"????".to_vec(),
    ]);
}

#[test]
fn salvage_with_no_number_left() {
    for lsn in [u64::MAX, u64::MAX - 1] {
        salvage_is_full_and_changes_nothing(&[
            [header(0, 1, 0, 0), record(1, DATA, lsn, b"a")].concat(),
            b"????".to_vec(),
        ]);
    }
    // The dropped numbers count too.
    salvage_is_full_and_changes_nothing(&[
        [header(0, 1, 0, 0), record(1, DATA, 1, b"a")].concat(),
        [header(0, 3, 2, 0), record(3, DATA, u64::MAX, b"c")].concat(),
    ]);
}

/// An open that would have to write a number first refuses before it erases.
#[test]
fn open_with_no_number_left_erases_nothing() {
    let mut medium = image(
        GEOMETRY,
        &[
            [header(0, 1, 0, 0), record(1, DATA, 1, b"a")].concat(),
            [
                header(SNAPSHOT | FIRST, 2, 1, 57),
                record(2, PART, u64::MAX - 1, b"a"),
            ]
            .concat(),
        ],
    );
    let before = bytes(&medium);
    let got = Log::open(&mut medium, LIMITS, &mut |_, _| {}).map(|_| ());
    assert_eq!(got, Err(Error::Full));
    assert_eq!(bytes(&medium), before);
}

struct One(bool);

impl SnapshotSource<MediumError> for One {
    fn next(
        &mut self,
        _old: &mut dyn RecordReader<MediumError>,
        out: &mut Vec<u8>,
    ) -> Result<bool, Error> {
        out.push(1);
        Ok(std::mem::take(&mut self.0))
    }

    fn placed(&mut self, _at: Position) {}
}

/// A compaction with no number for its first record writes no header either,
/// and does not poison the log.
#[test]
fn compaction_with_no_number_left_writes_nothing() {
    let mut medium = image(
        GEOMETRY,
        &[[header(0, 1, 0, 0), record(1, DATA, u64::MAX - 1, b"a")].concat()],
    );
    let before = bytes(&medium);
    let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    assert_eq!(log.compact(&mut One(true)), Err(Error::Full));
    assert_eq!(log.compact(&mut One(false)), Err(Error::Full));
    drop(log);
    assert_eq!(bytes(&medium), before);
}
