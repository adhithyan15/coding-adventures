//! # durable-queue
//!
//! Durable publish/subscribe (spec `code/specs/DQ02-durable-queue.md`).
//!
//! A publisher puts an opaque payload on an opaque **topic**; every
//! **subscription** of that topic is offered it under a lease until it is
//! acknowledged, dead-lettered or withdrawn. A lease that ends without an
//! answer is **held** until somebody releases it, unless the topic opts in to
//! at-least-once redelivery ([`LapsePolicy`]). The queue does not know what a message means, who publishes
//! or reads it, or what happened because of it.
//!
//! ```text
//!  publish ──▶ Waiting ──claim_next──▶ Leased ──ack──▶ Acked
//!                ▲                       │  └─ack (key held)─▶ Owned ──complete──▶ Acked
//!                └──release, expiry, reopen (held unless the topic redelivers)
//!  Waiting ──newer sequence──▶ Superseded
//!  Waiting ──expired, too many attempts──▶ Dead ──replay / discard
//! ```
//!
//! ## Example
//!
//! ```
//! # use durable_queue::*;
//! # use record_log::{Geometry, LogLimits, MemoryMedium};
//! # struct Fifos;
//! # impl TopicPolicies for Fifos {
//! #     fn settings(&self, _: &TopicId) -> TopicSettings {
//! #         let index = IndexConfig { capacity: 8, cost_bounds: vec![], max_scan: 8 };
//! #         TopicSettings { max_in_flight: 1, max_attempts: 3, backoff: core::time::Duration::ZERO,
//! #             key_release: KeyRelease::OnAck, lapse: LapsePolicy::Hold, index }
//! #     }
//! #     fn policy(&self, _: &TopicId) -> Box<dyn OrderingPolicy> { Box::new(Fifo) }
//! # }
//! # struct Nonces;
//! # impl NonceSource for Nonces {
//! #     // In an application: the operating system's random source.
//! #     fn nonce(&mut self) -> Option<u64> { Some(7) }
//! # }
//! # struct NoClock;
//! # impl TimeSource for NoClock {
//! #     fn mono(&mut self) -> Ticks { Ticks(0) }
//! #     fn wall(&mut self) -> Option<WallSecs> { None }
//! # }
//! # let geometry = Geometry { segments: 25, segment_bytes: 2048, erased: 0xFF, write_unit: 1 };
//! # let limits = LogLimits { max_record: 1024, reserve_segments: 12 };
//! # let config = QueueConfig { max_messages: 8, max_topics: 2, max_subscriptions: 2,
//! #     max_compact_keys: 4, max_meta: 16, max_payload: 256, lease: None,
//! #     retention: Retention { max_entries: 16, max_completed: 8, max_age: None, min_age: None }, history: 8 };
//! let mut medium = MemoryMedium::new(geometry);
//! let (mut queue, _) = Queue::open(&mut medium, limits, config, Box::new(Fifos), Box::new(NoClock), &mut Nonces)
//!     .unwrap();
//! let topic = TopicId::new(b"a").unwrap();
//! let reader = SubscriptionId::new(b"r").unwrap();
//! queue.subscribe(&topic, &reader).unwrap();
//! queue.publish(Publish {
//!     key: Key::new(b"order-7").unwrap(),
//!     fingerprint: Fingerprint([0; 32]),
//!     topic: topic.clone(),
//!     priority: Priority(0),
//!     deadline: None,
//!     cost: Cost(1),
//!     expires: None,
//!     latest: None,
//!     meta: b"",
//!     payload: b"hello",
//! }).unwrap();
//!
//! let Claim::Message(c) = queue.claim_next(&topic, &reader, &ClaimOptions::default()).unwrap()
//! else {
//!     panic!("there is one");
//! };
//! queue.ack(&c.token).unwrap();
//! let after = queue.get(c.view.id).unwrap().unwrap();
//! assert_eq!(after.state, MessageState::Acked);
//! ```

#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

// Generated from the manifest and not edited by hand.
#[rustfmt::skip]
pub mod capabilities;

mod fence;
mod queue;
mod record;
mod space;
mod state;
mod types;

pub use crate::queue::Queue;
pub use crate::record::MAX_OWNER;
pub use crate::types::*;

// The vocabulary of the crates this one is built from, so that a consumer
// needs only one import list.
pub use idempotency_store::{Fingerprint, Key, Retention};
pub use mono_clock::Ticks;
pub use schedule_policy::{
    Aging, Cost, DueWindow, EarliestDeadline, Escalate, Fifo, IndexConfig, ItemId, OrderingPolicy,
    Priority, Stage, StrictPriority, ValueDensity, WallSecs,
};

/// Compiles and runs the README's example with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;

#[cfg(test)]
mod fuzz_tests;
#[cfg(test)]
mod harness;
#[cfg(test)]
mod lease_tests;
#[cfg(test)]
mod property_tests;
#[cfg(test)]
mod replay_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
extern crate self as durable_queue;
