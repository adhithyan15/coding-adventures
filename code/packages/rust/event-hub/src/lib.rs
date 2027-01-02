//! # event-hub
//!
//! Typed events from one publisher to a bounded number of subscribers, and the
//! latest state for whoever arrives late
//! (spec `code/specs/EVT00-event-hub.md`).
//!
//! ## The idea: a notice board, not a phone call
//!
//! With *callbacks*, publishing is like phoning every subscriber in turn: one
//! who keeps talking holds up everybody behind, and one who calls back while
//! you are still dialling leaves you in a muddle.
//!
//! This hub is a notice board with one small tray per subscriber. Publishing
//! drops a copy into each tray and walks away. Subscribers empty their tray
//! when it suits them (*pull*). The tray has a fixed size; when it overflows,
//! something is thrown away, **and a note saying how many is left in the exact
//! place where they are missing**:
//!
//! ```text
//!   published:           1  2  3  4  5          (tray holds 3)
//!
//!   DropOldest reads:    Lagged{2}  3  4  5     keep the newest
//!   DropNewest reads:    1  2  3  Lagged{2}     keep the oldest
//! ```
//!
//! So with the default numbering a subscriber that counts can always say which
//! sequence number comes next: after an event it is that number plus one, and
//! after `Lagged` it has moved on by exactly `missed`. (An injected
//! [`SeqSource`] may leave holes; those are numbering, not loss.)
//!
//! ## Catching up: events are changes, state is remembered
//!
//! A subscriber that joins late (or lagged) cannot replay history, because
//! none is kept. Instead the publisher keeps the *latest state* in a
//! [`Retained`], stamped with the sequence number it reflects:
//!
//! ```
//! use event_hub::{HubTag, Delivery, Hub, HubLimits, Overflow, Retained, SubscriptionOptions};
//!
//! let mut hub: Hub<u32> = Hub::new(HubTag(1), HubLimits { max_subscribers: 4, max_capacity: 8 });
//! let mut total: Retained<u32> = Retained::new();
//!
//! // The publisher: publish the change, then remember the state after it.
//! let seq = hub.publish(10);
//! total.set(seq, 10);
//!
//! // A late subscriber: subscribe FIRST, then read the retained state.
//! let options = SubscriptionOptions { capacity: 2, overflow: Overflow::DropOldest };
//! let sub = hub.subscribe(options).unwrap();
//! let (mut upto, mut seen) = total.get().map(|(seq, s)| (seq, *s)).unwrap();
//!
//! let seq = hub.publish(5);
//! total.set(seq, 15);
//! while let Some(delivery) = hub.poll(sub).unwrap() {
//!     match delivery {
//!         // Already part of what we read: do not count it twice.
//!         Delivery::Event { seq, .. } if seq <= upto => {}
//!         Delivery::Event { event, .. } => seen += event,
//!         Delivery::Lagged { .. } => {
//!             (upto, seen) = total.get().map(|(seq, s)| (seq, *s)).unwrap();
//!         }
//!     }
//! }
//! assert_eq!(seen, 15);
//! ```
//!
//! ## What it is not
//!
//! It is not durable: everything is lost on restart. Anything that must survive
//! is asked from its durable owner. It is not thread safe by itself: every
//! method that changes it takes `&mut self`, and a program that needs sharing
//! wraps it in its own lock.

#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

// Generated from the manifest and not edited by hand (hence `rustfmt::skip`:
// the file must stay byte-identical to the generator's output). Its authority
// fields are witnesses that nothing reads yet, hence the allow.
#[allow(dead_code)]
#[rustfmt::skip]
pub mod capabilities;

#[cfg(feature = "fake")]
mod fake;
mod hub;
mod retained;
mod seq;

pub use hub::{
    Delivery, ForeignId, Hub, HubError, HubLimits, HubTag, Overflow, SubId, SubscriptionOptions,
    MAX_SEQ_PROPOSAL,
};
pub use retained::Retained;
pub use seq::{Counter, SeqSource};

#[cfg(feature = "fake")]
pub use fake::{FaultySeqSource, SeqFault};

/// Compiles and runs the README's example with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
