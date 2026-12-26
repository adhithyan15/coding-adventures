//! # The agent driver: the same vectors through the agent surface
//!
//! The screen is the recorder, held **inside** an [`AgentSurface`], and every
//! step is asked for with [`AgentSurface::act`] under a grant written from the
//! vector's `grant`.
//!
//! | Vector says | The driver does |
//! |---|---|
//! | `fixture` | mounts it, under a new tree tag, inside a new surface |
//! | `grant` | issues exactly that; what is left out is the least |
//! | `act` | the **harness** turns role and name into a reference using the host's own tree, then asks the surface |
//! | `remove` | the app takes the element away; the reference is kept |
//!
//! The harness, and not the agent, resolves a name because the agent is often
//! not allowed to read it: a default grant shows `Authored` text only, and it
//! is never widened to find a target. The vector's `expect.snapshot` checks
//! what the agent itself was shown.
//!
//! Observations are the host's records and tree (`driver.rs`), including who
//! each event was said to come from.

use mosaic_agent::{
    ActOutcome, AgentClock, AgentStamp, AgentSurface, AuditFault, AuditRecord, AuditSink, Budget,
    Grant, GrantId, GrantSpec, Recorded, Request, MAX_BUDGET,
};
use mosaic_host_vectors::run::{DriveError, Driver, Observation, Progress};
use mosaic_host_vectors::schema::{
    Action, DriveMode, Fixture, Profile, Risk, SnapshotNode, Step, StepOutcome, TextClass,
    VectorGrant,
};
use mosaic_kit::DispatchSink;
use mosaic_semantics::{ActionKind, AgentNode, RiskClass, TextClasses, ViewText};

use crate::driver::{mount, observe, vector_role, vector_states, Held};
use crate::kit::{Mounted, RecordClock};

/// The surface a vector runs through.
type Surface<C, S, K, L> = AgentSurface<Mounted<C, S>, K, Tee<L>>;

/// More answers than any vector has steps.
const MAX_STEPS: u32 = 1024;

/// The injected audit sink, with a copy of each answer it accepted. A vector's
/// outcomes are read from here: from what was **recorded**, not from what
/// `act` returned to this driver.
struct Tee<L> {
    inner: L,
    /// `(sequence number, record)`, in the order written.
    answers: Vec<(u64, Recorded)>,
}

impl<L: AuditSink> AuditSink for Tee<L> {
    fn write(&mut self, record: &AuditRecord) -> Result<(), AuditFault> {
        self.inner.write(record)?;
        // Acts past the budget that were folded away before this record. A
        // folded snapshot or clock refusal answered no act step, or one that
        // failed the run.
        for _ in 0..record.suppressed.act_budget.min(MAX_STEPS) {
            let refused = Recorded::Outcome(ActOutcome::BudgetExceeded);
            self.answers.push((0, refused));
        }
        if matches!(record.request, Request::Act { .. }) {
            self.answers.push((record.seq, record.outcome));
        }
        Ok(())
    }

    fn finish(&mut self, seq: u64, outcome: Recorded) -> Result<(), AuditFault> {
        self.inner.finish(seq, outcome)?;
        if let Some(answer) = self.answers.iter_mut().find(|a| a.0 == seq) {
            answer.1 = outcome;
        }
        Ok(())
    }
}

/// The recorded answers in a vector's words. A request that is not a finished
/// answer (the host failed) is left out, and so fails the comparison.
fn recorded<L>(audit: &Tee<L>) -> Vec<StepOutcome> {
    audit
        .answers
        .iter()
        .filter_map(|&(_, answer)| match answer {
            Recorded::Outcome(outcome) => Some(step_outcome(outcome)),
            _ => None,
        })
        .collect()
}

struct Session<C, S, K, L> {
    surface: Surface<C, S, K, L>,
    grant: Grant,
    held: Held,
}

/// Drives vectors through the agent surface.
///
/// All four collaborators are injected, and a clone of each is used for every
/// vector: `C` and `S` are the recorder's clock and dispatch sink, `K` and `L`
/// the surface's clock and audit sink.
pub struct AgentDriver<C, S, K, L> {
    clock: C,
    sink: S,
    agent_clock: K,
    audit: L,
    /// Vectors started. It numbers trees and grants, so nothing from one
    /// vector names anything in the next.
    started: u32,
    session: Option<Session<C, S, K, L>>,
}

impl<C, S, K, L> AgentDriver<C, S, K, L>
where
    C: RecordClock + Clone,
    S: DispatchSink<AgentStamp> + Clone,
    K: AgentClock + Clone,
    L: AuditSink + Clone,
{
    /// A driver that has mounted nothing yet.
    pub fn new(clock: C, sink: S, agent_clock: K, audit: L) -> Self {
        AgentDriver {
            clock,
            sink,
            agent_clock,
            audit,
            started: 0,
            session: None,
        }
    }
}

/// The grant a vector asks for. It lasts for the run and its one budget window
/// covers all of it, so `acts` is a plain count.
fn grant_for(wanted: &VectorGrant, id: u32) -> Option<Grant> {
    let mut text = TextClasses::default();
    for class in &wanted.text {
        text = match class {
            TextClass::User => text.with_user(),
            TextClass::Remote => text.with_remote(),
            _ => return None,
        };
    }
    let mut actions = Vec::new();
    for &action in &wanted.actions {
        actions.push(action_kind(action)?);
    }
    let max_risk = match wanted.max_risk {
        Risk::Safe => RiskClass::Safe,
        Risk::Mutating => RiskClass::Mutating,
        Risk::Irreversible => RiskClass::Irreversible,
        _ => return None,
    };
    let budget = Budget {
        acts: wanted.acts,
        snapshots: MAX_BUDGET,
        window_millis: u64::MAX,
        max_snapshot_nodes: 1024,
        max_snapshot_text_bytes: 64 * 1024,
    };
    let mut spec = GrantSpec::read_only(GrantId(id), id, u64::MAX, budget);
    spec.text = text;
    spec.actions = actions;
    spec.max_risk = max_risk;
    Grant::issue(spec).ok()
}

/// The vector format spells actions its own way.
fn action_kind(action: Action) -> Option<ActionKind> {
    Some(match action {
        Action::Invoke => ActionKind::Invoke,
        Action::SetValue => ActionKind::SetValue,
        Action::Increment => ActionKind::Increment,
        Action::Decrement => ActionKind::Decrement,
        Action::Toggle => ActionKind::Toggle,
        Action::Select => ActionKind::Select,
        Action::Focus => ActionKind::Focus,
        Action::ScrollIntoView => ActionKind::ScrollIntoView,
        Action::Expand => ActionKind::Expand,
        Action::Collapse => ActionKind::Collapse,
        Action::Dismiss => ActionKind::Dismiss,
        _ => return None,
    })
}

/// The surface's answer in the vector's words.
fn step_outcome(outcome: ActOutcome) -> StepOutcome {
    match outcome {
        ActOutcome::Done => StepOutcome::Done,
        ActOutcome::RefusedDisabled => StepOutcome::RefusedDisabled,
        ActOutcome::Stale => StepOutcome::Stale,
        ActOutcome::Blocked => StepOutcome::Blocked,
        ActOutcome::NeedsConfirmation => StepOutcome::NeedsConfirmation,
        ActOutcome::OutOfGrant => StepOutcome::OutOfGrant,
        ActOutcome::BudgetExceeded => StepOutcome::BudgetExceeded,
    }
}

fn snapshot_node(node: &AgentNode) -> SnapshotNode {
    let (name, withheld) = match &node.name {
        Some(ViewText::Shown { text, .. }) => (Some(text.to_string()), false),
        Some(ViewText::Withheld { .. }) => (None, true),
        Some(ViewText::Dangling) | None => (None, false),
    };
    SnapshotNode {
        role: vector_role(node.role),
        name,
        withheld,
        states: vector_states(node.states, node.sensitive, true),
    }
}

impl<C, S, K, L> Driver for AgentDriver<C, S, K, L>
where
    C: RecordClock + Clone,
    S: DispatchSink<AgentStamp> + Clone,
    K: AgentClock + Clone,
    L: AuditSink + Clone,
{
    fn mode(&self) -> DriveMode {
        DriveMode::Agent
    }

    fn start(
        &mut self,
        fixture: &Fixture,
        _: Profile,
        wanted: &VectorGrant,
    ) -> Result<Progress, DriveError> {
        // The last grant is dropped without `Grant::close`: `observe` ends
        // with a snapshot, whose record carried every pending count.
        self.session = None;
        self.started = self.started.checked_add(1).ok_or(DriveError::Failed)?;
        let screen = mount(fixture, self.started, self.clock.clone(), self.sink.clone())?;
        let grant = grant_for(wanted, self.started).ok_or(DriveError::Unsupported)?;
        self.session = Some(Session {
            surface: AgentSurface::new(
                screen,
                self.agent_clock.clone(),
                Tee {
                    inner: self.audit.clone(),
                    answers: Vec::new(),
                },
            ),
            grant,
            held: Held::default(),
        });
        Ok(Progress::Done(StepOutcome::Done))
    }

    fn perform(&mut self, step: &Step) -> Result<Progress, DriveError> {
        let session = self.session.as_mut().ok_or(DriveError::Failed)?;
        let outcome = match step {
            Step::Remove { target } => {
                let screen = session.surface.host_mut();
                let id = session.held.resolve(screen, target)?;
                screen.remove(id).map_err(|_| DriveError::Refused)?;
                StepOutcome::Done
            }
            Step::Act {
                target,
                action,
                value: None,
                ..
            } => {
                let action = action_kind(*action).ok_or(DriveError::Unsupported)?;
                let id = session.held.resolve(session.surface.host(), target)?;
                let answer = session.surface.act(&mut session.grant, id, action);
                step_outcome(answer.map_err(|_| DriveError::Failed)?)
            }
            _ => return Err(DriveError::Unsupported),
        };
        Ok(Progress::Done(outcome))
    }

    fn poll(&mut self) -> Result<Progress, DriveError> {
        Ok(Progress::Done(StepOutcome::Done))
    }

    fn observe(&mut self) -> Result<Observation, DriveError> {
        let session = self.session.as_mut().ok_or(DriveError::Failed)?;
        let mut seen = observe(session.surface.host());
        let snapshot = session.surface.snapshot(&mut session.grant);
        let snapshot = snapshot.map_err(|_| DriveError::Failed)?;
        seen.snapshot = Some(snapshot.nodes.iter().map(snapshot_node).collect());
        seen.outcomes = Some(recorded(session.surface.audit()));
        Ok(seen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mosaic_agent::{RequestedBy, Suppressed};

    struct Accepts;

    impl AuditSink for Accepts {
        fn write(&mut self, _: &AuditRecord) -> Result<(), AuditFault> {
            Ok(())
        }
        fn finish(&mut self, _: u64, _: Recorded) -> Result<(), AuditFault> {
            Ok(())
        }
    }

    /// Only acts past the budget are answers a vector's act steps got. A
    /// folded snapshot or clock failure is not turned into one.
    #[test]
    fn only_folded_acts_become_answers() {
        let mut tee = Tee {
            inner: Accepts,
            answers: Vec::new(),
        };
        let record = AuditRecord {
            seq: 1,
            actor: RequestedBy::Agent,
            grant: GrantId(1),
            request: Request::Snapshot,
            role: None,
            risk: None,
            outcome: Recorded::Served(0),
            at_millis: None,
            clock_millis: None,
            suppressed: Suppressed {
                act_budget: 2,
                snapshot_budget: 5,
                clock: 7,
            },
        };
        tee.write(&record).unwrap();
        assert_eq!(recorded(&tee), [StepOutcome::BudgetExceeded; 2]);
    }
}
