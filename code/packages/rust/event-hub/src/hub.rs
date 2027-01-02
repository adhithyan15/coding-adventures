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

/// The caller's name for one hub, given when it is made.
///
/// Every [`SubId`] carries it, so an id shown to the wrong hub is recognised
/// instead of naming whoever sits in the same place there. The hub cannot
/// invent a unique name (it reads no clock and no randomness), so the caller
/// does: **hubs whose ids could meet must be given different tags.**
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HubTag(pub u64);

/// The id was issued by a hub with another [`HubTag`]. Nothing changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForeignId;

impl core::fmt::Display for ForeignId {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("the subscription id belongs to another hub")
    }
}

impl core::error::Error for ForeignId {}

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
/// An id belongs to the hub that issued it and carries that hub's [`HubTag`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SubId {
    hub: HubTag,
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

struct Sub<E> {
    ring: VecDeque<(u64, E)>,
    capacity: usize,
    overflow: Overflow,
    /// Events discarded and not yet announced. For `DropOldest` they sit just
    /// before the front of the ring, for `DropNewest` just after its back,
    /// which is why one counter is enough.
    missed: u64,
}

impl<E: Clone> Sub<E> {
    /// Gives this subscriber event `seq`, returning the old event it pushed
    /// out, if any. The copy is made before anything changes, so a `clone`
    /// that panics leaves the ring and the counter as they were.
    fn offer(&mut self, seq: u64, event: &E) -> Option<(u64, E)> {
        let full = self.ring.len() >= self.capacity;
        match self.overflow {
            // Once something newer has been refused, keep refusing until the
            // reader has been told: a later event slipped in behind the gap
            // would put the note in the wrong place.
            Overflow::DropNewest if full || self.missed > 0 => {
                self.missed = self.missed.saturating_add(1);
                None
            }
            Overflow::DropOldest if full => {
                let copy = event.clone();
                let oldest = self.ring.pop_front();
                self.missed = self.missed.saturating_add(1);
                self.ring.push_back((seq, copy));
                oldest
            }
            _ => {
                self.ring.push_back((seq, event.clone()));
                None
            }
        }
    }
}

impl<E> Sub<E> {
    /// The next thing to tell the subscriber.
    fn take(&mut self) -> Option<Delivery<E>> {
        // Is the gap in front of everything still waiting?
        let gap_is_next = self.overflow == Overflow::DropOldest || self.ring.is_empty();
        if self.missed > 0 && gap_is_next {
            let missed = core::mem::take(&mut self.missed);
            return Some(Delivery::Lagged { missed });
        }
        let (seq, event) = self.ring.pop_front()?;
        Some(Delivery::Event { seq, event })
    }

    /// Records that the publication now under way will never reach this ring,
    /// keeping the note exactly at the gap.
    ///
    /// `DropNewest` notes a gap behind the waiting events, which is where this
    /// one is. `DropOldest` can only note a gap in front of them, so the
    /// waiting events are given up too and counted with it.
    fn lose_current(&mut self) {
        let mut lost = 1;
        if self.overflow == Overflow::DropOldest {
            lost += self.ring.len() as u64;
        }
        self.missed = self.missed.saturating_add(lost);
        if self.overflow == Overflow::DropOldest {
            self.ring.clear();
        }
    }
}

/// One publication's walk over the slots.
///
/// The event's `clone` and `drop` are not the hub's code and may panic. If one
/// does, the walk is abandoned half way, and this value's destructor (run as
/// the panic unwinds) tells every subscriber not yet served that it missed the
/// event. Without it they would skip a number with no `Lagged`. After a
/// complete walk there is nobody left and it does nothing.
struct Round<'a, E> {
    slots: &'a mut [Slot<E>],
    reached: usize,
}

impl<E> Drop for Round<'_, E> {
    fn drop(&mut self) {
        for slot in self.slots.iter_mut().skip(self.reached) {
            if let Some(sub) = &mut slot.sub {
                sub.lose_current();
            }
        }
    }
}

struct Slot<E> {
    generation: u64,
    sub: Option<Sub<E>>,
}

/// A bounded publish/subscribe hub. See the crate documentation.
///
/// The only code a `publish` runs that is not the hub's own is the source and
/// the event's `clone` and `drop`. A panic in any of them reaches the caller,
/// and no subscriber loses an event without a `Lagged` for it: a source panic
/// publishes nothing, and a `clone` or `drop` panic turns the event into an
/// announced loss for every subscriber not yet served (`DropOldest` ones also
/// give up what was waiting). A second panic from an event's destructor while
/// those are being given up aborts, as any panic during unwinding does.
pub struct Hub<E: Clone, Q: SeqSource = Counter> {
    tag: HubTag,
    limits: HubLimits,
    source: Q,
    slots: Vec<Slot<E>>,
    last_seq: u64,
    /// Publications for which the source's answer was not used.
    source_faults: u64,
}

impl<E: Clone> Hub<E> {
    /// An empty hub that counts from 1. Allocates nothing.
    pub fn new(tag: HubTag, limits: HubLimits) -> Self {
        Self::with_source(tag, limits, Counter)
    }
}

impl<E: Clone, Q: SeqSource> Hub<E, Q> {
    /// An empty hub numbered by `source`.
    pub fn with_source(tag: HubTag, limits: HubLimits, source: Q) -> Self {
        Hub {
            tag,
            limits,
            source,
            slots: Vec::new(),
            last_seq: 0,
            source_faults: 0,
        }
    }

    /// Starts a subscription. It sees events published from now on.
    ///
    /// The whole ring is allocated here, so the hub itself never allocates
    /// when publishing.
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
            hub: self.tag,
            index: index as u16,
            generation: slot.generation,
        })
    }

    /// Ends a subscription and frees its ring. An unknown or stale id of this
    /// hub does nothing; another hub's id is [`ForeignId`].
    pub fn unsubscribe(&mut self, id: SubId) -> Result<(), ForeignId> {
        if let Some(slot) = self.slot(id)? {
            slot.sub = None;
        }
        Ok(())
    }

    /// Gives every subscriber a copy of `event` and returns its sequence
    /// number. Never blocks, never fails and never calls subscriber code (see
    /// the type's notes on an event whose `clone` or `drop` panics).
    ///
    /// The hub itself allocates nothing here. `E::clone` may, once per
    /// subscriber served; how large an event is, is the caller's to bound (wrap
    /// a large one in `Rc` or `Arc`).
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
        let ceiling = MAX_SEQ_PROPOSAL.max(floor);
        let seq = if (floor..=ceiling).contains(&proposed) {
            proposed
        } else {
            self.source_faults = self.source_faults.saturating_add(1);
            floor
        };
        self.last_seq = seq;
        let mut round = Round {
            slots: &mut self.slots,
            reached: 0,
        };
        while let Some(slot) = round.slots.get_mut(round.reached) {
            let discarded = slot.sub.as_mut().and_then(|sub| sub.offer(seq, &event));
            // Served before the discarded event's destructor runs.
            round.reached += 1;
            drop(discarded);
        }
        seq
    }

    /// The next thing this subscriber has to be told, or `None` when it is up
    /// to date (or the id is unknown or stale). Another hub's id is
    /// [`ForeignId`].
    pub fn poll(&mut self, id: SubId) -> Result<Option<Delivery<E>>, ForeignId> {
        Ok(self.slot(id)?.and_then(|slot| slot.sub.as_mut()?.take()))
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
    fn slot(&mut self, id: SubId) -> Result<Option<&mut Slot<E>>, ForeignId> {
        if id.hub != self.tag {
            return Err(ForeignId);
        }
        Ok(self
            .slots
            .get_mut(usize::from(id.index))
            .filter(|s| s.sub.is_some() && s.generation == id.generation))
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
            let mut hub: Hub<u8> = Hub::new(
                HubTag(1),
                HubLimits {
                    max_subscribers: 1,
                    max_capacity: 1,
                },
            );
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
            while let Some(d) = hub.poll(id).unwrap() {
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
        assert!(!ForeignId.to_string().is_empty());
    }
}
