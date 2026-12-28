//! # The vector runner
//!
//! The runner knows nothing about any platform. It is handed:
//!
//! * a **driver** for each [`DriveMode`] it has: something that can set up a
//!   fixture, apply a step and report what happened;
//! * a **clock**, so that "this step took too long" is testable without
//!   waiting, and so that the runner itself reads no ambient time.
//!
//! ## Three answers, not two
//!
//! | status      | meaning                                             |
//! |-------------|-----------------------------------------------------|
//! | `Pass`      | every mode the vector requires ran and agreed       |
//! | `Fail`      | something ran and was wrong                         |
//! | `NotLive`   | something required did not run (UI96 rule F9)       |
//!
//! ## Three modes
//!
//! | mode    | how a step is applied                   | runs these steps             |
//! |---------|-----------------------------------------|------------------------------|
//! | `core`  | handed straight to the app core         | event, advance, lifecycle    |
//! | `input` | simulated pointer and keys              | act, remove, back, advance, lifecycle |
//! | `agent` | the agent surface                       | act, remove, back, advance, lifecycle |
//!
//! Each `act` step also says how it ends ([`StepOutcome`]); ending otherwise
//! is a failure in that mode.
//!
//! `core` is not input and not an agent. It says the app's logic is right and
//! nothing about whether a person or an agent can reach it.
//!
//! Which modes a vector needs follows from its [`Class`]: a core vector needs
//! `core` only, a UI vector needs input and agent (or what `drive` says). A
//! vector built in code that mixes the two kinds of step is
//! `NotLive(MixedClasses)` and no driver is called. Rank
//! results with [`Report::standing`] and count them with [`Summary`].
//!
//! A missing driver, an unsupported fixture or a profile the vector does not
//! name are all `NotLive`. Skipping is never passing.
//!
//! ## What is guarded against in a driver
//!
//! A driver may hang, panic or report too much. The runner bounds each call,
//! catches panics and bounds what it compares.
//!
//! It also checks that each dispatched event carries the actor of the mode
//! that drove it. That detects a mis-wired or mislabelled driver. The driver
//! writes the actor itself, so **a dishonest driver is out of scope**: it can
//! claim any actor, or any result.
//!
//! A caught panic's payload is leaked rather than dropped (see
//! `Session::call`). In a program built with `panic = "abort"` there is no
//! catch at all: a panicking driver ends the process.
//!
//! What it cannot do: preempt a call that never returns. A slow driver must
//! answer [`Progress::Pending`] and be polled. A driver that blocks inside a
//! call needs a child process around the whole test run.

use std::collections::BTreeMap;
use std::fmt;
use std::panic::{catch_unwind, AssertUnwindSafe};

use crate::schema::*;
use crate::JsonValue;

/// Most dispatched events or port calls a driver may report.
pub const MAX_RECORDS: usize = 256;
/// Most tree nodes a driver may report.
pub const MAX_NODES: usize = 1024;
/// Most bytes in any string a driver reports.
pub const MAX_OBSERVED_STRING: usize = 4096;
/// Most JSON values, and deepest nesting, in all payloads together.
pub const MAX_OBSERVED_VALUES: usize = 4096;
/// Deepest nesting of a reported JSON value.
pub const MAX_OBSERVED_DEPTH: usize = 16;

/// Who caused a dispatched event (UI96 section 5.5).
///
/// Here it is what the driver reports, which shows wiring mistakes and nothing
/// more. It becomes evidence only when it is read from the host under test's
/// own dispatch or audit record, stamped from the grant (brick 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Actor {
    /// Pointer or keyboard.
    Person,
    /// The agent surface.
    Agent,
    /// The test harness itself, handing an event to an app core.
    Core,
}

impl Actor {
    fn of(mode: DriveMode) -> Self {
        match mode {
            DriveMode::Core => Actor::Core,
            DriveMode::Input => Actor::Person,
            DriveMode::Agent => Actor::Agent,
        }
    }
}

/// An event a driver saw dispatched.
#[derive(Clone, Debug, PartialEq)]
pub struct Dispatch {
    /// Event name.
    pub name: String,
    /// Payload.
    pub payload: JsonValue,
    /// Who caused it.
    pub actor: Actor,
}

/// Everything a driver saw.
///
/// All of it is **supplied by the driver**. Blinded steps stop a driver that
/// lazily echoes what a vector expects; they do not stop a hostile one, which
/// can report anything. A conformance harness accepts that: its drivers are
/// reviewed code. A pass is not evidence about an untrusted driver.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Observation {
    /// Events dispatched, in order.
    pub dispatched: Vec<Dispatch>,
    /// Port calls made, in order.
    pub port_calls: Vec<PortCall>,
    /// The current props, if the fixture has props.
    pub props: Option<JsonValue>,
    /// The semantic tree, in reading order. Empty when there is none.
    pub tree: Vec<Node>,
    /// The reader transcript of that tree. Empty when there is none.
    pub transcript: Vec<String>,
    /// What the agent surface served as its snapshot. `None` from a driver
    /// that is not an agent's. The two modes are not compared on it.
    pub snapshot: Option<Vec<SnapshotNode>>,
    /// How each request to act was answered, in order, **as the host's audit
    /// sink recorded it**, not as the driver says. Required of an agent, and
    /// ignored in the other modes, which have no audit sink.
    pub outcomes: Option<Vec<StepOutcome>>,
}

/// Whether a driver has finished what it was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// Finished, and how. A start answers [`StepOutcome::Done`].
    Done(StepOutcome),
    /// Still working; ask again with [`Driver::poll`].
    Pending,
}

/// Why a driver could not do what it was asked. Closed, and carries no text,
/// so that a driver cannot push untrusted words into a report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DriveError {
    /// There is nothing here to drive (for example, a stub). `NotLive`.
    Unavailable,
    /// This driver cannot run this fixture or step. `NotLive`.
    Unsupported,
    /// The fixture refused the step (stale, disabled, not permitted). A failure.
    Refused,
    /// The fixture or the driver broke. A failure.
    Failed,
}

/// One way of operating a fixture: at its core, by input, or through the agent
/// surface.
pub trait Driver {
    /// Which mode this driver implements.
    fn mode(&self) -> DriveMode;
    /// Discard any earlier state and set up `fixture` as `profile` would. An
    /// agent driver asks under `grant`; others ignore it.
    fn start(
        &mut self,
        fixture: &Fixture,
        profile: Profile,
        grant: &VectorGrant,
    ) -> Result<Progress, DriveError>;
    /// Begin one step.
    fn perform(&mut self, step: &Step) -> Result<Progress, DriveError>;
    /// Ask whether the pending start or step has finished.
    fn poll(&mut self) -> Result<Progress, DriveError>;
    /// Report everything seen since `start`.
    fn observe(&mut self) -> Result<Observation, DriveError>;
}

/// The runner's only source of time.
///
/// The clock is a trusted collaborator: the runner does not catch a panic from
/// it, so a panicking clock unwinds out of [`run`].
pub trait Clock {
    /// Milliseconds from any fixed origin.
    fn now_millis(&self) -> u64;
}

/// Budgets for running one vector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunLimits {
    /// Longest a start, step or observation may take.
    pub step_timeout_millis: u64,
    /// Most times one start or step is polled. This bounds the loop even if
    /// the clock is frozen or runs backwards. It does not make a late answer
    /// detectable: that needs a clock that moves forwards.
    pub max_polls: u32,
}

impl Default for RunLimits {
    fn default() -> Self {
        RunLimits {
            step_timeout_millis: 5_000,
            max_polls: 10_000,
        }
    }
}

/// The driver slots. Input and agent are equals; an empty slot that the vector
/// needs is `NotLive`.
#[derive(Default)]
pub struct Drivers<'a> {
    /// Events handed straight to an app core.
    pub core: Option<&'a mut dyn Driver>,
    /// Simulated pointer and keys.
    pub input: Option<&'a mut dyn Driver>,
    /// The agent surface.
    pub agent: Option<&'a mut dyn Driver>,
}

/// Why something did not run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NotLive {
    /// The vector does not name this profile.
    ProfileNotListed,
    /// No driver was supplied for the mode.
    NoDriver,
    /// The driver answered [`DriveError::Unavailable`].
    Unavailable,
    /// The driver answered [`DriveError::Unsupported`].
    Unsupported,
    /// The vector mixes `event` steps with `act` or `back` steps, so no mode
    /// can run it. The parser refuses such a file; this is for one built in
    /// code.
    MixedClasses,
}

/// What was wrong. Closed; carries no text from the vector or the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FailureKind {
    /// The driver in this slot says it implements the other mode.
    WrongDriver,
    /// The fixture refused.
    Refused,
    /// The driver or fixture broke.
    Broke,
    /// The driver panicked.
    Panicked,
    /// A call took longer than allowed, or never finished.
    TimedOut,
    /// The observation is over budget.
    ObservationTooLarge,
    /// An event carries the wrong actor for the mode.
    WrongActor,
    /// The dispatched events differ.
    Dispatched,
    /// The port calls differ.
    PortCalls,
    /// The props differ.
    Props,
    /// A node that should be there is not.
    NodeMissing,
    /// A node that should not be there is.
    NodeUnexpected,
    /// The reader transcript differs.
    Transcript,
    /// A step ended otherwise than the vector says.
    Outcome,
    /// The agent's snapshot differs.
    Snapshot,
    /// Input and agent runs gave different results.
    ModesDisagree,
}

/// A failure and where it happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failure {
    /// What was wrong.
    pub kind: FailureKind,
    /// The step index for driving failures, or the index of the first wrong
    /// expectation or record. `None` for start, observation and props.
    pub at: Option<usize>,
}

fn failure(kind: FailureKind, at: Option<usize>) -> Failure {
    Failure { kind, at }
}

/// The outcome of a mode or of a whole vector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// It ran and was right.
    Pass,
    /// It ran and was wrong.
    Fail(Failure),
    /// It did not run.
    NotLive(NotLive),
}

/// The result of running one vector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// The vector's name (its spelling was checked by the parser).
    pub vector: String,
    /// What the vector can be evidence of. A [`Class::Core`] pass is not
    /// coverage of input or of an agent.
    pub class: Class,
    /// The app-core run, or `None` if this is not a core vector.
    pub core: Option<Status>,
    /// The input run, or `None` if the vector does not ask for it.
    pub input: Option<Status>,
    /// The agent run, or `None` if the vector does not ask for it.
    pub agent: Option<Status>,
    /// The verdict on the whole vector.
    pub status: Status,
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The name is escaped even though the parser restricts it: a caller can
        // build a `Vector` by hand.
        write!(
            f,
            "{} [{:?}]: {:?} (core {:?}, input {:?}, agent {:?})",
            self.vector.escape_default(),
            self.class,
            self.status,
            self.core,
            self.input,
            self.agent
        )
    }
}

/// Where a report ranks. Read from [`Report::status`] alone: a `core` field
/// that says `Pass` is not by itself a pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Everything the vector requires ran and was right.
    Passed,
    /// Something ran and was wrong.
    Failed,
    /// Something required did not run.
    NotLive,
    /// The vector does not name this profile, so nothing was asked of it.
    OffProfile,
}

impl Report {
    /// Where this report ranks.
    pub fn standing(&self) -> Standing {
        match self.status {
            Status::Pass => Standing::Passed,
            Status::Fail(_) => Standing::Failed,
            Status::NotLive(NotLive::ProfileNotListed) => Standing::OffProfile,
            Status::NotLive(_) => Standing::NotLive,
        }
    }
}

/// Reports counted by [`Standing`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// [`Standing::Passed`].
    pub passed: usize,
    /// [`Standing::Failed`].
    pub failed: usize,
    /// [`Standing::NotLive`].
    pub not_live: usize,
    /// [`Standing::OffProfile`].
    pub off_profile: usize,
}

/// A run's results, with the two classes kept apart so that core passes are
/// never read as user-interface coverage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// UI vectors.
    pub ui: Tally,
    /// Core vectors.
    pub core: Tally,
}

impl Summary {
    /// Count one report.
    pub fn add(&mut self, report: &Report) {
        let tally = match report.class {
            Class::Ui => &mut self.ui,
            Class::Core => &mut self.core,
        };
        let count = match report.standing() {
            Standing::Passed => &mut tally.passed,
            Standing::Failed => &mut tally.failed,
            Standing::NotLive => &mut tally.not_live,
            Standing::OffProfile => &mut tally.off_profile,
        };
        *count = count.saturating_add(1);
    }
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let line = |t: &Tally| {
            format!(
                "{} passed, {} failed, {} not live, {} off profile",
                t.passed, t.failed, t.not_live, t.off_profile
            )
        };
        write!(f, "ui: {}; core: {}", line(&self.ui), line(&self.core))
    }
}

/// Run one vector as `profile`, with whatever drivers were supplied.
pub fn run(
    vector: &Vector,
    profile: Profile,
    drivers: Drivers<'_>,
    clock: &dyn Clock,
    limits: RunLimits,
) -> Report {
    let applies = vector.profiles.includes(profile);
    let mixed = vector.mixed_at().is_some();
    // Only the two user-facing runs are compared with each other.
    let mut seen: Vec<Observation> = Vec::new();
    let mut run_mode = |mode: DriveMode, driver: Option<&mut dyn Driver>| {
        if !vector.requires(mode) {
            return None;
        }
        // Before the profile: a malformed vector is reported everywhere.
        if mixed {
            return Some(Status::NotLive(NotLive::MixedClasses));
        }
        if !applies {
            return Some(Status::NotLive(NotLive::ProfileNotListed));
        }
        let Some(driver) = driver else {
            return Some(Status::NotLive(NotLive::NoDriver));
        };
        let session = Session {
            driver,
            clock,
            limits,
        };
        Some(match session.run(vector, profile, mode) {
            Ok(observation) => {
                if mode != DriveMode::Core {
                    seen.push(observation);
                }
                Status::Pass
            }
            Err(status) => status,
        })
    };
    let core = run_mode(DriveMode::Core, drivers.core);
    let input = run_mode(DriveMode::Input, drivers.input);
    let agent = run_mode(DriveMode::Agent, drivers.agent);

    let statuses = [core, input, agent];
    let first =
        |wanted: fn(&Status) -> bool| statuses.iter().flatten().find(|s| wanted(s)).copied();
    let status = first(|s| matches!(s, Status::Fail(_)))
        .or_else(|| first(|s| matches!(s, Status::NotLive(_))))
        .unwrap_or_else(|| match seen.as_slice() {
            // Both passed what was expected; they must also agree with each
            // other on what was not spelled out (extra nodes, props).
            [a, b] if !agree(a, b) => Status::Fail(failure(FailureKind::ModesDisagree, None)),
            _ => Status::Pass,
        });
    Report {
        vector: vector.name.clone(),
        class: vector.class(),
        core,
        input,
        agent,
        status,
    }
}

/// One mode's run of one vector.
struct Session<'a, 'b> {
    driver: &'a mut dyn Driver,
    clock: &'b dyn Clock,
    limits: RunLimits,
}

impl Session<'_, '_> {
    /// Call into the driver: catch a panic, and time the call.
    fn call<T>(
        &mut self,
        since: u64,
        at: Option<usize>,
        action: impl FnOnce(&mut dyn Driver) -> Result<T, DriveError>,
    ) -> Result<T, Status> {
        let driver = &mut *self.driver;
        // The driver is not reused after a panic within this vector, and
        // `start` resets it for the next, so unwind safety is acceptable.
        let answer = catch_unwind(AssertUnwindSafe(|| action(driver)));
        let fail = |kind| Status::Fail(failure(kind, at));
        let answer = match answer {
            Ok(answer) => answer,
            Err(payload) => {
                // The payload is the driver's value, and dropping it runs the
                // driver's code outside `catch_unwind`: its `Drop` may panic,
                // or recurse until the stack overflows, which aborts. So it is
                // leaked, on purpose. The leak is bounded: a mode stops at its
                // first panic, so at most one payload per mode per vector.
                std::mem::forget(payload);
                return Err(fail(FailureKind::Panicked));
            }
        };
        // A late answer is a timeout even if it is the right one.
        if self.clock.now_millis().saturating_sub(since) > self.limits.step_timeout_millis {
            return Err(fail(FailureKind::TimedOut));
        }
        answer.map_err(|error| match error {
            DriveError::Unavailable => Status::NotLive(NotLive::Unavailable),
            DriveError::Unsupported => Status::NotLive(NotLive::Unsupported),
            DriveError::Refused => fail(FailureKind::Refused),
            DriveError::Failed => fail(FailureKind::Broke),
        })
    }

    /// Start or perform, then poll until done, out of time or out of polls.
    /// It must end as `want` says.
    fn settle(
        &mut self,
        at: Option<usize>,
        want: StepOutcome,
        begin: impl FnOnce(&mut dyn Driver) -> Result<Progress, DriveError>,
    ) -> Result<(), Status> {
        let since = self.clock.now_millis();
        let mut progress = self.call(since, at, begin)?;
        let mut polls = 0;
        loop {
            match progress {
                Progress::Done(outcome) if outcome == want => return Ok(()),
                Progress::Done(_) => return Err(Status::Fail(failure(FailureKind::Outcome, at))),
                Progress::Pending => {}
            }
            if polls >= self.limits.max_polls {
                return Err(Status::Fail(failure(FailureKind::TimedOut, at)));
            }
            polls += 1;
            progress = self.call(since, at, |driver| driver.poll())?;
        }
    }

    fn run(
        mut self,
        vector: &Vector,
        profile: Profile,
        mode: DriveMode,
    ) -> Result<Observation, Status> {
        let since = self.clock.now_millis();
        let claimed = self.call(since, None, |driver| Ok(driver.mode()))?;
        if claimed != mode {
            return Err(Status::Fail(failure(FailureKind::WrongDriver, None)));
        }
        self.settle(None, StepOutcome::Done, |driver| {
            driver.start(&vector.fixture, profile, &vector.grant)
        })?;
        for (index, step) in vector.steps.iter().enumerate() {
            let want = match step {
                Step::Act { outcome, .. } => *outcome,
                _ => StepOutcome::Done,
            };
            // The driver is not told how the step is expected to end, so it
            // cannot answer by repeating it.
            let given = step.blinded();
            self.settle(Some(index), want, |driver| driver.perform(&given))?;
        }
        let since = self.clock.now_millis();
        // Screened inside the call, so that no later path (a timeout, say)
        // can drop an over-budget value the ordinary, recursive way.
        let screened = self.call(since, None, |driver| driver.observe().map(screen))?;
        let Some(observation) = screened else {
            return Err(Status::Fail(failure(
                FailureKind::ObservationTooLarge,
                None,
            )));
        };
        compare(vector, &observation, mode).map_err(Status::Fail)?;
        Ok(observation)
    }
}

/// Keep an observation that is within budget; otherwise take it apart safely.
fn screen(seen: Observation) -> Option<Observation> {
    if within_budget(&seen) {
        Some(seen)
    } else {
        dismantle(seen);
        None
    }
}

/// Drop every JSON value in an observation without recursion.
///
/// The compiler's own drop of a nested value recurses once per level, so a
/// value nested deeply enough overflows the stack even after it was refused
/// (CWE-674). Here each container's children are moved onto a heap list
/// first, so that whatever is dropped has no children left.
fn dismantle(seen: Observation) {
    let mut pending: Vec<JsonValue> = Vec::new();
    pending.extend(seen.dispatched.into_iter().map(|d| d.payload));
    pending.extend(seen.port_calls.into_iter().map(|c| c.args));
    pending.extend(seen.props);
    pending.extend(seen.tree.into_iter().filter_map(|n| n.value));
    while let Some(value) = pending.pop() {
        match value {
            JsonValue::Array(items) => pending.extend(items),
            JsonValue::Object(members) => pending.extend(members.into_iter().map(|(_, v)| v)),
            _ => {}
        }
    }
}

/// Check an observation against what the vector expects.
fn compare(vector: &Vector, seen: &Observation, mode: DriveMode) -> Result<(), Failure> {
    let expect = &vector.expect;
    let actor = Actor::of(mode);
    if let Some(index) = seen.dispatched.iter().position(|d| d.actor != actor) {
        return Err(failure(FailureKind::WrongActor, Some(index)));
    }
    // An agent's answers are read from the audit record: one for each `act`
    // step and no more.
    if mode == DriveMode::Agent {
        let asked: Vec<(usize, StepOutcome)> = vector
            .steps
            .iter()
            .enumerate()
            .filter_map(|(at, step)| match step {
                Step::Act { outcome, .. } => Some((at, *outcome)),
                _ => None,
            })
            .collect();
        let got = seen
            .outcomes
            .as_ref()
            .ok_or(failure(FailureKind::Outcome, None))?;
        sequence(&asked, got, |want, got| want.1 == *got)
            .map_err(|index| failure(FailureKind::Outcome, asked.get(index).map(|a| a.0)))?;
    }
    sequence(&expect.dispatched, &seen.dispatched, |want, got| {
        want.name == got.name && same(&want.payload, &got.payload)
    })
    .map_err(|index| failure(FailureKind::Dispatched, Some(index)))?;
    sequence(&expect.port_calls, &seen.port_calls, same_call)
        .map_err(|index| failure(FailureKind::PortCalls, Some(index)))?;
    if let Some(want) = &expect.props {
        if !seen.props.as_ref().is_some_and(|got| same(want, got)) {
            return Err(failure(FailureKind::Props, None));
        }
    }
    if let Some(want) = &expect.transcript {
        sequence(want, &seen.transcript, |a, b| a == b)
            .map_err(|index| failure(FailureKind::Transcript, Some(index)))?;
    }
    // Only an agent has a snapshot; the other modes have nothing to compare.
    if let (Some(want), DriveMode::Agent) = (&expect.snapshot, mode) {
        let got = seen
            .snapshot
            .as_ref()
            .ok_or(failure(FailureKind::Snapshot, None))?;
        sequence(want, got, |a, b| a == b)
            .map_err(|index| failure(FailureKind::Snapshot, Some(index)))?;
    }
    for (index, assertion) in expect.tree.iter().enumerate() {
        match assertion {
            TreeAssertion::Present(want) => {
                if !seen.tree.iter().any(|got| same_node(want, got)) {
                    return Err(failure(FailureKind::NodeMissing, Some(index)));
                }
            }
            TreeAssertion::Absent { role, name } => {
                let found = seen
                    .tree
                    .iter()
                    .any(|got| got.role == *role && (name.is_none() || got.name == *name));
                if found {
                    return Err(failure(FailureKind::NodeUnexpected, Some(index)));
                }
            }
        }
    }
    Ok(())
}

/// Same length and pairwise equal; otherwise the first index that differs.
fn sequence<A, B>(want: &[A], got: &[B], equal: impl Fn(&A, &B) -> bool) -> Result<(), usize> {
    if let Some(index) = want.iter().zip(got).position(|(a, b)| !equal(a, b)) {
        return Err(index);
    }
    if want.len() != got.len() {
        return Err(want.len().min(got.len()));
    }
    Ok(())
}

fn same_call(a: &PortCall, b: &PortCall) -> bool {
    a.port == b.port && a.operation == b.operation && same(&a.args, &b.args)
}

fn same_node(a: &Node, b: &Node) -> bool {
    let sorted = |states: &[State]| {
        let mut states = states.to_vec();
        states.sort();
        states
    };
    a.role == b.role
        && a.name == b.name
        && sorted(&a.states) == sorted(&b.states)
        && match (&a.value, &b.value) {
            (Some(a), Some(b)) => same(a, b),
            (a, b) => a.is_none() && b.is_none(),
        }
}

/// Input and agent runs of one vector must produce the same tree, events, port
/// calls, props and transcript. They differ in the actor, and only an agent
/// has a snapshot.
fn agree(a: &Observation, b: &Observation) -> bool {
    sequence(&a.dispatched, &b.dispatched, |x, y| {
        x.name == y.name && same(&x.payload, &y.payload)
    })
    .is_ok()
        && sequence(&a.port_calls, &b.port_calls, same_call).is_ok()
        && match (&a.props, &b.props) {
            (Some(a), Some(b)) => same(a, b),
            (a, b) => a.is_none() && b.is_none(),
        }
        && sequence(&a.tree, &b.tree, same_node).is_ok()
        && a.transcript == b.transcript
}

/// JSON equality in which object key order does not matter. An object with a
/// repeated key equals nothing. Callers bound the depth first.
fn same(a: &JsonValue, b: &JsonValue) -> bool {
    match (a, b) {
        (JsonValue::Array(a), JsonValue::Array(b)) => sequence(a, b, same).is_ok(),
        (JsonValue::Object(a), JsonValue::Object(b)) => {
            let left: BTreeMap<_, _> = a.iter().map(|(k, v)| (k, v)).collect();
            let right: BTreeMap<_, _> = b.iter().map(|(k, v)| (k, v)).collect();
            left.len() == a.len()
                && right.len() == b.len()
                && left.len() == right.len()
                && left
                    .iter()
                    .all(|(key, value)| right.get(key).is_some_and(|other| same(value, other)))
        }
        (a, b) => a == b,
    }
}

/// Bound what a driver reported before comparing it.
fn within_budget(seen: &Observation) -> bool {
    if seen.dispatched.len() > MAX_RECORDS
        || seen.port_calls.len() > MAX_RECORDS
        || seen.tree.len() > MAX_NODES
        || seen.transcript.len() > MAX_NODES
        || seen.snapshot.as_ref().is_some_and(|s| s.len() > MAX_NODES)
        || seen.outcomes.as_ref().is_some_and(|o| o.len() > MAX_NODES)
    {
        return false;
    }
    let mut values = 0;
    let mut small = |value: &JsonValue| small_value(value, 0, &mut values);
    let text = |s: &String| s.len() <= MAX_OBSERVED_STRING;
    seen.dispatched
        .iter()
        .all(|d| text(&d.name) && small(&d.payload))
        && seen
            .port_calls
            .iter()
            .all(|c| text(&c.port) && text(&c.operation) && small(&c.args))
        && seen.props.iter().all(&mut small)
        && seen.transcript.iter().all(text)
        && seen
            .snapshot
            .iter()
            .flatten()
            .all(|n| n.name.iter().all(text) && n.states.len() <= State::ALL.len())
        && seen.tree.iter().all(|n| {
            n.name.iter().all(text)
                && n.states.len() <= State::ALL.len()
                && n.value.iter().all(&mut small)
        })
}

fn small_value(value: &JsonValue, depth: usize, values: &mut usize) -> bool {
    *values += 1;
    if *values > MAX_OBSERVED_VALUES || depth > MAX_OBSERVED_DEPTH {
        return false;
    }
    match value {
        JsonValue::String(text) => text.len() <= MAX_OBSERVED_STRING,
        JsonValue::Array(items) => items.iter().all(|v| small_value(v, depth + 1, values)),
        JsonValue::Object(members) => members
            .iter()
            .all(|(key, v)| key.len() <= MAX_OBSERVED_STRING && small_value(v, depth + 1, values)),
        _ => true,
    }
}
