//! # schedule-policy
//!
//! Which waiting item goes next (spec `code/specs/DQ03-schedule-policy.md`).
//!
//! A pure, deterministic ordering layer for any set of waiting work. An
//! application gives items a priority, an optional deadline and a cost; a
//! **policy** turns those into a [`Rank`]; a [`ReadyIndex`] answers "what is
//! first now" at bounded cost. It performs no I/O, reads no clock and knows
//! nothing about what the items are.
//!
//! Think of an emergency-room waiting list. *Who is seen next* is a rule
//! (the policy); *the list kept sorted by that rule* is the index. Changing the
//! rule does not change how the list is kept, and changing the list does not
//! change the rule.
//!
//! ```
//! use schedule_policy::{
//!     Cost, Filter, IndexConfig, ItemId, ItemOrder, Pick, Priority, ReadyIndex, StrictPriority,
//!     WallSecs,
//! };
//!
//! let config = IndexConfig { capacity: 10, cost_bounds: vec![], max_scan: 8 };
//! let mut ready = ReadyIndex::new(Box::new(StrictPriority), config).unwrap();
//! let item = |id, priority| ItemOrder {
//!     id: ItemId(id),
//!     priority: Priority(priority),
//!     deadline: None,
//!     cost: Cost(1),
//! };
//! ready.insert(item(1, 0), WallSecs(0)).unwrap();
//! ready.insert(item(2, 9), WallSecs(0)).unwrap(); // later, but urgent
//! assert_eq!(ready.first(WallSecs(0), &Filter::ALL), Pick::Item(ItemId(2)));
//! ```

#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

// Generated from the manifest and not edited by hand.
#[rustfmt::skip]
pub mod capabilities;

mod index;
mod laws;
mod policy;

#[cfg(test)]
mod property_tests;

pub use crate::index::{Filter, IndexConfig, IndexError, Pick, ReadyIndex, MAX_BUCKET_BOUNDS};
pub use crate::laws::{check_laws, LawViolation};
pub use crate::policy::{
    Aging, Cost, DueWindow, EarliestDeadline, Escalate, Fifo, ItemId, ItemOrder, OrderingPolicy,
    Priority, Rank, Ranked, Stage, StrictPriority, ValueDensity, WallSecs, MAX_STAGES,
    MAX_TRANSITIONS,
};

/// Compiles and runs the README's example with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
