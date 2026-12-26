//! Inputs, limits and configurations chosen to break things.

#[path = "../src/harness.rs"]
mod common;

use common::*;
use durable_queue::*;
use record_log::{
    Geometry, Log, LogError, LogLimits, MediumError, MemoryMedium, Position, RecordReader,
    SnapshotSource,
};

type Error = QueueError<MediumError>;
type Q<'a> = Queue<Log<&'a mut MemoryMedium>>;

/// The harness's topics with another index capacity and attempt limit.
struct Index(u32, u8);

impl TopicPolicies for Index {
    fn settings(&self, id: &TopicId) -> TopicSettings {
        let mut settings = Topics.settings(id);
        settings.index.capacity = self.0;
        settings.max_attempts = self.1;
        settings
    }
    fn policy(&self, id: &TopicId) -> Box<dyn OrderingPolicy> {
        Topics.policy(id)
    }
}

fn open_with(
    medium: &mut MemoryMedium,
    limits: LogLimits,
    config: QueueConfig,
    clocks: Clocks,
) -> Result<Q<'_>, Error> {
    Queue::open(
        medium,
        limits,
        config,
        Box::new(Topics),
        Box::new(clocks),
        &mut Nonces,
    )
    .map(|(q, _)| q)
}

fn open(medium: &mut MemoryMedium, config: QueueConfig) -> Q<'_> {
    open_with(medium, LIMITS, config, Clocks::default()).unwrap()
}

fn message<'a>(k: &[u8], to: u8, payload: &'a [u8]) -> Publish<'a> {
    Publish {
        key: Key::new(k).unwrap(),
        fingerprint: fp(0),
        topic: topic(to),
        priority: Priority(0),
        deadline: None,
        cost: Cost(1),
        expires: None,
        latest: None,
        meta: b"",
        payload,
    }
}

fn id_of(q: &mut Q<'_>, p: Publish<'_>) -> MessageId {
    match q.publish(p) {
        Ok(Published::New(id)) => id,
        other => panic!("{other:?}"),
    }
}

#[test]
fn configurations_that_cannot_keep_the_space_promise_are_refused() {
    let try_open = |limits: LogLimits, config: QueueConfig, geometry: Geometry| {
        let mut medium = MemoryMedium::new(geometry);
        open_with(&mut medium, limits, config, Clocks::default()).map(|_| ())
    };
    assert_eq!(try_open(LIMITS, config(), GEOMETRY), Ok(()));
    let bad_limits = [
        LogLimits {
            max_record: 300,
            ..LIMITS
        },
        LogLimits {
            reserve_segments: 0,
            ..LIMITS
        },
        LogLimits {
            reserve_segments: 10,
            ..LIMITS
        },
        LogLimits {
            reserve_segments: 1,
            ..LIMITS
        },
    ];
    for limits in bad_limits {
        assert_eq!(
            try_open(limits, config(), GEOMETRY),
            Err(QueueError::BadConfig)
        );
    }
    let bad = [
        QueueConfig {
            max_subscriptions: 0,
            ..config()
        },
        QueueConfig {
            max_payload: 1_000,
            ..config()
        },
        QueueConfig {
            max_meta: u16::MAX,
            ..config()
        },
        QueueConfig {
            history: u16::MAX,
            ..config()
        },
        QueueConfig {
            max_compact_keys: u32::MAX,
            ..config()
        },
    ];
    for config in bad {
        assert_eq!(
            try_open(LIMITS, config, GEOMETRY),
            Err(QueueError::BadConfig)
        );
    }
    let wide = LogLimits {
        max_record: 2_000,
        ..LIMITS
    };
    assert_eq!(
        try_open(wide, config(), GEOMETRY),
        Err(QueueError::Log(LogError::BadGeometry))
    );
}

#[test]
fn a_bad_index_configuration_is_refused_before_anything_is_written() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let (mut q, _) = Queue::open(
        &mut medium,
        LIMITS,
        config(),
        Box::new(Index(0, 0)),
        Box::new(Clocks::default()),
        &mut Nonces,
    )
    .unwrap();
    assert_eq!(
        q.publish(message(b"a", 0, b"")),
        Err(QueueError::Full),
        "no capacity"
    );
    assert_eq!(q.subscribe(&topic(0), &sub(0)), Err(QueueError::BadConfig));
    assert_eq!(q.messages(&topic(0)).count(), 0);
}

#[test]
fn oversized_fields() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut medium, config());
    assert_eq!(
        q.publish(message(b"a", 0, &[0; 33])),
        Err(QueueError::TooLarge)
    );
    let meta = Publish {
        meta: &[0; 5],
        ..message(b"a", 0, b"")
    };
    assert_eq!(q.publish(meta), Err(QueueError::TooLarge));
    for length in [0, 33] {
        assert_eq!(TopicId::new(&vec![0; length]), None);
        assert_eq!(SubscriptionId::new(&vec![0; length]), None);
        assert_eq!(CompactKey::new(&vec![0; length]), None);
    }
    assert_eq!(TopicId::new(&[7; 32]).unwrap().as_bytes(), [7; 32]);
    id_of(&mut q, message(b"a", 0, &[0; 32]));
}

#[test]
fn every_bound_refuses_and_nothing_changes() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut medium, config());
    // Capacity of one topic, then messages of the whole queue.
    for k in 0..4 {
        id_of(&mut q, message(&[b'a', k], 0, b""));
    }
    assert_eq!(q.publish(message(b"b", 0, b"")), Err(QueueError::Full));
    id_of(&mut q, message(b"c", 1, b""));
    assert_eq!(q.publish(message(b"d", 1, b"")), Err(QueueError::Full));
    // Subscriptions of a topic, then topics.
    q.subscribe(&topic(0), &sub(0)).unwrap();
    q.subscribe(&topic(0), &sub(1)).unwrap();
    assert_eq!(q.subscribe(&topic(0), &sub(2)), Err(QueueError::Full));
    q.subscribe(&topic(1), &sub(0)).unwrap();
    assert_eq!(q.subscribe(&topic(2), &sub(0)), Err(QueueError::Full));
}

#[test]
fn compact_keys_are_never_forgotten_and_bounded() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut medium, config());
    let keyed = |k: u8, c: u8| Publish {
        latest: Some((compact(c), 1)),
        ..message(&[b'k', k], 0, b"")
    };
    for n in 0..4 {
        let id = id_of(&mut q, keyed(n, n));
        q.cancel(id).unwrap();
    }
    assert_eq!(q.publish(keyed(4, 4)), Err(QueueError::Full));
    id_of(&mut q, keyed(5, 0));
}

#[test]
fn the_publish_key_table_fills() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let config = QueueConfig {
        retention: Retention {
            max_entries: 2,
            max_completed: 2,
            max_age: None,
            min_age: None,
        },
        ..config()
    };
    let mut q = open(&mut medium, config);
    id_of(&mut q, message(b"1", 0, b""));
    id_of(&mut q, message(b"2", 0, b""));
    assert_eq!(
        q.publish(message(b"3", 0, b"")),
        Err(QueueError::KeyTableFull)
    );
}

/// Publish until refused, then drive every accepted message through the
/// longest life there is: nothing may wedge.
#[test]
fn a_full_medium_can_still_finish_everything_it_accepted() {
    let geometry = Geometry {
        segments: 23,
        segment_bytes: 1024,
        erased: 0x00,
        write_unit: 8,
    };
    let limits = LogLimits {
        max_record: 720,
        reserve_segments: 11,
    };
    let config = QueueConfig {
        max_messages: 1000,
        max_payload: 200,
        ..config()
    };
    let mut medium = MemoryMedium::new(geometry);
    let clocks = Clocks::default();
    let (mut q, _) = Queue::open(
        &mut medium,
        limits,
        config,
        Box::new(Index(1000, 2)),
        Box::new(clocks),
        &mut Nonces,
    )
    .unwrap();
    q.subscribe(&topic(0), &sub(0)).unwrap();
    q.subscribe(&topic(0), &sub(1)).unwrap();
    let mut accepted = Vec::new();
    for k in 0..=255u8 {
        match q.publish(message(&[k; 64], 0, &[k; 200])) {
            Ok(Published::New(id)) => accepted.push(id),
            Err(QueueError::Full | QueueError::KeyTableFull) => break,
            other => panic!("{other:?}"),
        }
    }
    assert!(accepted.len() >= 4, "{}", accepted.len());
    for _ in &accepted {
        for name in [sub(0), sub(1)] {
            let Ok(Claim::Message(c)) = q.claim_next(&topic(0), &name, &Default::default()) else {
                panic!("claimable");
            };
            q.ack(&c.token).unwrap();
        }
        q.compact().unwrap();
    }
    for id in accepted {
        assert!(q
            .get(id)
            .unwrap()
            .is_none_or(|v| v.state == MessageState::Acked));
    }
}

#[test]
fn extreme_times_and_no_clock() {
    let clocks = Clocks::default();
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open_with(&mut medium, LIMITS, config(), clocks.clone()).unwrap();
    let forever = Publish {
        expires: Some(WallSecs(u64::MAX)),
        deadline: Some(WallSecs(u64::MAX)),
        cost: Cost(u32::MAX),
        priority: Priority(u16::MAX),
        ..message(b"a", 0, b"")
    };
    let id = id_of(&mut q, forever);
    q.subscribe(&topic(0), &sub(0)).unwrap();
    assert_eq!(q.maintain(), Ok(vec![]));
    let long = ClaimOptions {
        lease: Some(core::time::Duration::MAX),
        ..Default::default()
    };
    assert!(matches!(
        q.claim_next(&topic(0), &sub(0), &long),
        Ok(Claim::Message(_))
    ));
    clocks.mono.set(u64::MAX / 2_000_000);
    assert_eq!(q.maintain(), Ok(vec![]));
    clocks.wall.set(Some(u64::MAX));
    assert_eq!(
        q.maintain(),
        Ok(vec![]),
        "a leased delivery does not expire"
    );
    assert!(q.get(id).unwrap().unwrap().expired);
}

#[test]
fn budget_accept_and_max_in_flight() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut medium, config());
    q.subscribe(&topic(0), &sub(0)).unwrap();
    for (k, cost) in [(b"a", 5), (b"b", 1), (b"c", 9)] {
        id_of(
            &mut q,
            Publish {
                cost: Cost(cost),
                ..message(k, 0, b"")
            },
        );
    }
    let nothing = |_: &MessageView| false;
    let refuse = ClaimOptions {
        accept: Some(&nothing),
        ..Default::default()
    };
    assert_eq!(
        q.claim_next(&topic(0), &sub(0), &refuse),
        Ok(Claim::NoneEligible {
            scan_limited: false
        })
    );
    let cheap = ClaimOptions {
        budget: Some(Cost(1)),
        ..Default::default()
    };
    let Ok(Claim::Message(c)) = q.claim_next(&topic(0), &sub(0), &cheap) else {
        panic!("one is cheap");
    };
    assert_eq!(c.view.cost, Cost(1));
    let free = ClaimOptions::default();
    q.claim_next(&topic(0), &sub(0), &free).unwrap();
    assert_eq!(
        q.claim_next(&topic(0), &sub(0), &free),
        Ok(Claim::AtCapacity)
    );
    assert_eq!(q.topics().collect::<Vec<_>>(), [topic(0)]);
}

/// One snapshot of hand-written records, then records appended after it.
fn image(snapshot: &[Vec<u8>], records: &[Vec<u8>]) -> MemoryMedium {
    struct Source<'a>(std::slice::Iter<'a, Vec<u8>>);
    impl SnapshotSource<MediumError> for Source<'_> {
        fn next(
            &mut self,
            _: &mut dyn RecordReader<MediumError>,
            out: &mut Vec<u8>,
        ) -> Result<bool, LogError<MediumError>> {
            Ok(self.0.next().map(|r| out.extend_from_slice(r)).is_some())
        }
        fn placed(&mut self, _: Position) {}
    }
    let mut medium = MemoryMedium::new(GEOMETRY);
    let (mut log, _) = Log::open(&mut medium, LIMITS, &mut |_, _| {}).unwrap();
    if !snapshot.is_empty() {
        log.compact(&mut Source(snapshot.iter())).unwrap();
    }
    for r in records {
        log.append(r).unwrap();
    }
    drop(log);
    medium
}

/// A record of version 2: its kind, then numbers, then no optional time.
fn numbered(kind: u8, numbers: &[u64]) -> Vec<u8> {
    let mut r = vec![2, kind];
    for n in numbers {
        r.extend_from_slice(&n.to_le_bytes());
    }
    r
}

/// The snapshot's first record.
fn meta(next_id: u64, epoch: u64) -> Vec<u8> {
    let mut r = numbered(18, &[next_id, epoch, 0]);
    // No owner, no losses.
    r.extend([0, 0]);
    r
}

fn opened(snapshot: &[Vec<u8>], records: &[Vec<u8>]) -> Result<(), Error> {
    let mut medium = image(snapshot, records);
    open_with(&mut medium, LIMITS, config(), Clocks::default()).map(|_| ())
}

#[test]
fn a_log_of_bad_records_is_refused() {
    let bad = Err(QueueError::BadRecord);
    let unknown = Err(QueueError::UnknownRecord);
    // Version 1 logs, which also guarded effects, are not read.
    assert_eq!(opened(&[], &[vec![1, 1]]), unknown);
    assert_eq!(opened(&[], &[vec![2, 99]]), unknown);
    assert_eq!(opened(&[], &[vec![]]), bad);
    // An epoch that does not advance, and trailing bytes.
    let mut open_record = numbered(1, &[0]);
    open_record.push(0);
    assert_eq!(opened(&[], &[open_record.clone()]), bad);
    let mut trailing = numbered(1, &[1]);
    trailing.extend_from_slice(&[0, 0]);
    assert_eq!(opened(&[], &[trailing]), bad);
    // Cancelling what was never published.
    let mut cancel = numbered(9, &[5]);
    cancel.push(0);
    assert_eq!(opened(&[], &[cancel]), bad);
    // A snapshot record among the others, and the reverse.
    assert_eq!(opened(&[], &[meta(1, 0)]), bad);
    let mut first = numbered(1, &[1]);
    first.push(0);
    assert_eq!(opened(&[first], &[]), bad);
    assert_eq!(
        opened(&[meta(1, u64::MAX)], &[]),
        Err(QueueError::Full),
        "the last epoch cannot be followed"
    );
}

#[test]
fn id_exhaustion() {
    let mut medium = image(&[meta((1 << 62) + 1, 0)], &[]);
    let mut q = open(&mut medium, config());
    assert_eq!(q.publish(message(b"a", 0, b"")), Err(QueueError::Full));
}

#[test]
fn a_lowered_capacity_is_refused_not_lost() {
    let mut medium = MemoryMedium::new(GEOMETRY);
    let mut q = open(&mut medium, config());
    q.subscribe(&topic(0), &sub(0)).unwrap();
    id_of(&mut q, message(b"a", 0, b""));
    id_of(&mut q, message(b"b", 0, b""));
    drop(q);
    let lowered = Queue::open(
        &mut medium,
        LIMITS,
        config(),
        Box::new(Index(1, 2)),
        Box::new(Clocks::default()),
        &mut Nonces,
    );
    assert!(matches!(lowered, Err(QueueError::BadConfig)));
    let q = open(&mut medium, config());
    assert_eq!(q.messages(&topic(0)).count(), 2);
}
