//! The `RecordStore` seam: `Log` behind the trait, and every effect the fake
//! store can inject, each followed by recovery through a clean source.

use fault_plan::FaultPlan;
use record_log::{
    Entry, FaultyRecordStore, Geometry, LogError, LogLimits, LogSource, MemoryMedium, Position,
    RecordReader, RecordSource, RecordStore, SnapshotSource, StoreEffect, StoreOp,
};

const GEOMETRY: Geometry = Geometry {
    segments: 8,
    segment_bytes: 256,
    erased: 0xFF,
    write_unit: 1,
};
const LIMITS: LogLimits = LogLimits {
    max_record: 32,
    reserve_segments: 2,
};

type Error = <MemoryMedium as record_log::LogMedium>::Error;
type Plan = FaultPlan<StoreOp, StoreEffect<Error>>;

fn source(medium: &mut MemoryMedium) -> LogSource<&mut MemoryMedium> {
    LogSource {
        medium,
        limits: LIMITS,
    }
}

fn contents(medium: &mut MemoryMedium) -> Vec<Vec<u8>> {
    let mut seen = Vec::new();
    source(medium)
        .replay(&mut |_, entry| {
            let (Entry::Snapshot(b) | Entry::Record(b)) = entry;
            seen.push(b.to_vec());
        })
        .expect("a clean source opens");
    seen
}

/// Snapshots the records at the given positions, reading each one back.
struct Keep(Vec<Position>);

impl SnapshotSource<Error> for Keep {
    fn next(
        &mut self,
        old: &mut dyn RecordReader<Error>,
        out: &mut Vec<u8>,
    ) -> Result<bool, LogError<Error>> {
        if self.0.is_empty() {
            return Ok(false);
        }
        old.read(self.0.remove(0), out)?;
        Ok(true)
    }

    fn placed(&mut self, _: Position) {}
}

fn filled() -> MemoryMedium {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let (mut log, _) = source(&mut medium).replay(&mut |_, _| {}).unwrap();
    assert!(RecordStore::free_bytes(&log) > 0);
    for record in [b"one".as_slice(), b"two"] {
        RecordStore::append(&mut log, record).unwrap();
    }
    medium
}

#[test]
fn replay_faults() {
    for effect in [
        StoreEffect::Fail(LogError::Poisoned),
        StoreEffect::LostReply(LogError::Full),
    ] {
        let mut medium = filled();
        let mut plan = Plan::new();
        plan.queue(StoreOp::Replay, effect);
        let faulty = FaultyRecordStore::new(source(&mut medium), &mut plan);
        assert_eq!(faulty.geometry(), GEOMETRY);
        assert_eq!(faulty.limits(), LIMITS);
        assert!(faulty.replay(&mut |_, _| panic!("nothing")).is_err());
        assert_eq!(contents(&mut medium).len(), 2);
    }
    for (effect, want) in [
        (
            StoreEffect::Damage { record: 1, byte: 3 },
            vec![b"one".to_vec(), vec![b't' ^ 0x41, b'w', b'o']],
        ),
        (StoreEffect::Omit { record: 0 }, vec![b"two".to_vec()]),
    ] {
        let mut medium = filled();
        let mut plan = Plan::new();
        plan.queue(StoreOp::Replay, effect);
        let mut seen = Vec::new();
        FaultyRecordStore::new(source(&mut medium), &mut plan)
            .replay(&mut |_, entry| {
                let (Entry::Snapshot(b) | Entry::Record(b)) = entry;
                seen.push(b.to_vec());
            })
            .unwrap();
        assert_eq!(seen, want);
        assert_eq!(contents(&mut medium), [b"one".to_vec(), b"two".to_vec()]);
    }
}

#[test]
fn append_read_and_compact_faults() {
    let mut medium = filled();
    let mut plan = Plan::new();
    plan.queue(StoreOp::Append, StoreEffect::Fail(LogError::Full));
    plan.queue(StoreOp::Append, StoreEffect::LostReply(LogError::Poisoned));
    plan.queue(StoreOp::Read, StoreEffect::Fail(LogError::BadPosition));
    plan.queue(StoreOp::Read, StoreEffect::Damage { record: 0, byte: 0 });
    plan.queue(StoreOp::Compact, StoreEffect::Fail(LogError::Full));
    plan.queue(StoreOp::Compact, StoreEffect::Damage { record: 0, byte: 0 });
    plan.queue(StoreOp::Compact, StoreEffect::LostReply(LogError::Poisoned));
    let (mut store, _) = FaultyRecordStore::new(source(&mut medium), &mut plan)
        .replay(&mut |_, _| {})
        .unwrap();
    assert_eq!(store.append(b"no"), Err(LogError::Full));
    assert_eq!(store.append(b"yes"), Err(LogError::Poisoned));
    let at = store.append(b"four").unwrap();
    let mut out = Vec::new();
    assert_eq!(store.read(at, &mut out), Err(LogError::BadPosition));
    store.read(at, &mut out).unwrap();
    assert_eq!(out, [b'f' ^ 0x41, b'o', b'u', b'r']);
    store.read(at, &mut out).unwrap();
    assert_eq!(out, b"four");
    assert!(store.free_bytes() > 0);
    assert_eq!(store.compact(&mut Keep(vec![at])), Err(LogError::Full));
    // Damaged while compacting: the damage is what gets written.
    store.compact(&mut Keep(vec![at])).unwrap();
    drop(store);
    assert_eq!(contents(&mut medium), [vec![b'f' ^ 0x41, b'o', b'u', b'r']]);
    // A compaction that happened but said it failed.
    let mut positions = Vec::new();
    let mut plan = Plan::new();
    plan.queue(StoreOp::Compact, StoreEffect::LostReply(LogError::Poisoned));
    let (mut store, _) = FaultyRecordStore::new(source(&mut medium), &mut plan)
        .replay(&mut |at, _| positions.push(at))
        .unwrap();
    assert_eq!(store.compact(&mut Keep(vec![])), Err(LogError::Poisoned));
    drop(store);
    assert!(contents(&mut medium).is_empty());
}
