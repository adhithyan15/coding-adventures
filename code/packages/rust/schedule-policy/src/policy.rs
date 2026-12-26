//! The vocabulary and the provided policies.
//!
//! Every policy is a **pure function** from an item and a time to a rank:
//! smaller ranks go first, and equal ranks are first come, first served (the
//! index breaks ties by [`ItemId`], which is the submission sequence). Because
//! nothing is remembered between calls, the order after a restart is exactly
//! the order before it.

use alloc::vec::Vec;

use crate::index::IndexError;

/// The item, and also its place in the submission sequence: smaller = earlier.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct ItemId(pub u64);

/// Higher is more urgent. What the numbers mean belongs to the application.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct Priority(pub u16);

/// Seconds, from a source that survives restarts.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct WallSecs(pub u64);

/// Effort in application units; 0 means negligible.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct Cost(pub u32);

/// Everything an ordering may look at.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ItemOrder {
    /// Which item, and its arrival order.
    pub id: ItemId,
    /// How urgent the application says it is.
    pub priority: Priority,
    /// When it is wanted by, if ever.
    pub deadline: Option<WallSecs>,
    /// How much effort it takes.
    pub cost: Cost,
}

/// Smaller goes first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Rank(pub i64);

/// A rank, and when it stops being right.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Ranked {
    /// The rank now.
    pub rank: Rank,
    /// The first later time it may differ; `None` if it never does.
    pub changes_at: Option<WallSecs>,
}

impl Ranked {
    fn fixed(rank: i64) -> Self {
        Ranked {
            rank: Rank(rank),
            changes_at: None,
        }
    }
}

/// How many times one item's rank may change over all time.
pub const MAX_TRANSITIONS: u8 = 16;

/// An order over waiting items.
///
/// The laws, checked by [`check_laws`](crate::check_laws):
///
/// 1. `rank` depends only on its arguments and the policy's configuration.
/// 2. If `changes_at` is `Some(c)` then `c > now` and the rank is the same for
///    every time in `[now, c)`.
/// 3. The chain of `changes_at` instants of one item is at most
///    [`MAX_TRANSITIONS`] long.
///
/// A policy that breaks them gets a wrong order, never a panic or unbounded
/// work.
pub trait OrderingPolicy {
    /// Where `item` stands at `now`.
    fn rank(&self, item: &ItemOrder, now: WallSecs) -> Ranked;
}

/// First come, first served. Nothing can starve.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Fifo;

impl OrderingPolicy for Fifo {
    fn rank(&self, _item: &ItemOrder, _now: WallSecs) -> Ranked {
        Ranked::fixed(0)
    }
}

/// Higher priority first. **Lower priority can starve**: a steady supply of
/// urgent work blocks it for ever. Use [`Aging`] if that matters.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct StrictPriority;

impl OrderingPolicy for StrictPriority {
    fn rank(&self, item: &ItemOrder, _now: WallSecs) -> Ranked {
        Ranked::fixed(-i64::from(item.priority.0))
    }
}

/// Priority with **bounded bypass**: one priority step is worth `bypass`
/// places in the queue.
///
/// ```text
///   rank = id - priority * bypass
/// ```
///
/// A later item `y` passes an earlier item `x` only if
/// `y.id - x.id < (y.priority - x.priority) * bypass`, so at most
/// `65_535 * bypass` later submissions can ever overtake `x`. No clock, no
/// rewriting of ranks, and it holds across restarts. `bypass = 0` is FIFO.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Aging {
    /// Places gained per priority step.
    pub bypass: u32,
}

impl OrderingPolicy for Aging {
    fn rank(&self, item: &ItemOrder, _now: WallSecs) -> Ranked {
        // 16 bits times 32 bits cannot overflow 63; ids are at most 2^62 in
        // the index, and saturation keeps a direct caller total.
        let boost = i64::from(item.priority.0) * i64::from(self.bypass);
        let id = i64::try_from(item.id.0).unwrap_or(i64::MAX);
        Ranked::fixed(id.saturating_sub(boost))
    }
}

/// Soonest deadline first; items without one come after all that have one.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct EarliestDeadline;

impl OrderingPolicy for EarliestDeadline {
    fn rank(&self, item: &ItemOrder, _now: WallSecs) -> Ranked {
        Ranked::fixed(match item.deadline {
            Some(WallSecs(d)) => i64::try_from(d).unwrap_or(i64::MAX).min(i64::MAX - 1),
            None => i64::MAX,
        })
    }
}

/// Most value per unit of effort first: `priority * scale / max(cost, 1)`,
/// highest first. A large item of low value can starve.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ValueDensity {
    /// Keeps precision in the integer division.
    pub scale: u32,
}

impl OrderingPolicy for ValueDensity {
    fn rank(&self, item: &ItemOrder, _now: WallSecs) -> Ranked {
        let value = i64::from(item.priority.0) * i64::from(self.scale);
        Ranked::fixed(-(value / i64::from(item.cost.0.max(1))))
    }
}

/// What is due first, then what matters most (DQ02
/// "Order parity").
///
/// | due within `window_secs`, or overdue? | ordered by                |
/// |----------------------------------------|---------------------------|
/// | yes                                    | deadline, then priority   |
/// | no                                     | priority                  |
///
/// Ties are first come, first served, as everywhere. A signed priority maps to
/// `priority + 32768`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DueWindow {
    /// How long before its deadline an item becomes urgent.
    pub window_secs: u64,
}

impl OrderingPolicy for DueWindow {
    fn rank(&self, item: &ItemOrder, now: WallSecs) -> Ranked {
        let priority = i64::from(item.priority.0);
        let Some(WallSecs(deadline)) = item.deadline else {
            return Ranked::fixed(-priority);
        };
        let start = deadline.saturating_sub(self.window_secs);
        if now.0 < start {
            return Ranked {
                rank: Rank(-priority),
                changes_at: Some(WallSecs(start)),
            };
        }
        // Every urgent rank is below every other: deadlines are capped at
        // 2^46, which leaves 16 bits for the priority under `i64::MIN`.
        let due = i64::try_from(deadline.min(1 << 46)).unwrap_or(1 << 46);
        Ranked::fixed(i64::MIN + due * 0x1_0000 + (i64::from(u16::MAX) - priority))
    }
}

/// Most stages an [`Escalate`] takes.
pub const MAX_STAGES: usize = 8;

/// From `lead_secs` before the deadline, add `boost` to the priority.
/// `lead_secs = 0` means "overdue".
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stage {
    /// Seconds before the deadline.
    pub lead_secs: u64,
    /// Added to the priority (saturating).
    pub boost: u16,
}

/// Test-only switches. Production always uses [`EscalateSwitches::SOUND`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct EscalateSwitches {
    pub latest_stage_wins: bool,
}

impl EscalateSwitches {
    pub(crate) const SOUND: Self = EscalateSwitches {
        latest_stage_wins: true,
    };
}

/// Urgency that only rises as a deadline approaches, applied on top of another
/// policy.
///
/// ```text
///   time    ───────── deadline-600 ───── deadline-60 ───── deadline ──▶
///   boost        0          +10               +100            (stays)
/// ```
///
/// Items are never dropped for being overdue; that is the application's
/// decision.
#[derive(Clone, Debug)]
pub struct Escalate<P> {
    stages: Vec<Stage>,
    inner: P,
    pub(crate) switches: EscalateSwitches,
}

impl<P: OrderingPolicy> Escalate<P> {
    /// Up to [`MAX_STAGES`] stages, leads strictly decreasing and boosts never
    /// decreasing.
    pub fn new(stages: &[Stage], inner: P) -> Result<Self, IndexError> {
        let ordered = stages
            .windows(2)
            .all(|w| w[0].lead_secs > w[1].lead_secs && w[0].boost <= w[1].boost);
        if stages.len() > MAX_STAGES || !ordered {
            return Err(IndexError::BadConfig);
        }
        Ok(Escalate {
            stages: stages.to_vec(),
            inner,
            switches: EscalateSwitches::SOUND,
        })
    }
}

impl<P: OrderingPolicy> OrderingPolicy for Escalate<P> {
    fn rank(&self, item: &ItemOrder, now: WallSecs) -> Ranked {
        let mut boost = 0;
        let mut next = None;
        if let Some(WallSecs(deadline)) = item.deadline {
            // Start times never decrease along the list.
            for stage in &self.stages {
                let start = deadline.saturating_sub(stage.lead_secs);
                if now.0 >= start {
                    boost = stage.boost;
                    if !self.switches.latest_stage_wins {
                        break;
                    }
                } else {
                    next = Some(WallSecs(start));
                    break;
                }
            }
        }
        let raised = ItemOrder {
            priority: Priority(item.priority.0.saturating_add(boost)),
            ..*item
        };
        let inner = self.inner.rank(&raised, now);
        let changes_at = match (next, inner.changes_at) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        Ranked {
            rank: inner.rank,
            changes_at,
        }
    }
}
