//! # A grant: what one agent may do, and how often (UI96 section 5.5)
//!
//! Authority is a value that the composition root writes out in full. There is
//! no default grant and no "all".
//!
//! | Part | Narrowest | Notes |
//! |---|---|---|
//! | window | one tree tag | a grant for one screen says nothing about another |
//! | subtree | one element and what is under it | the rest is not in the agent's tree at all |
//! | text | authored only | `user` and `remote` text must be asked for |
//! | actions | none | `invoke` and `focus` are the two the surface performs |
//! | risk ceiling | `Safe` | above it, `Mutating` is out of the grant and `Irreversible` needs confirmation |
//! | expiry | required | using a grant does not renew it |
//! | budget | required | acts and snapshots in any window of time |
//!
//! A [`GrantSpec`] is plain data the composition root fills in. [`Grant::issue`]
//! checks it and **seals** it against the transport that is handed a port: a
//! `Grant` has no method that changes what it allows and no `Clone`. Trusted
//! code that issues grants can of course issue the same specification twice,
//! and each has its own budget.

use std::collections::VecDeque;
use std::fmt;

use crate::audit::Suppressed;

use mosaic_semantics::{ActionKind, NodeId, RiskClass, TextClasses};

/// Most acts, or snapshots, a budget may allow in one window. It bounds the
/// memory a grant holds.
pub const MAX_BUDGET: u32 = 1024;

/// Which grant, in audit records. The composition root keeps them distinct.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GrantId(pub u32);

/// How often, and how much at once.
///
/// The window slides: **no span of `window_millis` holds more than `acts`
/// requests to act**, however the requests are timed. A fixed window would
/// allow twice the number across its edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// Requests to act in any window, refused ones included.
    pub acts: u32,
    /// Snapshots in any window.
    pub snapshots: u32,
    /// The window. Not zero.
    pub window_millis: u64,
    /// Most nodes in one snapshot.
    pub max_snapshot_nodes: usize,
    /// Most bytes of shown text in one snapshot.
    pub max_snapshot_text_bytes: usize,
}

/// The authority to be granted, written out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantSpec {
    /// Named in audit records.
    pub id: GrantId,
    /// The tag of the one tree (window) it covers.
    pub window: u32,
    /// The element it is limited to, with what is under it. `None` is the whole
    /// window.
    pub subtree: Option<NodeId>,
    /// Which text may be read.
    pub text: TextClasses,
    /// Which actions may be requested.
    pub actions: Vec<ActionKind>,
    /// The riskiest class that may be requested without a person.
    /// `Irreversible` here is the separately granted capability of UI96
    /// decision O19.
    pub max_risk: RiskClass,
    /// The grant is dead from this time of the injected clock on.
    pub expires_at_millis: u64,
    /// How often, and how much.
    pub budget: Budget,
}

impl GrantSpec {
    /// The least a grant can be: the whole window, authored text only, no
    /// action, and a risk ceiling of `Safe`.
    pub fn read_only(
        id: GrantId,
        window: u32,
        expires_at_millis: u64,
        budget: Budget,
    ) -> GrantSpec {
        GrantSpec {
            id,
            window,
            subtree: None,
            text: TextClasses::default(),
            actions: Vec::new(),
            max_risk: RiskClass::Safe,
            expires_at_millis,
            budget,
        }
    }
}

/// Why a [`GrantSpec`] was not issued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrantError {
    /// A window of zero would never limit anything.
    EmptyWindow,
    /// More than [`MAX_BUDGET`] acts or snapshots.
    BudgetTooLarge,
}

impl fmt::Display for GrantError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            GrantError::EmptyWindow => "the budget window is zero",
            GrantError::BudgetTooLarge => "the budget is too large",
        })
    }
}

impl std::error::Error for GrantError {}

/// The times of the last admitted requests, oldest first: at most `limit`.
#[derive(Debug, Default)]
struct Window {
    admitted: VecDeque<u64>,
}

impl Window {
    /// Admit a request at `now`, or refuse it. `now` never goes back (the
    /// grant keeps the latest time it has seen), so a clock that is wound
    /// back refills nothing. A refused request is not remembered: a flood
    /// cannot push its own refusals into the future.
    fn admit(&mut self, now: u64, limit: u32, window: u64) -> bool {
        while self
            .admitted
            .front()
            .is_some_and(|&at| now.saturating_sub(at) >= window)
        {
            self.admitted.pop_front();
        }
        let room = self.admitted.len() < limit as usize;
        if room {
            self.admitted.push_back(now);
        }
        room
    }
}

/// Which kind of refusal can repeat without end, and so is folded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Repeat {
    /// An act past the budget.
    Act,
    /// A snapshot past the budget.
    Snapshot,
    /// A request while the clock cannot be read.
    Clock,
}

/// What has been left out of the log.
///
/// A refusal of each [`Repeat`] kind is recorded once per budget window, by
/// the latest time the grant has seen: a clock that comes and goes does not
/// make each failure new. Repeats are only counted, and the count goes
/// out with the next record that is written.
#[derive(Debug, Default)]
struct Folded {
    /// When an act refusal was last written.
    act: Option<u64>,
    /// When a snapshot refusal was last written.
    snapshot: Option<u64>,
    /// When a clock failure was last written.
    clock: Option<u64>,
    /// Requests counted and not yet reported.
    counts: Suppressed,
}

/// An issued grant: sealed authority and the budget already spent.
///
/// ```compile_fail,E0599
/// use mosaic_agent::Grant;
/// fn copy(grant: Grant) -> (Grant, Grant) {
///     (grant.clone(), grant)
/// }
/// ```
///
/// ```compile_fail,E0616
/// use mosaic_agent::Grant;
/// fn widen(grant: &mut Grant) {
///     grant.spec.max_risk = mosaic_semantics::RiskClass::Irreversible;
/// }
/// ```
#[derive(Debug)]
pub struct Grant {
    spec: GrantSpec,
    acts: Window,
    snapshots: Window,
    /// The latest time this grant has been used at. Expiry and the budgets go
    /// by it, so neither a clock wound back nor a second surface with a slower
    /// clock renews anything.
    latest: u64,
    folded: Folded,
}

impl Grant {
    /// Check `spec` and seal it.
    pub fn issue(spec: GrantSpec) -> Result<Grant, GrantError> {
        if spec.budget.window_millis == 0 {
            return Err(GrantError::EmptyWindow);
        }
        if spec.budget.acts > MAX_BUDGET || spec.budget.snapshots > MAX_BUDGET {
            return Err(GrantError::BudgetTooLarge);
        }
        Ok(Grant {
            spec,
            acts: Window::default(),
            snapshots: Window::default(),
            latest: 0,
            folded: Folded::default(),
        })
    }

    /// What was granted, to read.
    pub fn spec(&self) -> &GrantSpec {
        &self.spec
    }

    /// Refused requests not yet reported in any record.
    pub fn suppressed(&self) -> Suppressed {
        self.folded.counts
    }

    /// End the grant and take the counts no record has carried.
    ///
    /// A host **must** call this when it is done with a grant, and keep what
    /// it returns beside the audit log. A flood that simply stopped is known
    /// about nowhere else: a grant that is merely dropped loses it.
    #[must_use = "these refusals are in no audit record"]
    pub fn close(self) -> Suppressed {
        self.folded.counts
    }

    /// `true`, having counted it, when a refusal like this one is already in
    /// the log and this one is not to be written.
    pub(crate) fn fold(&mut self, kind: Repeat) -> bool {
        let recent = |at: Option<u64>| {
            at.is_some_and(|at| self.latest.saturating_sub(at) < self.spec.budget.window_millis)
        };
        let folded = match kind {
            Repeat::Act => recent(self.folded.act),
            Repeat::Snapshot => recent(self.folded.snapshot),
            Repeat::Clock => recent(self.folded.clock),
        };
        if folded {
            let count = match kind {
                Repeat::Act => &mut self.folded.counts.act_budget,
                Repeat::Snapshot => &mut self.folded.counts.snapshot_budget,
                Repeat::Clock => &mut self.folded.counts.clock,
            };
            *count = count.saturating_add(1);
        }
        folded
    }

    /// A record was written that reported `count` folded requests, and was
    /// itself the refusal `kind`, if it was one.
    pub(crate) fn written(&mut self, told: Suppressed, kind: Option<Repeat>) {
        let left = &mut self.folded.counts;
        left.act_budget = left.act_budget.saturating_sub(told.act_budget);
        left.snapshot_budget = left.snapshot_budget.saturating_sub(told.snapshot_budget);
        left.clock = left.clock.saturating_sub(told.clock);
        match kind {
            Some(Repeat::Act) => self.folded.act = Some(self.latest),
            Some(Repeat::Snapshot) => self.folded.snapshot = Some(self.latest),
            Some(Repeat::Clock) => self.folded.clock = Some(self.latest),
            None => {}
        }
    }

    /// `now`, or the latest time seen if that is later.
    pub(crate) fn advance(&mut self, now: u64) -> u64 {
        self.latest = self.latest.max(now);
        self.latest
    }

    pub(crate) fn admit_act(&mut self, now: u64) -> bool {
        let budget = self.spec.budget;
        self.acts.admit(now, budget.acts, budget.window_millis)
    }

    pub(crate) fn admit_snapshot(&mut self, now: u64) -> bool {
        let budget = self.spec.budget;
        self.snapshots
            .admit(now, budget.snapshots, budget.window_millis)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The count stops at the top rather than wrapping to a small number.
    #[test]
    fn the_folded_count_saturates() {
        let budget = Budget {
            acts: 0,
            snapshots: 0,
            window_millis: 1,
            max_snapshot_nodes: 0,
            max_snapshot_text_bytes: 0,
        };
        let mut grant = Grant::issue(GrantSpec::read_only(GrantId(1), 1, 1, budget)).unwrap();
        grant.written(Suppressed::default(), Some(Repeat::Clock));
        grant.folded.counts.clock = u32::MAX - 1;
        assert!(grant.fold(Repeat::Clock));
        assert!(grant.fold(Repeat::Clock));
        assert_eq!(grant.close().clock, u32::MAX);
    }
}
