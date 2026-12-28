//! Fakes shared by the runner tests: a driver that follows a script and a
//! clock that moves only when told to. Both are handed to the runner; nothing
//! is patched.

#![allow(dead_code)] // each test binary uses a different part

use std::cell::Cell;
use std::rc::Rc;

use mosaic_host_vectors::run::*;
use mosaic_host_vectors::schema::*;
use mosaic_host_vectors::JsonValue;

/// A clock that advances only when a fake driver advances it.
#[derive(Clone, Default)]
pub struct FakeClock(pub Rc<Cell<u64>>);

impl Clock for FakeClock {
    fn now_millis(&self) -> u64 {
        self.0.get()
    }
}

/// How the fake driver misbehaves.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Fault {
    #[default]
    None,
    /// `perform` takes this many virtual milliseconds.
    Slow(u64),
    /// `start` takes this many virtual milliseconds.
    SlowStart(u64),
    /// `perform` stays pending for this many polls, one millisecond each.
    Pending(u32),
    /// Pending for ever while the clock stands still.
    Frozen,
    /// Pending for ever while the clock runs backwards.
    Backwards,
    /// `perform` claims every step ended this way.
    Claims(StepOutcome),
    /// `start` claims it ended this way.
    StartClaims(StepOutcome),
    /// `perform` panics.
    Panic,
    /// `perform` answers with this error.
    Perform(DriveError),
    /// `start` answers with this error.
    Start(DriveError),
    /// `observe` answers with this error.
    Observe(DriveError),
    /// `observe` takes this many virtual milliseconds.
    SlowObserve(u64),
    /// `poll` answers with this error.
    Poll(DriveError),
}

pub struct FakeDriver {
    pub mode: DriveMode,
    pub observation: Observation,
    pub fault: Fault,
    pub clock: FakeClock,
    pub performed: Vec<Step>,
    pub starts: u32,
    /// Give the observation away instead of copying it: a very deep value
    /// cannot be cloned on a small stack.
    pub surrender: bool,
    waiting: u32,
    /// What `perform` claims for every `act`, whatever it would report.
    pub claim: Option<StepOutcome>,
    /// How the step being polled is to end.
    expected: StepOutcome,
    /// `act` steps performed since the last start.
    acts: usize,
}

impl FakeDriver {
    pub fn new(mode: DriveMode, observation: Observation, clock: &FakeClock) -> Self {
        FakeDriver {
            mode,
            observation,
            fault: Fault::None,
            clock: clock.clone(),
            performed: Vec::new(),
            starts: 0,
            surrender: false,
            waiting: 0,
            claim: None,
            expected: StepOutcome::Done,
            acts: 0,
        }
    }

    pub fn with(mut self, fault: Fault) -> Self {
        self.fault = fault;
        self
    }

    fn report(&mut self) -> Observation {
        if self.surrender {
            std::mem::take(&mut self.observation)
        } else {
            self.observation.clone()
        }
    }

    fn tick(&self, millis: u64) {
        self.clock.0.set(self.clock.0.get() + millis);
    }
}

impl Driver for FakeDriver {
    fn mode(&self) -> DriveMode {
        self.mode
    }

    fn start(&mut self, _: &Fixture, _: Profile, _: &VectorGrant) -> Result<Progress, DriveError> {
        self.starts += 1;
        self.acts = 0;
        match self.fault {
            Fault::Start(error) => Err(error),
            Fault::StartClaims(outcome) => Ok(Progress::Done(outcome)),
            Fault::SlowStart(millis) => {
                self.tick(millis);
                Ok(Progress::Done(StepOutcome::Done))
            }
            _ => Ok(Progress::Done(StepOutcome::Done)),
        }
    }

    fn perform(&mut self, step: &Step) -> Result<Progress, DriveError> {
        self.performed.push(step.clone());
        // The step no longer says how it ends, so the fake answers from the
        // observation it was built to report.
        self.expected = match step {
            Step::Act { .. } => {
                let answers = self.observation.outcomes.as_ref();
                let next = answers.and_then(|all| all.get(self.acts).copied());
                self.acts += 1;
                self.claim.or(next).unwrap_or_default()
            }
            _ => StepOutcome::Done,
        };
        match self.fault {
            Fault::Slow(millis) => self.tick(millis),
            Fault::Pending(polls) => {
                self.waiting = polls;
                return Ok(Progress::Pending);
            }
            Fault::Frozen | Fault::Backwards | Fault::Poll(_) => return Ok(Progress::Pending),
            Fault::Panic => panic!("driver fault"),
            Fault::Perform(error) => return Err(error),
            Fault::Claims(outcome) => return Ok(Progress::Done(outcome)),
            _ => {}
        }
        Ok(Progress::Done(self.expected))
    }

    fn poll(&mut self) -> Result<Progress, DriveError> {
        match self.fault {
            Fault::Poll(error) => return Err(error),
            Fault::Frozen => return Ok(Progress::Pending),
            Fault::Backwards => {
                self.clock.0.set(self.clock.0.get().saturating_sub(1));
                return Ok(Progress::Pending);
            }
            _ => {}
        }
        self.tick(1);
        self.waiting = self.waiting.saturating_sub(1);
        Ok(if self.waiting == 0 {
            Progress::Done(self.expected)
        } else {
            Progress::Pending
        })
    }

    fn observe(&mut self) -> Result<Observation, DriveError> {
        match self.fault {
            Fault::Observe(error) => Err(error),
            Fault::SlowObserve(millis) => {
                self.tick(millis);
                Ok(self.report())
            }
            _ => Ok(self.report()),
        }
    }
}

/// What a faithful driver in `mode` would report for `vector`.
pub fn faithful(vector: &Vector, mode: DriveMode) -> Observation {
    let actor = match mode {
        DriveMode::Core => Actor::Core,
        DriveMode::Input => Actor::Person,
        DriveMode::Agent => Actor::Agent,
    };
    Observation {
        dispatched: vector
            .expect
            .dispatched
            .iter()
            .map(|e| Dispatch {
                name: e.name.clone(),
                payload: e.payload.clone(),
                actor,
            })
            .collect(),
        port_calls: vector.expect.port_calls.clone(),
        props: vector.expect.props.clone(),
        transcript: vector.expect.transcript.clone().unwrap_or_default(),
        outcomes: Some(
            vector
                .steps
                .iter()
                .filter_map(|step| match step {
                    Step::Act { outcome, .. } => Some(*outcome),
                    _ => None,
                })
                .collect(),
        ),
        snapshot: match mode {
            DriveMode::Agent => vector.expect.snapshot.clone(),
            _ => None,
        },
        tree: vector
            .expect
            .tree
            .iter()
            .filter_map(|a| match a {
                TreeAssertion::Present(node) => Some(node.clone()),
                TreeAssertion::Absent { .. } => None,
            })
            .collect(),
    }
}

pub fn json(text: &str) -> JsonValue {
    mosaic_host_vectors::json::parse(text).unwrap()
}

/// A vector with every part of `expect` filled in.
pub const FULL: &str = r#"{
  "schema": 1,
  "vector": "dialog_closes_on_back",
  "profiles": ["android-phone", "android-tablet"],
  "fixture": { "component": "ConfirmDialog", "props": { "open": true } },
  "steps": [
    { "back": {} },
    { "act": { "role": "button", "name": "Save", "action": "invoke" } },
    { "act": { "role": "textField", "name": "Title", "action": "setValue", "value": "x" } },
    { "advance": { "millis": 5 } },
    { "lifecycle": "backgrounded" }
  ],
  "expect": {
    "dispatched": [ { "name": "close" }, { "name": "save", "payload": { "a": 1, "b": [2] } } ],
    "portCalls": [ { "port": "store", "operation": "write", "args": { "n": 1 } } ],
    "props": { "open": false },
    "tree": [
      { "present": { "role": "button", "name": "Save", "states": ["focused", "disabled"] } },
      { "present": { "role": "slider", "value": 3 } },
      { "absent": { "role": "dialog" } },
      { "absent": { "role": "alert", "name": "Oops" } }
    ]
  },
  "realizable": false,
  "origin": "escape #42"
}"#;
