//! Fakes for the recorder's two collaborators. Faults are options on the
//! fakes, so nothing is patched.

#![allow(dead_code)] // each test binary uses a different part

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use mosaic_kit::{
    authored_name, Actor, Button, DispatchSink, EventName, Kit, Name, NoAgent, SinkRefused,
};
use mosaic_kit_fake::{ClockFault, Mounted, RecordClock, RecordedNode, RecordingKit};
use mosaic_semantics::Limits;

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
