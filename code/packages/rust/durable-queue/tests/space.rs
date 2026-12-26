//! The space promise: a queue that accepted its messages can always compact
//! them, and a queue that could not is refused at `open`.

mod support;

use durable_queue::*;
use record_log::{Geometry, LogLimits, MemoryMedium};
use support::*;

fn open_with(
    medium: &mut MemoryMedium,
    reserve: u16,
    config: QueueConfig,
) -> Result<(Q<&mut MemoryMedium>, Reopened), QueueError<record_log::MediumError>> {
    let limits = LogLimits {
        max_record: 440,
        reserve_segments: reserve,
    };
    Queue::open(
        medium,
        limits,
        config,
        Box::new(Plain),
        Box::new(Hand::default()),
    )
}

fn small() -> QueueConfig {
    QueueConfig {
        max_payload: 100,
        history: 2,
        max_compact_keys: 1,
        retention: Retention {
            max_entries: 8,
            max_completed: 2,
            max_age: None,
            min_age: None,
        },
        ..config()
    }
}

fn message(n: u8, payload: &[u8]) -> Publish<'_> {
    Publish {
        key: Key::new(&[n; 8]).unwrap(),
        fingerprint: Fingerprint([n; 32]),
        topic: topic(),
        priority: Priority(0),
        deadline: None,
        cost: Cost(1),
        expires: None,
        latest: None,
        meta: b"",
        payload,
    }
}

/// Over many segment sizes, with the smallest reserve `open` accepts: fill the
/// queue until it says `Full`; compaction must then still work. (A segment
/// header counted too short shows up at some size.)
#[test]
fn whatever_publish_accepted_still_compacts() {
    let mut filled = 0;
    for segment_bytes in 470..900 {
        let geometry = Geometry {
            segments: 40,
            segment_bytes,
            erased: 0xFF,
            write_unit: 1,
        };
        for reserve in 2..19 {
            let mut medium = MemoryMedium::new(geometry);
            let Ok((mut q, _)) = open_with(&mut medium, reserve, small()) else {
                continue;
            };
            q.subscribe(&topic(), &reader()).unwrap();
            let mut n = 0;
            loop {
                match q.publish(message(n, &[n; 100])) {
                    Ok(_) => n += 1,
                    Err(QueueError::Full) => break,
                    Err(e) => panic!("{segment_bytes}/{reserve}: {e:?}"),
                }
            }
            assert_eq!(q.compact(), Ok(()), "{segment_bytes}/{reserve} after {n}");
            filled += 1;
        }
    }
    assert!(filled > 400, "{filled}");
}

/// The log holds more than a new, smaller configuration can snapshot. The
/// empty-queue rules still pass, so only looking at the contents catches it.
#[test]
fn a_queue_whose_messages_no_longer_fit_is_refused_and_left_alone() {
    let geometry = Geometry {
        segments: 40,
        segment_bytes: 600,
        erased: 0xFF,
        write_unit: 1,
    };
    let mut medium = MemoryMedium::new(geometry);
    let (mut q, _) = open_with(&mut medium, 18, small()).unwrap();
    q.subscribe(&topic(), &reader()).unwrap();
    for n in 0..5 {
        q.publish(message(n, &[n; 100])).unwrap();
    }
    drop(q);
    // The smallest reserve an empty queue accepts is too small for five.
    let smallest = (1..18)
        .find(|&r| open_with(&mut MemoryMedium::new(geometry), r, small()).is_ok())
        .unwrap();
    let before: Vec<_> = (0..40).map(|s| medium.segment(s).to_vec()).collect();
    assert_eq!(
        open_with(&mut medium, smallest, small()).err(),
        Some(QueueError::NoRoom)
    );
    let after: Vec<_> = (0..40).map(|s| medium.segment(s).to_vec()).collect();
    assert_eq!(before, after, "nothing was written");
    // The old configuration still opens it.
    let (mut q, _) = open_with(&mut medium, 18, small()).unwrap();
    assert_eq!(q.messages(&topic()).count(), 5);
    assert_eq!(q.compact(), Ok(()));
}

/// Where the reserve has no slack at all, even the owner tag does not fit, and
/// claiming says `Full` instead of promising a snapshot it cannot write.
#[test]
fn an_owner_tag_that_would_not_fit_the_snapshot_is_refused() {
    let mut refused = 0;
    for (segment_bytes, history) in (470..900).flat_map(|s| (0..6).map(move |h| (s, h))) {
        let small = || QueueConfig { history, ..small() };
        let geometry = Geometry {
            segments: 40,
            segment_bytes,
            erased: 0xFF,
            write_unit: 1,
        };
        let smallest =
            (1..19).find(|&r| open_with(&mut MemoryMedium::new(geometry), r, small()).is_ok());
        let Some(reserve) = smallest else { continue };
        let mut medium = MemoryMedium::new(geometry);
        let (mut q, _) = open_with(&mut medium, reserve, small()).unwrap();
        match q.claim_owner(&[7; MAX_OWNER]) {
            Ok(()) => assert_eq!(q.compact(), Ok(())),
            Err(e) => {
                assert_eq!(e, QueueError::Full);
                assert_eq!(q.owner(), None);
                refused += 1;
            }
        }
    }
    assert!(refused > 0);
}
