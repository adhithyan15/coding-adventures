//! The conformance check every implementor of [`OrderingPolicy`] can call from
//! its own tests.

use crate::policy::{ItemOrder, OrderingPolicy, WallSecs, MAX_TRANSITIONS};

/// Which law a policy broke.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LawViolation {
    /// The same arguments gave two answers.
    Impure,
    /// `changes_at` is not after `now`.
    NotInTheFuture,
    /// The rank differs inside the interval it was promised for.
    ChangedEarly,
    /// The chain of `changes_at` instants is too long.
    TooManyChanges,
}

/// Checks the three laws for every item at every time given, following each
/// item's `changes_at` chain from that time.
///
/// Each promised interval `[now, c)` is sampled at its start, second instant,
/// middle and last instant; a full check of all instants is impossible.
pub fn check_laws(
    policy: &dyn OrderingPolicy,
    items: &[ItemOrder],
    times: &[WallSecs],
) -> Result<(), LawViolation> {
    for item in items {
        for &start in times {
            let mut now = start;
            let mut changes = 0u8;
            loop {
                let here = policy.rank(item, now);
                if policy.rank(item, now) != here {
                    return Err(LawViolation::Impure);
                }
                let last = match here.changes_at {
                    Some(WallSecs(c)) if c <= now.0 => return Err(LawViolation::NotInTheFuture),
                    Some(WallSecs(c)) => c - 1,
                    None => u64::MAX,
                };
                let middle = now.0 + (last - now.0) / 2;
                for t in [now.0.saturating_add(1).min(last), middle, last] {
                    if policy.rank(item, WallSecs(t)).rank != here.rank {
                        return Err(LawViolation::ChangedEarly);
                    }
                }
                let Some(next) = here.changes_at else { break };
                changes += 1;
                if changes > MAX_TRANSITIONS {
                    return Err(LawViolation::TooManyChanges);
                }
                now = next;
            }
        }
    }
    Ok(())
}
