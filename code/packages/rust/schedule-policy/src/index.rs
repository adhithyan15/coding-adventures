//! The ready index: the waiting items, kept in the policy's order.
//!
//! ```text
//!   entries   id ──▶ (item, rank, cost bucket, when to look again)
//!
//!   buckets   cost <= 1 : {(rank, id), ...}     one ordered set per bucket,
//!             cost <= 10: {(rank, id), ...}     so a budget skips whole
//!             larger    : {(rank, id), ...}     buckets instead of items
//!
//!   wake      {(time, id), ...}                 ranks that will change
//! ```
//!
//! [`ReadyIndex::first`] does not remove: a durable consumer records its claim
//! first and calls [`ReadyIndex::remove`] after the record is safe.
//!
//! Time only goes forwards here. A wall clock that is corrected backwards
//! cannot lower anything already escalated.

use alloc::boxed::Box;
use alloc::collections::{btree_set, BTreeMap, BTreeSet};
use alloc::vec::Vec;
use core::iter::Peekable;

use crate::policy::{Cost, ItemId, ItemOrder, OrderingPolicy, Rank, WallSecs, MAX_TRANSITIONS};

/// Most entries `cost_bounds` may have.
pub const MAX_BUCKET_BOUNDS: usize = 16;

/// Largest id the index accepts; keeps rank arithmetic exact.
const MAX_ID: u64 = 1 << 62;

/// Limits of a [`ReadyIndex`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct IndexConfig {
    /// Most items held at once.
    pub capacity: u32,
    /// Strictly ascending upper limits of the cost buckets (0 to
    /// [`MAX_BUCKET_BOUNDS`]); one more bucket holds anything larger.
    pub cost_bounds: Vec<Cost>,
    /// Most items a single `first` may reject through `accept` before giving
    /// up (with 0, the first refusal ends it). Apart from those, the one
    /// bucket a budget cuts through may show as many over-budget items again
    /// before the rest of it is left out of that call.
    pub max_scan: u16,
}

/// Which items a caller will take.
#[derive(Clone, Copy)]
pub struct Filter<'a> {
    /// Only items costing at most this.
    pub budget: Option<Cost>,
    /// Only items this accepts.
    pub accept: Option<&'a dyn Fn(ItemId) -> bool>,
}

impl Filter<'_> {
    /// Takes anything.
    pub const ALL: Filter<'static> = Filter {
        budget: None,
        accept: None,
    };
}

/// The answer of [`ReadyIndex::first`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pick {
    /// The first eligible item.
    Item(ItemId),
    /// Nothing is waiting.
    Empty,
    /// Something is waiting but nothing was eligible.
    NoneEligible {
        /// `max_scan` ran out, so an eligible item may remain unseen.
        scan_limited: bool,
    },
}

/// Why the index refused.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IndexError {
    /// `capacity` items are held.
    Full,
    /// The id is already held.
    Duplicate,
    /// The id is not held.
    Unknown,
    /// The id is above `2^62`.
    IdOutOfRange,
    /// The configuration is not usable.
    BadConfig,
}

/// Test-only switches, each reintroducing one bug. Production always uses
/// [`Switches::SOUND`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Switches {
    pub remove_from_set: bool,
    pub rerank_due: bool,
    pub drop_old_place: bool,
    pub tie_by_id: bool,
    pub rank_by_id: bool,
    pub monotonic: bool,
    pub use_buckets: bool,
}

impl Switches {
    pub(crate) const SOUND: Switches = Switches {
        remove_from_set: true,
        rerank_due: true,
        drop_old_place: true,
        tie_by_id: true,
        rank_by_id: true,
        monotonic: true,
        use_buckets: true,
    };
}

struct Held {
    item: ItemOrder,
    rank: Rank,
    /// Second half of the ordered key: the id (the mutant uses arrival).
    tie: u64,
    bucket: usize,
    wake: Option<WallSecs>,
    rearms: u8,
    /// Re-rankings of this item begun and not finished. Only a panic in the
    /// policy leaves this above zero between calls.
    unfinished: u8,
    /// Only the `rank_by_id` mutant reads this.
    arrival: u64,
}

/// How often one due re-ranking is begun before the item is set aside.
const MAX_ATTEMPTS: u8 = 2;

/// Set in the tie key of a set-aside item; ids stop at [`MAX_ID`], below it.
const AFTER_EVERY_ID: u64 = 1 << 63;

type Set = BTreeSet<(Rank, u64, ItemId)>;

/// Asks the policy where `item` stands. This is the only call into injected
/// code that the index makes while changing itself, and every caller makes it
/// **before** touching any of its sets: a policy that panics then leaves the
/// index exactly as it was.
fn rank_of(
    policy: &dyn OrderingPolicy,
    switches: Switches,
    item: &ItemOrder,
    now: WallSecs,
    arrival: u64,
) -> (Rank, Option<WallSecs>) {
    let mut seen = *item;
    if !switches.rank_by_id {
        seen.id = ItemId(arrival);
    }
    let ranked = policy.rank(&seen, now);
    // A policy that promises a change in the past is not believed.
    (ranked.rank, ranked.changes_at.filter(|&c| c > now))
}

/// The waiting items, ordered. See the module documentation.
///
/// If the policy or a filter panics, the panic reaches the caller and no item
/// is lost. A re-ranking that panicked is tried once more by the next call;
/// if it panics again, the call after that does not ask the policy: it puts
/// the item behind everything else and names it in [`ReadyIndex::stuck`].
pub struct ReadyIndex {
    policy: Box<dyn OrderingPolicy>,
    config: IndexConfig,
    entries: BTreeMap<ItemId, Held>,
    buckets: Vec<Set>,
    wake: BTreeSet<(WallSecs, ItemId)>,
    /// Items set aside because their re-ranking never finished.
    stuck: BTreeSet<ItemId>,
    high_water: WallSecs,
    arrivals: u64,
    pub(crate) switches: Switches,
    /// Items examined and transitions processed, for the work bound.
    #[cfg(test)]
    pub(crate) work: u64,
}

impl ReadyIndex {
    /// An empty index ordered by `policy`.
    pub fn new(policy: Box<dyn OrderingPolicy>, config: IndexConfig) -> Result<Self, IndexError> {
        let bounds = &config.cost_bounds;
        if bounds.len() > MAX_BUCKET_BOUNDS || !bounds.windows(2).all(|w| w[0] < w[1]) {
            return Err(IndexError::BadConfig);
        }
        Ok(ReadyIndex {
            buckets: (0..=bounds.len()).map(|_| Set::new()).collect(),
            policy,
            config,
            entries: BTreeMap::new(),
            wake: BTreeSet::new(),
            stuck: BTreeSet::new(),
            high_water: WallSecs(0),
            arrivals: 0,
            switches: Switches::SOUND,
            #[cfg(test)]
            work: 0,
        })
    }

    /// Items held.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Nothing held.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether `id` is held.
    pub fn contains(&self, id: ItemId) -> bool {
        self.entries.contains_key(&id)
    }

    /// The lowest id whose re-ranking the policy could not finish, if any.
    /// Such an item is still held and offered, after everything else; `update`
    /// (which asks the policy again) or `remove` clears it.
    pub fn stuck(&self) -> Option<ItemId> {
        self.stuck.first().copied()
    }

    /// Adds an item.
    pub fn insert(&mut self, item: ItemOrder, now: WallSecs) -> Result<(), IndexError> {
        if item.id.0 > MAX_ID {
            return Err(IndexError::IdOutOfRange);
        }
        if self.entries.contains_key(&item.id) {
            return Err(IndexError::Duplicate);
        }
        if self.entries.len() as u64 >= u64::from(self.config.capacity) {
            return Err(IndexError::Full);
        }
        let now = self.observe(now);
        self.arrivals += 1;
        let ranked = rank_of(&*self.policy, self.switches, &item, now, self.arrivals);
        self.place(item, ranked, self.arrivals);
        Ok(())
    }

    /// Replaces an item's priority, deadline or cost.
    pub fn update(&mut self, item: ItemOrder, now: WallSecs) -> Result<(), IndexError> {
        if !self.entries.contains_key(&item.id) {
            return Err(IndexError::Unknown);
        }
        let now = self.observe(now);
        self.arrivals += 1;
        let arrival = self.arrivals;
        // Ask first, take out second: see `rank_of`.
        let ranked = rank_of(&*self.policy, self.switches, &item, now, arrival);
        if self.switches.drop_old_place {
            self.take(item.id);
        }
        self.place(item, ranked, arrival);
        Ok(())
    }

    /// Takes an item out; `false` if it was not there.
    pub fn remove(&mut self, id: ItemId) -> bool {
        if !self.switches.remove_from_set {
            return self.entries.contains_key(&id);
        }
        self.take(id)
    }

    fn take(&mut self, id: ItemId) -> bool {
        let Some(held) = self.entries.remove(&id) else {
            return false;
        };
        self.buckets[held.bucket].remove(&(held.rank, held.tie, id));
        if let Some(at) = held.wake {
            self.wake.remove(&(at, id));
        }
        self.stuck.remove(&id);
        true
    }

    fn observe(&mut self, now: WallSecs) -> WallSecs {
        self.high_water = match self.switches.monotonic {
            true => self.high_water.max(now),
            false => now,
        };
        self.high_water
    }

    fn place(&mut self, item: ItemOrder, ranked: (Rank, Option<WallSecs>), arrival: u64) {
        let (rank, wake) = ranked;
        let bucket = self.config.cost_bounds.partition_point(|&b| b < item.cost);
        let tie = match self.switches.tie_by_id {
            true => item.id.0,
            // The mutant: latest arrival in the set wins a tie.
            false => u64::MAX - arrival,
        };
        self.buckets[bucket].insert((rank, tie, item.id));
        if let Some(at) = wake {
            self.wake.insert((at, item.id));
        }
        let held = Held {
            item,
            rank,
            tie,
            bucket,
            wake,
            rearms: 0,
            unfinished: 0,
            arrival,
        };
        self.entries.insert(item.id, held);
    }

    /// Re-ranks up to `max` items whose rank is due to change. `true` when
    /// nothing is left due, so a superloop can spread a large batch.
    pub fn advance(&mut self, now: WallSecs, max: u32) -> bool {
        let now = self.observe(now);
        let mut done = 0;
        while let Some(&(at, id)) = self.wake.first() {
            if at > now || !self.switches.rerank_due {
                return true;
            }
            if done >= max {
                return false;
            }
            done += 1;
            #[cfg(test)]
            {
                self.work += 1;
            }
            // Every wake entry has its item; `and_modify` states that without
            // a branch that could never be taken.
            self.entries.entry(id).and_modify(|held| {
                // Count the attempt before making it: if the policy panics,
                // the count is what tells the next call.
                let (rank, wake, tie) = if held.unfinished < MAX_ATTEMPTS {
                    held.unfinished += 1;
                    let ranked =
                        rank_of(&*self.policy, self.switches, &held.item, now, held.arrival);
                    held.unfinished = 0;
                    (ranked.0, ranked.1, held.tie)
                } else {
                    self.stuck.insert(id);
                    // Real items may rank `i64::MAX` too, so the tie key puts
                    // this one after every id.
                    (Rank(i64::MAX), None, AFTER_EVERY_ID | id.0)
                };
                self.buckets[held.bucket].remove(&(held.rank, held.tie, id));
                self.buckets[held.bucket].insert((rank, tie, id));
                held.rank = rank;
                held.tie = tie;
                held.rearms = held.rearms.saturating_add(1);
                held.wake = wake.filter(|_| held.rearms < MAX_TRANSITIONS);
                if let Some(next) = held.wake {
                    self.wake.insert((next, id));
                }
            });
            // Only now is this transition done. `next > now >= at`, so this
            // cannot remove the entry just armed.
            self.wake.remove(&(at, id));
        }
        true
    }

    /// The first eligible item under the policy at `now`, without removing it.
    pub fn first(&mut self, now: WallSecs, filter: &Filter<'_>) -> Pick {
        self.advance(now, u32::MAX);
        if self.entries.is_empty() {
            return Pick::Empty;
        }
        // Buckets that can hold something within the budget: those wholly
        // within it, and the one it cuts through.
        let usable = match filter.budget {
            Some(budget) if self.switches.use_buckets => {
                let whole = self.config.cost_bounds.partition_point(|&b| b <= budget);
                let below = whole.checked_sub(1).map(|i| self.config.cost_bounds[i]);
                // Is there a cost above the last whole bucket's limit that fits?
                whole + usize::from(below.is_none_or(|b| b < budget))
            }
            _ => self.buckets.len(),
        };
        let mut heads: Vec<Peekable<btree_set::Iter<'_, (Rank, u64, ItemId)>>> = self
            .buckets
            .iter()
            .take(usable)
            .map(|set| set.iter().peekable())
            .collect();
        let mut rejected = 0u16;
        // Over-budget items come only from the partly affordable bucket. They
        // have their own allowance, so they cannot use up the one that the
        // wholly affordable buckets depend on.
        let mut over_budget = 0u16;
        let mut left_out = false;
        #[cfg(test)]
        let mut work = 0;
        let pick = loop {
            // The smallest head across the buckets: a merge.
            let next = heads
                .iter_mut()
                .enumerate()
                .filter_map(|(i, it)| it.peek().map(|&&key| (key, i)))
                .min();
            let Some(((_, _, id), i)) = next else {
                break Pick::NoneEligible {
                    scan_limited: left_out,
                };
            };
            heads[i].next();
            #[cfg(test)]
            {
                work += 1;
            }
            let fits = filter
                .budget
                .is_none_or(|b| self.entries.get(&id).is_some_and(|h| h.item.cost <= b));
            if !fits {
                over_budget = over_budget.saturating_add(1);
                if over_budget >= self.config.max_scan && heads[i].peek().is_some() {
                    heads[i] = btree_set::Iter::default().peekable();
                    left_out = true;
                }
                continue;
            }
            if filter.accept.is_none_or(|accept| accept(id)) {
                break Pick::Item(id);
            }
            rejected = rejected.saturating_add(1);
            if rejected >= self.config.max_scan && heads.iter_mut().any(|h| h.peek().is_some()) {
                break Pick::NoneEligible { scan_limited: true };
            }
        };
        #[cfg(test)]
        {
            self.work += work;
        }
        pick
    }
}
