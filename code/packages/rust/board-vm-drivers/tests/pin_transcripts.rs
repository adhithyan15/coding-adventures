//! BVM26 section 8 for the pin devices: conformance transcripts and their
//! negative controls.
//!
//! `code/fixtures/board-vm/devices/d2_transcripts.json` records, for each
//! case, every module the library sends, how it asks the board to run it
//! (`keep` is what makes a lamp stay lit), what the board answers and what
//! the user sees. Every language package must send the same bytes.
//!
//! Regenerate it, after a deliberate change, from the Rust workspace:
//!
//! ```text
//! cargo test -q -p board-vm-drivers --test pin_transcripts -- --ignored --nocapture \
//!   | sed -n '/^{$/,/^}$/p' > ../../fixtures/board-vm/devices/d2_transcripts.json
//! ```

mod support;

use board_vm_drivers::button::{Active, Button};
use board_vm_drivers::plan::{PinMode, Pull};
use board_vm_drivers::session::{BoardLink, LinkFailure, RunReply, Value};
use board_vm_drivers::Analog;
use board_vm_drivers::{Led, LedOptions, Load, PinRef, ResourcePlan, RunMode, Session};
use board_vm_fake_peripherals::{
    AnalogShape, AnalogSource, BusConfig, Button as FakeButton, FakeBus, FaultPlan, Input,
    Timebase, VirtualClock,
};
use serde_json::{json, Value as Json};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use support::*;

/// Compiled in, so that the tests read no file while they run.
const FIXTURE: &str = include_str!("../../../../fixtures/board-vm/devices/d2_transcripts.json");

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn mode_name(mode: RunMode) -> &'static str {
    match mode {
        RunMode::Release => "release",
        RunMode::Keep => "keep",
    }
}

type Log = Rc<RefCell<Vec<Json>>>;

/// Records what crosses the link, over the real runtime.
struct Recorder {
    inner: Link,
    log: Log,
}

impl BoardLink for Recorder {
    fn upload(&mut self, module: &[u8]) -> Result<(), LinkFailure> {
        self.log.borrow_mut().push(json!({ "upload": hex(module) }));
        self.inner.upload(module)
    }
    fn run(&mut self, budget: u32, mode: RunMode) -> Result<RunReply, LinkFailure> {
        let reply = self.inner.run(budget, mode)?;
        let value = match reply.value {
            Value::Unit => json!("unit"),
            Value::Bool(level) => json!({ "bool": level }),
            Value::U16(code) => json!({ "u16": code }),
            _ => json!("other"),
        };
        self.log
            .borrow_mut()
            .push(json!({ "run": mode_name(mode), "value": value }));
        Ok(reply)
    }
    fn reset_vm(&mut self) -> Result<(), LinkFailure> {
        self.log.borrow_mut().push(json!({ "reset_vm": true }));
        self.inner.reset_vm()
    }
    fn timeout_ms(&self) -> u32 {
        self.inner.timeout_ms()
    }
    fn set_timeout_ms(&mut self, ms: u32) -> Result<(), LinkFailure> {
        self.inner.set_timeout_ms(ms)
    }
}

/// Answers from a transcript, and refuses anything that differs from it.
struct Replay(Log, VecDeque<Json>);

impl Replay {
    fn expect(&mut self, what: &Json) -> Result<Json, LinkFailure> {
        match self.1.pop_front() {
            Some(entry)
                if what
                    .as_object()
                    .unwrap()
                    .iter()
                    .all(|(k, v)| &entry[k] == v) =>
            {
                self.0.borrow_mut().push(entry.clone());
                Ok(entry)
            }
            _ => Err(LinkFailure::Transport),
        }
    }
}

impl BoardLink for Replay {
    fn upload(&mut self, module: &[u8]) -> Result<(), LinkFailure> {
        self.expect(&json!({ "upload": hex(module) })).map(|_| ())
    }
    fn run(&mut self, _: u32, mode: RunMode) -> Result<RunReply, LinkFailure> {
        let entry = self.expect(&json!({ "run": mode_name(mode) }))?;
        let value = match &entry["value"] {
            Json::String(_) => Value::Unit,
            other => match other["bool"].as_bool() {
                Some(level) => Value::Bool(level),
                None => Value::U16(other["u16"].as_u64().unwrap() as u16),
            },
        };
        Ok(RunReply {
            status: board_vm_drivers::session::RunStatus::Halted,
            value,
        })
    }
    fn reset_vm(&mut self) -> Result<(), LinkFailure> {
        self.expect(&json!({ "reset_vm": true })).map(|_| ())
    }
    fn timeout_ms(&self) -> u32 {
        5_000
    }
    fn set_timeout_ms(&mut self, _: u32) -> Result<(), LinkFailure> {
        Ok(())
    }
}

/// One case: what the user does, and what the user sees.
#[derive(Debug, Clone, Copy)]
enum Case {
    /// A button to ground, held for the second of three reads.
    Button,
    /// A lamp: open with safe off, on, on again, off, close.
    Lamp {
        active: Active,
        permille: Option<u16>,
    },
    /// Three samples against a 3300 mV reference.
    Analog,
}

const CASES: [(&str, Case); 5] = [
    ("analog, 3300 mV", Case::Analog),
    ("button, pull up, active low", Case::Button),
    (
        "led on gpio, active high",
        Case::Lamp {
            active: Active::High,
            permille: None,
        },
    ),
    (
        "led on gpio, active low",
        Case::Lamp {
            active: Active::Low,
            permille: None,
        },
    ),
    (
        "led on pwm at 500, active low",
        Case::Lamp {
            active: Active::Low,
            permille: Some(500),
        },
    ),
];

/// Run a case over any link; `clock` advances between the button's reads.
fn run_case<L: BoardLink>(case: Case, link: L, clock: &'static VirtualClock) -> Json {
    let mut session = Session::new(
        link,
        SharedClock(clock),
        ResourcePlan::new(profile(), features()),
        cap(),
    );
    let seen = |result: Result<String, board_vm_drivers::DeviceError>| match result {
        Ok(text) => json!(text),
        Err(error) => json!({ "error": error.kind.name() }),
    };
    let mut saw = Vec::new();
    match case {
        Case::Button => {
            let grant = session
                .plan_mut()
                .pin(PinRef::Number(2), PinMode::Input(Pull::Up))
                .unwrap();
            let mut button = Button::new(grant, Active::Low).unwrap();
            saw.push(seen(button.open(&mut session).map(|()| "open".into())));
            for _ in 0..3 {
                let read = button.read(&mut session);
                saw.push(seen(read.map(|r| {
                    format!(
                        "pressed={} raw={}",
                        r.value("pressed").unwrap(),
                        hex(r.raw())
                    )
                })));
                clock.elapse_us(100_000);
            }
        }
        Case::Analog => {
            let grant = session
                .plan_mut()
                .pin(PinRef::Number(14), PinMode::Analog)
                .unwrap();
            let mut input = Analog::new(grant, Some(3300)).unwrap();
            saw.push(seen(input.open(&mut session).map(|()| "open".into())));
            for _ in 0..3 {
                let read = input.read(&mut session);
                saw.push(seen(read.map(|r| {
                    format!(
                        "sample={} voltage={} raw={}",
                        r.value("sample").unwrap(),
                        r.value("voltage").unwrap(),
                        hex(r.raw())
                    )
                })));
            }
        }
        Case::Lamp { active, permille } => {
            let (pin, mode) = match permille {
                None => (13, PinMode::Output),
                Some(_) => (3, PinMode::Pwm),
            };
            let grant = session.plan_mut().pin(PinRef::Number(pin), mode).unwrap();
            let options = LedOptions {
                active,
                load: Load::Indicator,
                safe_on: false,
                brightness_permille: permille,
            };
            let mut led = Led::new(grant, options).unwrap();
            saw.push(seen(led.open(&mut session).map(|_| "off".into())));
            for value in [true, true, false] {
                let set = led.set(&mut session, value);
                saw.push(seen(set.map(|_| format!("set {value}"))));
            }
            saw.push(seen(led.close(&mut session).map(|()| "closed".into())));
        }
    }
    Json::Array(saw)
}

fn record(name: &str, case: Case) -> Json {
    let clock = leak_clock();
    let mut bus = FakeBus::new(clock, BusConfig::default());
    if matches!(case, Case::Button) {
        let part = FakeButton::to_ground(1).press(50_000, 100_000);
        bus.connect(2, Input::Button(part), FaultPlan::new())
            .unwrap();
    }
    if matches!(case, Case::Analog) {
        let codes = AnalogShape::Replay(&[7, 0, 32_768, 65_535]);
        let part = AnalogSource::new(codes, 1);
        bus.connect(14, Input::Analog(part), FaultPlan::new())
            .unwrap();
    }
    let bus = Rc::new(RefCell::new(bus));
    let log = Log::default();
    let link = Recorder {
        inner: Link::new(bus, clock),
        log: log.clone(),
    };
    let saw = run_case(case, link, clock);
    let calls = log.borrow().clone();
    json!({ "name": name, "link": calls, "saw": saw })
}

fn recorded() -> Json {
    let cases: Vec<Json> = CASES.iter().map(|(n, c)| record(n, *c)).collect();
    json!({ "version": 1, "cases": cases })
}

/// Whether replaying `link` gives exactly the calls and what was seen.
fn replays(case: Case, link: &[Json], saw: &Json) -> bool {
    let log = Log::default();
    let replay = Replay(log.clone(), link.iter().cloned().collect());
    let got = run_case(case, replay, leak_clock());
    let used = log.borrow().len();
    &got == saw && used == link.len()
}

#[test]
fn the_library_still_produces_the_recorded_transcripts() {
    let fixture: Json = serde_json::from_str(FIXTURE).unwrap();
    assert_eq!(recorded(), fixture);
}

#[test]
fn every_recorded_case_replays_and_a_changed_one_does_not() {
    let fixture: Json = serde_json::from_str(FIXTURE).unwrap();
    for ((name, case), entry) in CASES.iter().zip(fixture["cases"].as_array().unwrap()) {
        assert_eq!(entry["name"], *name);
        let link = entry["link"].as_array().unwrap();
        let saw = &entry["saw"];
        assert!(replays(*case, link, saw), "{name}");

        // Negative controls: each of these must be noticed.
        let mut byte = link.clone();
        let text = byte[0]["upload"].as_str().unwrap();
        let flipped = format!("{}ff", &text[..text.len() - 2]);
        assert_ne!(flipped, text);
        byte[0]["upload"] = json!(flipped);
        assert!(!replays(*case, &byte, saw), "{name}: a changed byte");

        let mut mode = link.clone();
        let other = if mode[1]["run"] == "keep" {
            "release"
        } else {
            "keep"
        };
        mode[1]["run"] = json!(other);
        assert!(!replays(*case, &mode, saw), "{name}: a changed run mode");

        assert!(
            !replays(*case, &link[..link.len() - 1], saw),
            "{name}: short"
        );
        let mut swapped = link.clone();
        let last = swapped.len() - 1;
        swapped.swap(0, last);
        assert!(!replays(*case, &swapped, saw), "{name}: reordered");
    }
}

#[test]
#[ignore = "prints the fixture; run it after a deliberate change"]
fn regenerate() {
    println!("{}", serde_json::to_string_pretty(&recorded()).unwrap());
}
