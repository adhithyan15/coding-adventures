//! Fakes for the recorder's two collaborators. Faults are options on the
//! fakes, so nothing is patched.

#![allow(dead_code)] // each test binary uses a different part

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use mosaic_agent::{AgentClock, AgentStamp, AuditFault, AuditRecord, AuditSink, Recorded};
use mosaic_kit::{
    authored_name, Actor, Button, DispatchSink, EventName, Kit, Name, NoAgent, SinkRefused,
};
use mosaic_kit_fake::{ClockFault, Mounted, RecordClock, RecordedNode, RecordingKit};
use mosaic_semantics::Limits;

/// The surface's clock: it never moves.
#[derive(Clone, Default)]
pub struct Still;

impl AgentClock for Still {
    fn now_millis(&mut self) -> Result<u64, mosaic_agent::ClockFault> {
        Ok(0)
    }
}

/// The surface's records. Clones share them.
#[derive(Clone, Default)]
pub struct Audit {
    pub records: Rc<RefCell<Vec<AuditRecord>>>,
    pub fail: Rc<Cell<bool>>,
}

impl AuditSink for Audit {
    fn write(&mut self, record: &AuditRecord) -> Result<(), AuditFault> {
        if self.fail.get() {
            return Err(AuditFault);
        }
        self.records.borrow_mut().push(*record);
        Ok(())
    }

    fn finish(&mut self, seq: u64, outcome: Recorded) -> Result<(), AuditFault> {
        let mut records = self.records.borrow_mut();
        let record = records.iter_mut().rev().find(|r| r.seq == seq);
        record.ok_or(AuditFault)?.outcome = outcome;
        Ok(())
    }
}

/// Says what the script says, then counts upwards.
#[derive(Clone, Default)]
pub struct Clock {
    pub script: Rc<RefCell<Vec<Result<u64, ClockFault>>>>,
    pub now: u64,
}

impl RecordClock for Clock {
    fn now_millis(&mut self) -> Result<u64, ClockFault> {
        let mut script = self.script.borrow_mut();
        if !script.is_empty() {
            return script.remove(0);
        }
        self.now += 1;
        Ok(self.now)
    }
}

/// Keeps what it is given, or refuses it. Clones share what was seen.
#[derive(Clone, Default)]
pub struct Sink {
    pub seen: Rc<RefCell<Vec<String>>>,
    pub refuse: Rc<Cell<bool>>,
}

impl DispatchSink<NoAgent> for Sink {
    fn dispatch(&mut self, event: &EventName, _: &Actor<NoAgent>) -> Result<(), SinkRefused> {
        if self.refuse.get() {
            return Err(SinkRefused);
        }
        self.seen.borrow_mut().push(event.as_str().to_owned());
        Ok(())
    }
}

/// The same sink for a screen an agent is let into. A sink has one agent
/// stamp type, so a test says which screen it is building.
#[derive(Clone, Default)]
pub struct AgentSink(pub Sink);

impl DispatchSink<AgentStamp> for AgentSink {
    fn dispatch(&mut self, event: &EventName, _: &Actor<AgentStamp>) -> Result<(), SinkRefused> {
        DispatchSink::<NoAgent>::dispatch(&mut self.0, event, &Actor::Person)
    }
}

pub fn button(name: Name, disabled: bool, event: &str) -> RecordedNode {
    RecordingKit.button(Button {
        name,
        disabled,
        on_click: EventName::new(event).unwrap(),
    })
}

pub fn save(disabled: bool) -> RecordedNode {
    button(authored_name!("Save"), disabled, "onSave")
}

pub fn mount(nodes: Vec<RecordedNode>, sink: &Sink) -> Mounted<Clock, Sink> {
    Mounted::new(1, Limits::default(), nodes, Clock::default(), sink.clone()).unwrap()
}
