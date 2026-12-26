//! The hub itself: slots, rings and the loss counter.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use crate::seq::{Counter, SeqSource};

/// The two ceilings that bound the hub's memory.
///
/// At most `max_subscribers * max_capacity` events are ever held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HubLimits {
    /// How many subscriptions may exist at once.
    pub max_subscribers: u16,
    /// The largest ring a subscription may ask for.
    pub max_capacity: u16,
}

/// What a full ring throws away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overflow {
    /// Keep the newest events; the gap is before what is still waiting.
    DropOldest,
    /// Keep the oldest events; the gap is after what is still waiting.
    DropNewest,
}

/// How one subscriber wants to be served.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubscriptionOptions {
    /// Ring size, from 1 to the hub's `max_capacity`.
    pub capacity: u16,
    /// What to do when the ring is full.
    pub overflow: Overflow,
}

/// The name of one subscription.
///
/// A slot is reused after `unsubscribe`, so the index alone is not a name: an
/// old holder could read a stranger's events. The *generation* counts how often
/// the slot has been handed out, and an id from an earlier round matches
/// nothing.
///
/// ```text
///   slot 0:  gen 1 (A) ── unsubscribe ──▶ gen 2 (B)
///   A's id (0, gen 1) no longer matches; B's is (0, gen 2)
/// ```
///
/// An id belongs to the hub that issued it; it means nothing to another hub.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SubId {
    index: u16,
    generation: u64,
}

/// What [`Hub::poll`] hands out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Delivery<E> {
    /// One event and its place in the publisher's numbering.
    Event {
        /// 1 for the first event the hub ever published.
        seq: u64,
        /// The event.
        event: E,
    },
    /// `missed` consecutive events were discarded exactly here.
    Lagged {
        /// How many (saturating at `u64::MAX`).
        missed: u64,
    },
}

/// Why a subscription was refused. Nothing changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HubError {
    /// `max_subscribers` subscriptions already exist.
    TooManySubscribers,
    /// The capacity is 0 or above `max_capacity`.
    InvalidCapacity,
    /// The ring could not be allocated.
    Allocation,
}

impl core::fmt::Display for HubError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            HubError::TooManySubscribers => "too many subscribers",
            HubError::InvalidCapacity => "capacity is zero or above the limit",
            HubError::Allocation => "the ring could not be allocated",
        })
    }
}

impl core::error::Error for HubError {}

/// The largest number a [`SeqSource`] may move the hub to.
///
/// Above it the answer is not believed and the hub counts instead. Without a
/// ceiling one answer of `u64::MAX` would leave no larger number, and every
/// later event would repeat it for the life of the hub. The ceiling keeps
/// `2^63` numbers in reserve, which counting one at a time does not use up,
/// while leaving room for sources that start high (a boot epoch in the upper
/// half of the word, say).
pub const MAX_SEQ_PROPOSAL: u64 = 1 << 63;

/// Test-only switches, each bringing back one bug. Production always uses
/// [`Switches::SOUND`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Switches {
    pub skip_one: bool,
    pub miscount_drop: bool,
    pub newest_to_front: bool,
    pub marker_at_wrong_end: bool,
    pub ignore_generation: bool,
    pub unbounded_ring: bool,
    pub trust_source: bool,
    pub no_ceiling: bool,
}

impl Switches {
    pub(crate) const SOUND: Switches = Switches {
        skip_one: false,
        miscount_drop: false,
        newest_to_front: false,
        marker_at_wrong_end: false,
        ignore_generation: false,
        unbounded_ring: false,
        trust_source: false,
        no_ceiling: false,
    };
}

struct Sub<E> {
    ring: VecDeque<(u64, E)>,
    capacity: usize,
    overflow: Overflow,
    /// Events discarded and not yet announced. For `DropOldest` they sit just
    /// before the front of the ring, for `DropNewest` just after its back,
    /// which is why one counter is enough.
    missed: u64,
}

struct Slot<E> {
    generation: u64,
    sub: Option<Sub<E>>,
}

/// A bounded publish/subscribe hub. See the crate documentation.
///
/// Cloning the event is the only code a `publish` runs that is not the hub's
/// own; `E::clone` must not panic (a panic would leave later subscribers
/// without that event and without a `Lagged` for it).
pub struct Hub<E: Clone, Q: SeqSource = Counter> {
    limits: HubLimits,
    source: Q,
    slots: Vec<Slot<E>>,
    last_seq: u64,
    /// Publications for which the source's answer was not used.
    source_faults: u64,
    switches: Switches,
}

impl<E: Clone> Hub<E> {
    /// An empty hub that counts from 1. Allocates nothing.
    pub fn new(limits: HubLimits) -> Self {
        Self::with_source(limits, Counter)
    }

    #[cfg(test)]
    pub(crate) fn with_switches(limits: HubLimits, switches: Switches) -> Self {
        Self::build(limits, Counter, switches)
    }
}

impl<E: Clone, Q: SeqSource> Hub<E, Q> {
    /// An empty hub numbered by `source`.
    pub fn with_source(limits: HubLimits, source: Q) -> Self {
        Self::build(limits, source, Switches::SOUND)
    }

    pub(crate) fn build(limits: HubLimits, source: Q, switches: Switches) -> Self {
        Hub {
            limits,
            source,
            slots: Vec::new(),
            last_seq: 0,
            source_faults: 0,
            switches,
        }
    }

    /// Starts a subscription. It sees events published from now on.
    ///
    /// The whole ring is allocated here, so publishing never has to.
    pub fn subscribe(&mut self, o: SubscriptionOptions) -> Result<SubId, HubError> {
        if o.capacity == 0 || o.capacity > self.limits.max_capacity {
            return Err(HubError::InvalidCapacity);
        }
        // Reuse a freed slot before growing the table.
        let free = self.slots.iter().position(|s| s.sub.is_none());
        let index = free.unwrap_or(self.slots.len());
        if index >= usize::from(self.limits.max_subscribers) {
            return Err(HubError::TooManySubscribers);
        }
        // Do everything that can fail before changing anything.
        let mut ring = VecDeque::new();
        ring.try_reserve_exact(usize::from(o.capacity))
            .map_err(|_| HubError::Allocation)?;
        if free.is_none() {
            self.slots
                .try_reserve(1)
                .map_err(|_| HubError::Allocation)?;
            self.slots.push(Slot {
                generation: 0,
                sub: None,
            });
        }
        let slot = &mut self.slots[index];
        slot.generation += 1;
        slot.sub = Some(Sub {
            ring,
            capacity: usize::from(o.capacity),
            overflow: o.overflow,
            missed: 0,
        });
        Ok(SubId {
            index: index as u16,
            generation: slot.generation,
        })
    }

    /// Ends a subscription and frees its ring. An unknown or stale id does
    /// nothing.
    pub fn unsubscribe(&mut self, id: SubId) {
        if let Some(slot) = self.slot(id) {
            slot.sub = None;
        }
    }

    /// Gives every subscriber a copy of `event` and returns its sequence
    /// number. Never blocks, never fails and never calls subscriber code.
    ///
    /// Sequence numbers are `u64`: at a thousand million events a second they
    /// last more than five centuries, so wrapping is not handled.
    pub fn publish(&mut self, event: E) -> u64 {
        // Never trust the source to move forward.
        let proposed = self.source.next_seq(self.last_seq);
        let floor = self.last_seq.saturating_add(1);
        // Nor to leap to where the numbers run out. An answer is used only if
        // it moves forward and stays at or below the ceiling; counting takes
        // over otherwise, and the refusal is recorded.
        let ceiling = if self.switches.no_ceiling {
            u64::MAX
        } else {
            MAX_SEQ_PROPOSAL.max(floor)
        };
        let seq = if self.switches.trust_source || (floor..=ceiling).contains(&proposed) {
            proposed
        } else {
            self.source_faults = self.source_faults.saturating_add(1);
            floor
        };
        self.last_seq = seq;
        let switches = self.switches;
        for sub in self.slots.iter_mut().filter_map(|s| s.sub.as_mut()) {
            if switches.skip_one && seq == 2 {
                continue;
            }
            let full = sub.ring.len() >= sub.capacity && !switches.unbounded_ring;
            let lost = u64::from(!(switches.miscount_drop && sub.missed > 0));
            match sub.overflow {
                // Once something newer has been refused, keep refusing until
                // the reader has been told: a later event slipped in behind
                // the gap would put the note in the wrong place.
                Overflow::DropNewest if full || sub.missed > 0 => {
                    sub.missed = sub.missed.saturating_add(lost);
                }
                Overflow::DropOldest if full => {
                    sub.ring.pop_front();
                    sub.missed = sub.missed.saturating_add(lost);
                    if switches.newest_to_front {
                        sub.ring.push_front((seq, event.clone()));
                    } else {
                        sub.ring.push_back((seq, event.clone()));
                    }
                }
                _ => sub.ring.push_back((seq, event.clone())),
            }
        }
        seq
    }

    /// The next thing this subscriber has to be told, or `None` when it is up
    /// to date (or the id is unknown or stale).
    pub fn poll(&mut self, id: SubId) -> Option<Delivery<E>> {
        let switches = self.switches;
        let sub = self.slot(id)?.sub.as_mut()?;
        // Is the gap in front of everything still waiting?
        let mut gap_is_next = sub.overflow == Overflow::DropOldest || sub.ring.is_empty();
        if switches.marker_at_wrong_end {
            gap_is_next = sub.overflow == Overflow::DropNewest || sub.ring.is_empty();
        }
        if sub.missed > 0 && gap_is_next {
            let missed = core::mem::take(&mut sub.missed);
            return Some(Delivery::Lagged { missed });
        }
        let (seq, event) = sub.ring.pop_front()?;
        Some(Delivery::Event { seq, event })
    }

    /// The sequence number of the latest event, or 0 before the first.
    pub fn last_seq(&self) -> u64 {
        self.last_seq
    }

    /// How many publications were numbered without the source, because its
    /// answer repeated, went backwards or was above [`MAX_SEQ_PROPOSAL`]. A
    /// rising value says the source is broken; the hub itself carries on.
    pub fn source_faults(&self) -> u64 {
        self.source_faults
    }

    /// The slot an id names, if the id is still current.
    fn slot(&mut self, id: SubId) -> Option<&mut Slot<E>> {
        let ignore = self.switches.ignore_generation;
        self.slots
            .get_mut(usize::from(id.index))
            .filter(|s| s.sub.is_some() && (ignore || s.generation == id.generation))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No public call sequence can lose 2^64 events, so the counter is set by
    /// hand: it must stop at the top instead of wrapping to a small number.
    #[test]
    fn missed_saturates() {
        for overflow in [Overflow::DropOldest, Overflow::DropNewest] {
            let mut hub: Hub<u8> = Hub::new(HubLimits {
                max_subscribers: 1,
                max_capacity: 1,
            });
            let id = hub
                .subscribe(SubscriptionOptions {
                    capacity: 1,
                    overflow,
                })
                .unwrap();
            hub.publish(0);
            hub.slots[0].sub.as_mut().unwrap().missed = u64::MAX - 1;
            hub.publish(1);
            hub.publish(2);
            let mut lagged = None;
            while let Some(d) = hub.poll(id) {
                if let Delivery::Lagged { missed } = d {
                    lagged = Some(missed);
                }
            }
            assert_eq!(lagged, Some(u64::MAX));
        }
    }

    #[test]
    fn errors_say_what_happened() {
        use alloc::string::ToString;
        for e in [
            HubError::TooManySubscribers,
            HubError::InvalidCapacity,
            HubError::Allocation,
        ] {
            assert!(!e.to_string().is_empty());
        }
    }
}
