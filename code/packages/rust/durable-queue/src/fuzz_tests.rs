//! E4 (c): the record decoder on arbitrary bytes (1,000,000 cases in the
//! release run, a tenth in debug). Whatever it accepts must re-encode to the
//! same bytes: there is one spelling of every record.

extern crate std;

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::vec;
use std::vec::Vec;

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use idempotency_store::{Fingerprint, Key, Op, Outcome};
use schedule_policy::{Cost, ItemId, Priority, WallSecs};

use crate::record::{
    decode, worst_history, worst_message, Delivery, Envelope, MessageRec, Record, Summary,
    MAX_OWNER, META, WORST_KEY, WORST_LATEST, WORST_SUBSCRIBER,
};
use crate::types::*;

coding_adventures_test_bootstrap::install_counting_allocator!();

const SCALE: usize = if cfg!(debug_assertions) { 10 } else { 1 };

/// One of each record, with every optional field present and every bounded
/// field at its longest.
fn longest() -> Vec<Record> {
    let key = Key::new(&[8; 64]).unwrap();
    let topic = TopicId::new(&[1; 32]).unwrap();
    let name = SubscriptionId::new(&[2; 32]).unwrap();
    let compact = CompactKey::new(&[3; 32]).unwrap();
    let id = ItemId(u64::MAX);
    let at = Some(u64::MAX);
    let env = Envelope {
        id,
        topic: topic.clone(),
        priority: Priority(u16::MAX),
        deadline: Some(WallSecs(u64::MAX)),
        cost: Cost(u32::MAX),
        expires: Some(WallSecs(u64::MAX)),
        latest: Some((compact.clone(), u64::MAX)),
        key: key.clone(),
        fp: Fingerprint([9; 32]),
        replay_of: Some((id, Some(name.clone()))),
        meta: vec![1; 16],
    };
    let delivery = |n: u8| {
        let delivery = Delivery {
            state: DeliveryState::Dead {
                reason: DeadReason::Expired,
                at: Some(WallSecs(u64::MAX)),
            },
            failures: u8::MAX,
            fence: u64::MAX,
            hold: Some(HoldReason::Torn),
        };
        (SubscriptionId::new(&[n; 32]), delivery)
    };
    let subscription = name.clone();
    vec![
        Record::Open {
            epoch: 3,
            at,
            incarnation: 5,
        },
        Record::Publish {
            env: env.clone(),
            at,
            payload: vec![4; 16],
        },
        Record::Subscribe {
            topic: topic.clone(),
            subscription: name.clone(),
        },
        Record::Claim {
            id,
            subscription: subscription.clone(),
            fence: 1,
        },
        Record::Release {
            id,
            subscription: subscription.clone(),
            hold: Some(HoldReason::Torn),
            at,
        },
        Record::LossesSeen,
        Record::Unhold {
            id,
            subscription: subscription.clone(),
        },
        Record::Ack {
            id,
            subscription: subscription.clone(),
            hold_key: true,
            at,
        },
        Record::Complete {
            id,
            subscription: subscription.clone(),
            at: None,
        },
        Record::Cancel { id, at },
        Record::Reprioritize {
            id,
            priority: Priority(1),
            deadline: Some(WallSecs(2)),
        },
        Record::Transfer {
            id,
            topic: topic.clone(),
            at,
        },
        Record::LeaseExpired {
            id,
            subscription: subscription.clone(),
            hold: true,
            at: None,
        },
        Record::Expire { id, at },
        Record::Exhaust {
            id,
            subscription,
            at,
        },
        Record::Discard {
            id,
            subscription: None,
            at,
        },
        Record::ExpireKey { key: key.clone() },
        Record::Message(MessageRec {
            env,
            expired: true,
            fences: u64::MAX,
            deliveries: vec![delivery(4), delivery(5)],
            payload: vec![4; 16],
        }),
        Record::Meta {
            next_id: u64::MAX,
            epoch: u64::MAX,
            incarnation: u64::MAX,
            owner: Some(vec![7; MAX_OWNER]),
            losses: vec![
                Loss {
                    cause: HoldReason::Torn,
                    discarded_bytes: 1,
                    epoch: 2,
                },
                Loss {
                    cause: HoldReason::Salvaged,
                    discarded_bytes: u32::MAX,
                    epoch: u64::MAX,
                },
            ],
        },
        Record::Key {
            op: Op::Complete {
                key,
                fp: Fingerprint([9; 32]),
                outcome: Outcome::new(&[1; 9]).unwrap(),
                at,
            },
        },
        Record::History(Summary {
            id,
            topic: topic.clone(),
            state: MessageState::Acked,
            acked: vec![(delivery(4).0, 1), (delivery(5).0, 2)],
            meta: vec![1; 16],
        }),
        Record::Subscriber {
            topic: topic.clone(),
            subscription: name,
        },
        Record::Latest {
            topic,
            key: compact,
            sequence: u64::MAX,
        },
    ]
}

#[test]
fn every_record_round_trips_and_no_prefix_does() {
    for record in longest() {
        let bytes = record.encode();
        assert_eq!(decode(&bytes).as_ref(), Ok(&record));
        for n in 0..bytes.len() {
            assert!(decode(&bytes[..n]).is_err(), "{n}");
        }
        let mut longer = bytes.clone();
        longer.push(0);
        assert!(decode(&longer).is_err());
    }
}

/// The space promise rests on these: no snapshot record is longer than its
/// bound.
#[test]
fn no_record_is_longer_than_its_bound() {
    for record in longest() {
        let len = record.encode().len();
        let bound = match record {
            Record::Message(_) => worst_message(64, 16, 2, 16),
            Record::Meta { .. } => 1 + MAX_OWNER + META,
            Record::Key { .. } => WORST_KEY,
            Record::History(_) => worst_history(16, 2),
            Record::Subscriber { .. } => WORST_SUBSCRIBER,
            Record::Latest { .. } => WORST_LATEST,
            _ => continue,
        };
        assert!(len <= bound, "{record:?}: {len} > {bound}");
    }
}

#[test]
fn decode_on_arbitrary_bytes() {
    let seeds: Vec<Vec<u8>> = longest().iter().map(Record::encode).collect();
    let options = FuzzOptions {
        max_iterations: 1_000_000 / SCALE,
        seed: 0xD002_00E3,
        max_input_len: 512,
        base_energy: 10,
    };
    let report = fuzz_target(&seeds, &options, |input, coverage| {
        let (outcome, stats) = measure(|| {
            catch_unwind(AssertUnwindSafe(|| match decode(input) {
                Ok(record) => {
                    assert!(record.encode() == input, "not canonical");
                    usize::from(input[1])
                }
                Err(e) => 64 + e as usize,
            }))
        });
        match outcome {
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec!["decode".into()],
            },
            Ok(edge) => {
                coverage.record_edge(edge);
                match stats.is_none_or(|s| s.bytes_allocated > 16 * 1024) {
                    true => FuzzOutcome::Oom,
                    false => FuzzOutcome::Pass,
                }
            }
        }
    });
    assert_eq!(report.iterations, options.max_iterations);
    assert!(
        report.is_clean(),
        "crashes={} ooms={}",
        report.crashes.len(),
        report.ooms
    );
}
