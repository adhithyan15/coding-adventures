//! # The surface: every request is decided here (UI96 section 5.4)
//!
//! Agents are untrusted. An agent sends a reference and an action; everything
//! that decides is in this file.
//!
//! ## The order of checks for `act`
//!
//! ```text
//!   budget ──► record? ──► reference ──► grant ──► eligibility ──► perform
//!     │           │            │           │            │
//!  BudgetExceeded │          Stale     OutOfGrant    RefusedDisabled
//!             Unrecorded             NeedsConfirmation   Blocked
//! ```
//!
//! | Step | Question | Why it is here |
//! |---|---|---|
//! | budget | too many requests? | first, so that probing costs the same as acting |
//! | record | can it be written down? | no record, no action |
//! | reference | is this an element of *your* tree? | removed, replaced, renamed, foreign, forged, hidden and outside the subtree all answer `Stale`, so an id gives nothing away |
//! | grant | alive, this window, this action, this risk? | authority |
//! | eligibility | enabled, named, not behind a modal? | the same function a person's press asks, read now |
//!
//! The record is written once the answer is known and **before** anything is
//! done. If it cannot be written the agent is told only that, whatever the
//! answer would have been.
//!
//! An expired grant, or one for another window, answers `OutOfGrant` before
//! the reference is looked at.

use std::collections::BTreeSet;
use std::fmt;

use mosaic_kit::{is_presented, Actor, Eligibility, EventName, Ineligible};
use mosaic_semantics::{
    ActionKind, AgentNode, Node, NodeId, RiskClass, Role, SemanticTree, ViewText, ViewValue,
};

use crate::audit::{AuditFault, AuditRecord, AuditSink, Recorded, Request, RequestedBy};
use crate::grant::{Grant, GrantSpec, Repeat};
use crate::host::{AgentClock, AgentHost, AgentStamp};

/// The answer to a request to act. Closed, and carries no text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActOutcome {
    /// It was performed.
    Done,
    /// The element is disabled.
    RefusedDisabled,
    /// No such element in the agent's tree: take a new snapshot.
    Stale,
    /// Something else on the screen prevents it: a modal, or a lost name.
    Blocked,
    /// The action cannot be undone and this grant may not take it alone.
    NeedsConfirmation,
    /// The grant does not cover it, or the element does not offer it.
    OutOfGrant,
    /// Too many requests. Wait.
    BudgetExceeded,
}

/// The request could not be answered. Carries no text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActFault {
    /// The audit record could not be written. Nothing was done.
    Unrecorded,
    /// The clock could not be read. Nothing was done.
    Clock,
    /// The host failed to perform it. It may or may not have taken effect, and
    /// it is not retried.
    Host,
    /// The action was carried out, or attempted, but its outcome could not be
    /// added to the record.
    OutcomeUnrecorded,
}

impl fmt::Display for ActFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ActFault::Unrecorded => "the request could not be recorded",
            ActFault::Clock => "the clock failed",
            ActFault::Host => "the host failed",
            ActFault::OutcomeUnrecorded => "the outcome could not be recorded",
        })
    }
}

impl std::error::Error for ActFault {}

/// Why there is no snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapshotRefusal {
    /// Too many snapshots. Wait.
    BudgetExceeded,
    /// The grant has expired, is for another window, or its subtree is gone.
    OutOfGrant,
    /// The granted part is past the grant's size budget. It is not truncated.
    TooLarge,
    /// The audit record could not be written.
    Unrecorded,
    /// The clock could not be read.
    Clock,
}

impl fmt::Display for SnapshotRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SnapshotRefusal::BudgetExceeded => "too many snapshots",
            SnapshotRefusal::OutOfGrant => "out of grant",
            SnapshotRefusal::TooLarge => "the snapshot is past the size budget",
            SnapshotRefusal::Unrecorded => "the request could not be recorded",
            SnapshotRefusal::Clock => "the clock failed",
        })
    }
}

impl std::error::Error for SnapshotRefusal {}

/// The granted part of the tree, filtered, in reading order.
///
/// It is **output only**: nothing here accepts one back. `Debug` prints no
/// text.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// The nodes. Ids refer only to other nodes in this list.
    pub nodes: Vec<AgentNode>,
}

/// What a transport is handed: a surface already bound to one grant. It can
/// ask, and it cannot reach the host, the audit sink or another grant.
pub trait AgentPort {
    /// The granted part of the tree.
    fn snapshot(&mut self) -> Result<Snapshot, SnapshotRefusal>;
    /// Ask an element to do something.
    fn act(&mut self, target: NodeId, action: ActionKind) -> Result<ActOutcome, ActFault>;
}

/// What an allowed request will do.
enum Plan {
    Focus,
    Invoke(EventName),
}

/// The decision, and what the record may say about the target.
struct Judged {
    role: Option<Role>,
    risk: Option<RiskClass>,
    verdict: Result<Plan, ActOutcome>,
}

impl Judged {
    fn refused(outcome: ActOutcome) -> Judged {
        Judged {
            role: None,
            risk: None,
            verdict: Err(outcome),
        }
    }
}

/// The agent surface over one host. It owns the host.
pub struct AgentSurface<H, C, L> {
    host: H,
    clock: C,
    audit: L,
    /// Requests recorded so far.
    seq: u64,
}

/// Prints no host content.
impl<H, C, L> fmt::Debug for AgentSurface<H, C, L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AgentSurface")
            .field("seq", &self.seq)
            .finish_non_exhaustive()
    }
}

/// Whether `id` is `root` or under it.
fn under(tree: &SemanticTree, id: NodeId, root: NodeId) -> bool {
    let mut at = Some(id);
    while let Some(id) = at {
        if id == root {
            return true;
        }
        at = tree.parent(id).ok().flatten();
    }
    false
}

/// Whether the grant's tree holds `id`: live, presented and in its subtree.
fn in_view(tree: &SemanticTree, spec: &GrantSpec, id: NodeId) -> bool {
    is_presented(tree, id) == Ok(true) && spec.subtree.is_none_or(|root| under(tree, id, root))
}

/// Whether the grant is alive and for this screen.
fn alive(tree: &SemanticTree, spec: &GrantSpec, now: u64) -> bool {
    now < spec.expires_at_millis
        && tree
            .root()
            .is_some_and(|root| root.parts().0 == spec.window)
}

/// The actions this surface performs.
fn performs(action: ActionKind) -> bool {
    matches!(action, ActionKind::Invoke | ActionKind::Focus)
}

/// Why `spec` does not cover activating `node` with a key, if it does not.
///
/// Anything an element offers besides focus and scrolling may be what a key
/// does to it, so the grant must cover the riskiest of those: name it, and
/// reach its class.
fn press_refusal(node: &Node, spec: &GrantSpec) -> Option<ActOutcome> {
    let activations = || {
        ActionKind::ALL
            .iter()
            .filter(|&&a| !matches!(a, ActionKind::Focus | ActionKind::ScrollIntoView))
            .filter_map(|&a| node.risk(a).map(|risk| (a, risk)))
    };
    let riskiest = activations().map(|(_, risk)| risk).max()?;
    let named = activations().all(|(a, risk)| risk < riskiest || spec.actions.contains(&a));
    if !named {
        Some(ActOutcome::OutOfGrant)
    } else if riskiest > spec.max_risk {
        Some(ActOutcome::NeedsConfirmation)
    } else {
        None
    }
}

/// Bytes of readable text in one view.
fn shown_bytes(node: &AgentNode) -> usize {
    let len = |text: &ViewText| match text {
        ViewText::Shown { text, .. } => text.len(),
        ViewText::Withheld { .. } | ViewText::Dangling => 0,
    };
    let value = match &node.value {
        Some(ViewValue::Text(text)) => len(text),
        _ => 0,
    };
    node.name.as_ref().map_or(0, len) + node.description.as_ref().map_or(0, len) + value
}

impl<H: AgentHost, C: AgentClock, L: AuditSink> AgentSurface<H, C, L> {
    /// A surface over `host`. All three are the composition root's choices.
    pub fn new(host: H, clock: C, audit: L) -> AgentSurface<H, C, L> {
        AgentSurface {
            host,
            clock,
            audit,
            seq: 0,
        }
    }

    /// The host, for the code that renders it and delivers a person's input.
    /// Never hand this, or the surface itself, to a transport: hand it
    /// [`AgentSurface::bind`]'s port.
    pub fn host(&self) -> &H {
        &self.host
    }

    /// See [`AgentSurface::host`].
    pub fn host_mut(&mut self) -> &mut H {
        &mut self.host
    }

    /// The audit sink.
    pub fn audit(&self) -> &L {
        &self.audit
    }

    /// Bind one grant, giving the narrow interface a transport gets.
    pub fn bind<'a>(&'a mut self, grant: &'a mut Grant) -> Bound<'a, H, C, L> {
        Bound {
            surface: self,
            grant,
        }
    }

    /// The time now, never earlier than any `grant` has been used at, and
    /// what the clock itself said.
    fn now(&mut self, grant: &mut Grant) -> Option<(u64, u64)> {
        let read = self.clock.now_millis().ok()?;
        grant.clock_read();
        Some((grant.advance(read), read))
    }

    /// Write `record`, reporting with it what has been folded away. `kind` is
    /// set when the record is itself a refusal that later repeats fold into.
    fn commit(
        &mut self,
        grant: &mut Grant,
        mut record: AuditRecord,
        kind: Option<Repeat>,
    ) -> Result<(), AuditFault> {
        record.suppressed = grant.suppressed();
        self.audit.write(&record)?;
        grant.written(record.suppressed, kind);
        Ok(())
    }

    /// A record with everything but the answer. `None` when the sequence is
    /// spent, which is treated as a sink that cannot write.
    fn record(
        &mut self,
        grant: &Grant,
        request: Request,
        time: Option<(u64, u64)>,
    ) -> Option<AuditRecord> {
        self.seq = self.seq.checked_add(1)?;
        Some(AuditRecord {
            seq: self.seq,
            actor: RequestedBy::Agent,
            grant: grant.spec().id,
            request,
            role: None,
            risk: None,
            outcome: Recorded::Started,
            at_millis: time.map(|t| t.0),
            clock_millis: time.map(|t| t.1),
            suppressed: 0,
        })
    }

    /// Decide, without changing anything.
    fn judge(&self, spec: &GrantSpec, target: NodeId, action: ActionKind, now: u64) -> Judged {
        let tree = self.host.tree();
        if !alive(tree, spec, now) {
            return Judged::refused(ActOutcome::OutOfGrant);
        }
        // One answer for every way a reference can fail to name an element of
        // this grant's tree.
        let node = match tree.get(target) {
            Ok(node) if in_view(tree, spec, target) => node,
            _ => return Judged::refused(ActOutcome::Stale),
        };
        let risk = node.risk(action);
        let judged = |verdict| Judged {
            role: Some(node.role()),
            risk,
            verdict,
        };
        let Some(class) = risk else {
            return judged(Err(ActOutcome::OutOfGrant));
        };
        if !(performs(action) && spec.actions.contains(&action)) {
            return judged(Err(ActOutcome::OutOfGrant));
        }
        if class > spec.max_risk {
            return judged(Err(if class == RiskClass::Irreversible {
                ActOutcome::NeedsConfirmation
            } else {
                ActOutcome::OutOfGrant
            }));
        }
        // Focus decides what a person's next Enter does. Without authority to
        // do that itself, an agent may not aim it.
        if action == ActionKind::Focus {
            if let Some(refusal) = press_refusal(node, spec) {
                return judged(Err(refusal));
            }
        }
        // Read now: states change without giving an element a new generation.
        let eligibility = Eligibility::of(tree);
        judged(match eligibility.check(target) {
            Ok(Ok(())) if action == ActionKind::Focus => Ok(Plan::Focus),
            Ok(Ok(())) => self
                .host
                .binding(target)
                .map(Plan::Invoke)
                .ok_or(ActOutcome::OutOfGrant),
            Ok(Err(Ineligible::Disabled)) => Err(ActOutcome::RefusedDisabled),
            // A modal outside the grant's subtree is not the agent's to know
            // about: to it, the reference has simply stopped working.
            Ok(Err(Ineligible::Blocked))
                if eligibility.modal().is_some_and(|modal| {
                    spec.subtree.is_some_and(|root| !under(tree, modal, root))
                }) =>
            {
                Err(ActOutcome::Stale)
            }
            Ok(Err(Ineligible::Unnamed | Ineligible::Blocked)) => Err(ActOutcome::Blocked),
            Ok(Err(Ineligible::Hidden)) | Err(_) => Err(ActOutcome::Stale),
        })
    }

    /// Ask `target` to do `action` under `grant`.
    pub fn act(
        &mut self,
        grant: &mut Grant,
        target: NodeId,
        action: ActionKind,
    ) -> Result<ActOutcome, ActFault> {
        let now = self.now(grant);
        let request = Request::Act { target, action };
        let Some(time @ (now_millis, _)) = now else {
            // Nothing happens either way, so a failed write changes nothing.
            if !grant.fold(Repeat::Clock) {
                if let Some(mut record) = self.record(grant, request, None) {
                    record.outcome = Recorded::ClockFailed;
                    let _ = self.commit(grant, record, Some(Repeat::Clock));
                }
            }
            return Err(ActFault::Clock);
        };
        let admitted = grant.admit_act(now_millis);
        if !admitted && grant.fold(Repeat::Act) {
            return Ok(ActOutcome::BudgetExceeded);
        }
        let mut record = self
            .record(grant, request, Some(time))
            .ok_or(ActFault::Unrecorded)?;
        let judged = if admitted {
            self.judge(grant.spec(), target, action, now_millis)
        } else {
            Judged::refused(ActOutcome::BudgetExceeded)
        };
        record.role = judged.role;
        record.risk = judged.risk;
        let plan = match judged.verdict {
            Ok(plan) => plan,
            Err(outcome) => {
                record.outcome = Recorded::Outcome(outcome);
                let kind = (!admitted).then_some(Repeat::Act);
                return match self.commit(grant, record, kind) {
                    Ok(()) => Ok(outcome),
                    Err(_) => Err(ActFault::Unrecorded),
                };
            }
        };
        self.commit(grant, record, None)
            .map_err(|_| ActFault::Unrecorded)?;
        let actor = Actor::Agent(AgentStamp::new(grant.spec().id));
        let performed = match plan {
            Plan::Focus => self.host.focus(target, &actor),
            Plan::Invoke(event) => self.host.dispatch(target, &event, &actor),
        };
        let outcome = match performed {
            Ok(()) => Recorded::Outcome(ActOutcome::Done),
            Err(_) => Recorded::HostFailed,
        };
        self.audit
            .finish(record.seq, outcome)
            .map_err(|_| ActFault::OutcomeUnrecorded)?;
        performed
            .map(|()| ActOutcome::Done)
            .map_err(|_| ActFault::Host)
    }

    /// The filtered copy of the granted tree.
    fn view(&self, spec: &GrantSpec, now: u64) -> Result<Snapshot, SnapshotRefusal> {
        let tree = self.host.tree();
        let gone = spec.subtree.is_some_and(|root| tree.get(root).is_err());
        if !alive(tree, spec, now) || gone {
            return Err(SnapshotRefusal::OutOfGrant);
        }
        let ids: Vec<NodeId> = tree
            .preorder()
            .into_iter()
            .filter(|&id| in_view(tree, spec, id))
            .collect();
        if ids.len() > spec.budget.max_snapshot_nodes {
            return Err(SnapshotRefusal::TooLarge);
        }
        let seen: BTreeSet<NodeId> = ids.iter().copied().collect();
        let eligibility = Eligibility::of(tree);
        let mut bytes = 0usize;
        let mut nodes = Vec::with_capacity(ids.len());
        for id in ids {
            // Every id came from the tree a moment ago.
            let Ok(mut node) = tree.agent_view(id, spec.text) else {
                continue;
            };
            // Relations are scoped like everything else.
            node.parent = node.parent.filter(|p| seen.contains(p));
            node.owner = node.owner.filter(|o| seen.contains(o));
            node.children.retain(|c| seen.contains(c));
            node.described_by.retain(|d| seen.contains(d));
            node.controls.retain(|c| seen.contains(c));
            // A name borrowed from a label that is not in the agent's tree
            // (hidden, or outside the subtree) is text the agent may not see.
            // A label's own name is never borrowed, so one step is enough.
            let borrowed = tree
                .get(id)
                .ok()
                .and_then(|n| n.name())
                .and_then(|name| name.label())
                .is_some_and(|label| !in_view(tree, spec, label));
            if borrowed {
                if let Some(ViewText::Shown { provenance, .. }) = node.name {
                    node.name = Some(ViewText::Withheld { provenance });
                }
            }
            // Only what could be asked for now is offered.
            let eligible = eligibility.check(id);
            if eligible == Ok(Err(Ineligible::Disabled)) {
                node.states.disabled = true;
            }
            // A focus that would be refused as out of the grant is not offered.
            let unaimable = tree.get(id).ok().and_then(|n| press_refusal(n, spec))
                == Some(ActOutcome::OutOfGrant);
            node.actions.retain(|&(action, risk)| {
                eligible == Ok(Ok(()))
                    && !(action == ActionKind::Focus && unaimable)
                    && performs(action)
                    && spec.actions.contains(&action)
                    && (risk <= spec.max_risk || risk == RiskClass::Irreversible)
            });
            bytes = bytes.saturating_add(shown_bytes(&node));
            if bytes > spec.budget.max_snapshot_text_bytes {
                return Err(SnapshotRefusal::TooLarge);
            }
            nodes.push(node);
        }
        Ok(Snapshot { nodes })
    }

    /// The part of the tree `grant` covers.
    ///
    /// Hidden elements, and everything under them, are not in it. A disabled
    /// element is, marked disabled and offering nothing, as a screen reader
    /// would say it.
    pub fn snapshot(&mut self, grant: &mut Grant) -> Result<Snapshot, SnapshotRefusal> {
        let now = self.now(grant);
        let result = match now {
            None => Err(SnapshotRefusal::Clock),
            Some((now, _)) if grant.admit_snapshot(now) => self.view(grant.spec(), now),
            Some(_) => Err(SnapshotRefusal::BudgetExceeded),
        };
        let kind = match result {
            Err(SnapshotRefusal::Clock) => Some(Repeat::Clock),
            Err(SnapshotRefusal::BudgetExceeded) => Some(Repeat::Snapshot),
            _ => None,
        };
        if kind.is_some_and(|kind| grant.fold(kind)) {
            return result;
        }
        let mut record = self
            .record(grant, Request::Snapshot, now)
            .ok_or(SnapshotRefusal::Unrecorded)?;
        record.outcome = match &result {
            Ok(snapshot) => {
                Recorded::Served(u32::try_from(snapshot.nodes.len()).unwrap_or(u32::MAX))
            }
            Err(SnapshotRefusal::Clock) => Recorded::ClockFailed,
            Err(refusal) => Recorded::Refused(*refusal),
        };
        match self.commit(grant, record, kind) {
            Ok(()) => result,
            Err(_) => Err(SnapshotRefusal::Unrecorded),
        }
    }
}

/// A surface bound to one grant. See [`AgentPort`].
pub struct Bound<'a, H, C, L> {
    surface: &'a mut AgentSurface<H, C, L>,
    grant: &'a mut Grant,
}

impl<H: AgentHost, C: AgentClock, L: AuditSink> AgentPort for Bound<'_, H, C, L> {
    fn snapshot(&mut self) -> Result<Snapshot, SnapshotRefusal> {
        self.surface.snapshot(self.grant)
    }

    fn act(&mut self, target: NodeId, action: ActionKind) -> Result<ActOutcome, ActFault> {
        self.surface.act(self.grant, target, action)
    }
}
