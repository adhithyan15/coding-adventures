//! A generic part for people writing their own drivers.
//!
//! Two shapes, both taking the same [`crate::FaultPlan`] as the sensors:
//!
//! * [`RegisterMap`]: 256 registers with reset values. A write is a register
//!   number followed by data; both reading and writing auto-increment.
//! * [`Script`]: an exact conversation, "expect these bytes, answer those",
//!   one step per transaction. Anything else is NACKed and recorded, so a test
//!   can assert that the driver said precisely what the data sheet asks.

use crate::fault::FaultKind;
use crate::target::I2cTarget;

/// A register file.
#[derive(Debug, Clone)]
pub struct RegisterMap {
    registers: [u8; 256],
    reset: [u8; 256],
    pointer: u8,
    addressed: bool,
}

impl Default for RegisterMap {
    fn default() -> Self {
        Self::new()
    }
}

impl RegisterMap {
    /// All registers zero.
    pub const fn new() -> Self {
        Self {
            registers: [0; 256],
            reset: [0; 256],
            pointer: 0,
            addressed: false,
        }
    }

    /// Give registers from `start` on their reset values.
    pub fn with_reset(mut self, start: u8, values: &[u8]) -> Self {
        for (offset, &value) in values.iter().enumerate() {
            let at = usize::from(start.wrapping_add(offset as u8));
            self.registers[at] = value;
            self.reset[at] = value;
        }
        self
    }

    /// The current value of a register.
    pub fn get(&self, register: u8) -> u8 {
        self.registers[usize::from(register)]
    }

    /// Change a register, as the part's own hardware would.
    pub fn set(&mut self, register: u8, value: u8) {
        self.registers[usize::from(register)] = value;
    }
}

/// One expected transaction: what must be written, and what is read back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptStep<'s> {
    pub write: &'s [u8],
    pub reply: &'s [u8],
}

/// A borrowed list of steps and how far the conversation has got.
#[derive(Debug, Clone)]
pub struct Script<'s> {
    steps: &'s [ScriptStep<'s>],
    next: usize,
    written: usize,
    read: usize,
    failed_step: Option<usize>,
}

impl<'s> Script<'s> {
    /// Start at the first step.
    pub const fn new(steps: &'s [ScriptStep<'s>]) -> Self {
        Self {
            steps,
            next: 0,
            written: 0,
            read: 0,
            failed_step: None,
        }
    }

    /// Every step happened exactly as written.
    pub fn finished(&self) -> bool {
        self.failed_step.is_none() && self.next == self.steps.len()
    }

    /// The first step where the driver did something else (the number of
    /// steps, if it kept talking after the last one).
    pub fn failed_step(&self) -> Option<usize> {
        self.failed_step
    }

    fn fail(&mut self) {
        self.failed_step.get_or_insert(self.next);
    }
}

/// Either kind of scripted part.
///
/// The register file is much larger than a script's few indices. Boxing it
/// would need a heap, which this crate does not have.
#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub enum ScriptedPart<'s> {
    Registers(RegisterMap),
    Script(Script<'s>),
}

impl I2cTarget for ScriptedPart<'_> {
    fn start(&mut self, _now_us: u64) {
        match self {
            Self::Registers(map) => map.addressed = false,
            Self::Script(script) => {
                script.written = 0;
                script.read = 0;
            }
        }
    }

    fn write_byte(&mut self, _now_us: u64, byte: u8) -> bool {
        match self {
            Self::Registers(map) => {
                if map.addressed {
                    map.registers[usize::from(map.pointer)] = byte;
                    map.pointer = map.pointer.wrapping_add(1);
                } else {
                    map.pointer = byte;
                    map.addressed = true;
                }
                true
            }
            Self::Script(script) => {
                let expected = script
                    .steps
                    .get(script.next)
                    .and_then(|step| step.write.get(script.written));
                let matches = expected == Some(&byte);
                if matches {
                    script.written += 1;
                } else {
                    script.fail();
                }
                matches
            }
        }
    }

    fn read_byte(&mut self, _now_us: u64) -> u8 {
        match self {
            Self::Registers(map) => {
                let value = map.registers[usize::from(map.pointer)];
                map.pointer = map.pointer.wrapping_add(1);
                value
            }
            Self::Script(script) => {
                let value = script
                    .steps
                    .get(script.next)
                    .and_then(|step| step.reply.get(script.read));
                if let Some(&value) = value {
                    script.read += 1;
                    value
                } else {
                    // Nobody drives SDA: the pull-up reads as ones.
                    script.fail();
                    0xFF
                }
            }
        }
    }

    fn stop(&mut self, _now_us: u64) {
        if let Self::Script(script) = self {
            let complete = script.steps.get(script.next).is_some_and(|step| {
                step.write.len() == script.written && step.reply.len() == script.read
            });
            if !complete {
                script.fail();
            }
            script.next = (script.next + 1).min(script.steps.len());
        }
    }

    /// A register map forgets its writes. A script keeps its place: it
    /// describes the conversation the test expects, not the part's state.
    fn power_cycle(&mut self, _now_us: u64) {
        if let Self::Registers(map) = self {
            map.registers = map.reset;
            map.pointer = 0;
        }
    }

    /// A scripted part has no chip id, readings or calibration of its own,
    /// and only a register map has state that losing power could clear.
    fn supports(&self, fault: FaultKind) -> bool {
        matches!(self, Self::Registers(_)) && fault == FaultKind::PowerCycle
    }

    fn register_pointer(&self) -> Option<u8> {
        match self {
            Self::Registers(map) => Some(map.pointer),
            Self::Script(_) => None,
        }
    }
}
