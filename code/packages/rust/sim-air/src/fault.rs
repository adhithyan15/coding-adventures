//! Injected faults and scripted changes of the world (RAD01 sections 5.5, 7).
//!
//! A *rule* acts on frames of one directed link (or of many) while it is in
//! force. It applies after the medium: a frame the air already lost is not
//! there to drop. Every rule must say when it ends.
//!
//! A rule has **fired** only once what it asks for is really done to a frame
//! (see [`crate::Air::finish`]). Rules that match one frame combine like this:
//!
//! | rules | what counts |
//! |---|---|
//! | a `Drop` with anything | only the `Drop` |
//! | several `Delay` | all: the delays add |
//! | several `Copies`, or several `Reorder` | the one added last |
//! | `Reorder` with `Delay` or `Copies` | all, the last two when the held frame is released |
//! | `Truncate` that cuts nothing | not it |
//! | `FlipBit` of an empty frame, of a bit later cut off, or undone by a second flip | not it |

use alloc::vec::Vec;

use crate::{Channel, DeviceId, Link};

/// Names a rule, to clear it or to report that it never fired.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuleId(pub usize);

/// When a rule stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Until {
    /// For frames sent before this air time.
    At(u64),
    /// Until [`Action::Clear`] or [`crate::Air::clear`].
    Cleared,
    /// Never.
    Forever,
}

/// What is done to a frame the air delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Lose it.
    Drop,
    /// Hand it over this many nanoseconds late, at least 1.
    Delay(u64),
    /// Hand it over this many times in all, 2 to 16.
    Copies(u8),
    /// Hold it until `after` later frames of the same link were handed over,
    /// or until `deadline_ns` has passed.
    Reorder {
        /// Frames to wait for, at least 1.
        after: u8,
        /// The longest hold, at least 1.
        deadline_ns: u64,
    },
    /// Flip one bit; the offset is taken modulo the frame's bits.
    FlipBit(u32),
    /// Cut it to at most this many bytes.
    Truncate(u16),
}

/// One fault rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    /// The sender, or any.
    pub from: Option<DeviceId>,
    /// The receiver, or any.
    pub to: Option<DeviceId>,
    /// Frames sent from this air time.
    pub from_ns: u64,
    /// And until when.
    pub until: Until,
    /// Matching frames let through first.
    pub skip: u32,
    /// The chance of each later matching frame, in parts per billion.
    pub chance_ppb: u32,
    /// What happens to it.
    pub effect: Effect,
    /// A rule that may stay unused without failing the run.
    pub optional: bool,
}

impl Rule {
    /// `effect` on every frame of every link, for ever. Narrow it with struct
    /// update syntax.
    pub fn always(effect: Effect) -> Self {
        Self {
            from: None,
            to: None,
            from_ns: 0,
            until: Until::Forever,
            skip: 0,
            chance_ppb: 1_000_000_000,
            effect,
            optional: false,
        }
    }

    pub(crate) fn sound(&self) -> bool {
        let effect = match self.effect {
            Effect::Copies(k) => (2..=16).contains(&k),
            Effect::Reorder { after, deadline_ns } => {
                after >= 1 && ((deadline_ns >= 1) | flawed!(accepts_a_null_hold))
            }
            Effect::Delay(ns) => (ns >= 1) | flawed!(accepts_a_null_hold),
            _ => true,
        };
        effect && self.chance_ppb <= 1_000_000_000
    }
}

/// A scripted change, at a set air time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Cut these devices off from all the others.
    Partition(Vec<DeviceId>),
    /// End any partition.
    Heal,
    /// End a rule.
    Clear(RuleId),
    /// Set or remove one direction of a link.
    SetLink(DeviceId, DeviceId, Option<Link>),
    /// Tune a radio, or switch it off (which loses what it had queued).
    Listen(DeviceId, Option<Channel>),
    /// Move a device clock forward.
    Jump(DeviceId, u64),
    /// Change a device clock's drift, in parts per billion.
    Drift(DeviceId, i32),
}
