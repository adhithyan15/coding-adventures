//! Turning a [`BusTransaction`] into one BVM1 module, and the upload cap.
//!
//! # What a module looks like
//!
//! ```text
//!   PUSH bus; CALL i2c.open; LOCAL_SET 0      the handle lives in local 0
//!   <each step>
//!   <result>; RETURN_TOP                      (a read only)
//! ```
//!
//! There is no `i2c.close` call: the module halts without keeping handles, so
//! the board releases the bus.
//!
//! # A poll
//!
//! The VM cannot take a byte out of a `bytes` value, so a poll is two
//! transfers: `i2c.write_u8` sets the part's register pointer and
//! `i2c.read_u8` reads one byte, which *is* a number. With more than one try:
//!
//! ```text
//!        PUSH tries; LOCAL_SET 1
//!   top: write_u8 reg; read_u8; PUSH mask; AND; PUSH want; EQ
//!        JUMP_IF_TRUE done
//!        LOCAL_GET 1; PUSH 1; SUB; DUP; LOCAL_SET 1; NEZ
//!        JUMP_IF_FALSE give_up
//!        PUSH 1; CALL time.sleep_ms; JUMP top
//!   give_up: PUSH step_index; RETURN_TOP
//!   done:
//! ```
//!
//! A module that gives up returns a `u8`, the step's index, so the executor
//! knows which poll failed. A read returns `bytes`, so the two never look
//! alike.

use crate::error::{DeviceError, ErrorKind};
use crate::plan::Pull;
use crate::transaction::{BusStep, BusTransaction, ResultSpec};
use alloc::vec::Vec;
use board_vm_ir::{
    encode_op, stack_effect, Op, CAP_ADC_READ, CAP_GPIO_OPEN, CAP_GPIO_READ, CAP_GPIO_WRITE,
    CAP_I2C_OPEN, CAP_I2C_READ, CAP_I2C_READ_U8, CAP_I2C_TRANSFER, CAP_I2C_WRITE, CAP_I2C_WRITE_U8,
    CAP_PWM_WRITE, CAP_TIME_SLEEP_MS, MODULE_MAGIC, MODULE_VERSION,
};

/// Local slot holding the bus handle.
const HANDLE: u8 = 0;
/// Local slot holding the tries left of the current poll.
const TRIES: u8 = 1;

/// The time the builder plans for one I²C transfer: 25 ms of bus timeout plus
/// 5 ms around it. **A proposal** (BVM26 open question 15).
pub const I2C_TRANSFER_BOUND_MS: u32 = 30;
/// The time planned for the call that opens the bus.
pub const CALL_BOUND_MS: u32 = 1;

/// The bytes of a `PROGRAM_CHUNK` reply that are not the module: program id
/// (2), offset (4), length (2).
const ECHO_OVERHEAD: u32 = 8;

/// The largest module that can be uploaded today: the smaller of the board's
/// program limit and what fits in one echoed frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UploadCap(usize);

impl UploadCap {
    /// From what the board's `HELLO_ACK` and capability report advertise.
    pub fn from_board(max_program_bytes: u32, max_frame_payload: u16) -> Self {
        let frame = u32::from(max_frame_payload).saturating_sub(ECHO_OVERHEAD);
        Self(max_program_bytes.min(frame) as usize)
    }

    pub fn bytes(self) -> usize {
        self.0
    }
}

/// A compiled transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Module {
    /// The BVM1 module, ready to upload.
    pub bytes: Vec<u8>,
    /// Enough instructions for every poll to use all its tries.
    pub instruction_budget: u32,
    /// The longest the run can take, for the link timeout.
    pub worst_case_ms: u32,
    /// What it was compiled for.
    pub target: Target,
    /// `(first code offset, what was being done)`, in code order.
    pub steps: Vec<(u32, Action)>,
}

impl Module {
    /// What the board was doing at a faulting code offset.
    pub fn action_at(&self, offset: u32) -> Option<Action> {
        self.steps
            .iter()
            .take_while(|(start, _)| *start <= offset)
            .last()
            .map(|(_, action)| *action)
    }
}

/// The part a module talks to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    I2c { bus: u8, address: u8 },
    Pin(u8),
}

/// What one stretch of a module does, for error messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    OpenBus,
    Write(u8),
    Sleep,
    Poll(u8),
    Read(Option<u8>),
    OpenPin,
    ReadPin,
    WritePin,
    SamplePin,
}

/// The whole of what a module does with one pin.
///
/// ```text
///   GpioOpen    PUSH pin; PUSH mode; CALL gpio.open
///   GpioRead    PUSH pin; PUSH mode; CALL gpio.open; CALL gpio.read; RETURN_TOP
///   GpioDrive   PUSH pin; PUSH 1;    CALL gpio.open; PUSH level; CALL gpio.write
///   PwmDrive    PUSH pin; PUSH duty; CALL pwm.write
///   AdcRead     PUSH pin; CALL adc.read; RETURN_TOP
/// ```
///
/// None of them closes anything. Whether what the module claimed stays
/// claimed after it halts is decided by the run, not by the module: see
/// [`crate::session::RunMode`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinProgram {
    /// Claim an input, to find out that the board accepts it.
    GpioOpen(Pull),
    /// Return the level of an input.
    GpioRead(Pull),
    /// Make the pin an output at this level.
    GpioDrive(bool),
    /// Drive a PWM duty.
    PwmDrive(u16),
    /// Return one ADC sample, scaled to 16 bits by the board.
    AdcRead,
}

/// The code being built.
struct Emitter {
    code: Vec<u8>,
    pool: Vec<u8>,
    depth: i16,
    max_depth: i16,
    instructions: u32,
    /// Set if an instruction did not encode: the module is then refused.
    broken: bool,
}

impl Emitter {
    fn new() -> Self {
        Self {
            code: Vec::new(),
            pool: Vec::new(),
            depth: 0,
            max_depth: 0,
            instructions: 0,
            broken: false,
        }
    }

    fn op(&mut self, op: Op) {
        let mut buffer = [0; 5];
        match encode_op(op, &mut buffer) {
            Some(written) => self.code.extend_from_slice(&buffer[..written]),
            None => self.broken = true,
        }
        let (pops, pushes) = stack_effect(op);
        self.depth = self.depth - pops + pushes;
        self.max_depth = self.max_depth.max(self.depth);
        self.instructions = self.instructions.saturating_add(1);
    }

    /// The smallest push for a number.
    fn push(&mut self, value: u16) {
        match u8::try_from(value) {
            Ok(small) => self.op(Op::PushU8(small)),
            Err(_) => self.op(Op::PushU16(value)),
        }
    }

    fn call(&mut self, capability: u16) {
        // Every call used here has an id below 256.
        self.op(Op::CallU8(capability as u8));
    }

    /// `PUSH_BYTES`, reusing an identical run already in the constant pool.
    fn push_bytes(&mut self, bytes: &[u8]) {
        let found = self
            .pool
            .windows(bytes.len().max(1))
            .position(|window| window == bytes)
            .filter(|_| !bytes.is_empty());
        let offset = found.unwrap_or_else(|| {
            let at = self.pool.len();
            self.pool.extend_from_slice(bytes);
            at
        });
        self.op(Op::PushBytes {
            offset: offset as u16,
            len: bytes.len() as u8,
        });
    }

    /// Handle and address, the start of every bus call.
    fn target(&mut self, address: u8) {
        self.op(Op::LocalGet(HANDLE));
        self.push(address.into());
    }

    fn here(&self) -> u32 {
        self.code.len() as u32
    }

    /// A jump whose offset is filled in by [`Self::land`].
    fn jump(&mut self, make: fn(i8) -> Op) -> usize {
        self.op(make(0));
        self.code.len() - 1
    }

    /// Point the jump at `operand` to `target`.
    fn aim(&mut self, operand: usize, target: usize) -> Result<(), DeviceError> {
        let delta = target as isize - (operand as isize + 1);
        let delta = i8::try_from(delta).map_err(|_| {
            DeviceError::because(ErrorKind::RuleTooLarge, "a loop body is over 127 bytes")
        })?;
        self.code[operand] = delta as u8;
        Ok(())
    }

    fn land(&mut self, operand: usize) -> Result<(), DeviceError> {
        self.aim(operand, self.code.len())
    }

    fn poll(
        &mut self,
        address: u8,
        index: u8,
        (reg, mask, want, tries): (u8, u8, u8, u8),
    ) -> Result<(), DeviceError> {
        if tries > 1 {
            self.push(tries.into());
            self.op(Op::LocalSet(TRIES));
        }
        let top = self.code.len();
        let top_instructions = self.instructions;
        self.target(address);
        self.push(reg.into());
        self.call(CAP_I2C_WRITE_U8);
        self.target(address);
        self.call(CAP_I2C_READ_U8);
        if mask != 0xFF {
            self.push(mask.into());
            self.op(Op::AndU32);
        }
        self.push(want.into());
        self.op(Op::EqU32);
        let done = self.jump(Op::JumpIfTrueS8);
        if tries > 1 {
            self.op(Op::LocalGet(TRIES));
            self.push(1);
            self.op(Op::SubU32);
            self.op(Op::Dup);
            self.op(Op::LocalSet(TRIES));
            self.op(Op::NezU32);
            let give_up = self.jump(Op::JumpIfFalseS8);
            self.push(1);
            self.call(CAP_TIME_SLEEP_MS);
            self.op(Op::JumpS8(0));
            let back = self.code.len() - 1;
            self.aim(back, top)?;
            // Every further try runs the body again.
            let body = self.instructions - top_instructions;
            self.instructions = self
                .instructions
                .saturating_add(body * u32::from(tries - 1));
            self.land(give_up)?;
        }
        self.push(index.into());
        self.op(Op::ReturnTop);
        self.land(done)
    }
}

fn uleb(mut value: usize, out: &mut Vec<u8>) {
    loop {
        let byte = (value & 0x7F) as u8;
        value >>= 7;
        out.push(if value == 0 { byte } else { byte | 0x80 });
        if value == 0 {
            return;
        }
    }
}

/// Compile `transaction` for the part at `(bus, address)`.
///
/// `rule_too_large` if the module would not fit `cap`; nothing is ever sent
/// that does not.
pub fn module(
    transaction: &BusTransaction,
    bus: u8,
    address: u8,
    cap: UploadCap,
) -> Result<Module, DeviceError> {
    let mut e = Emitter::new();
    let mut steps = Vec::new();
    let mut worst = CALL_BOUND_MS;

    steps.push((e.here(), Action::OpenBus));
    e.push(bus.into());
    e.call(CAP_I2C_OPEN);
    e.op(Op::LocalSet(HANDLE));

    for (index, step) in transaction.steps().enumerate() {
        match *step {
            BusStep::Write(bytes) => {
                let bytes = bytes.as_slice();
                steps.push((e.here(), Action::Write(bytes[0])));
                e.target(address);
                if let [byte] = *bytes {
                    e.push(byte.into());
                    e.call(CAP_I2C_WRITE_U8);
                } else {
                    e.push_bytes(bytes);
                    e.call(CAP_I2C_WRITE);
                }
                worst = worst.saturating_add(I2C_TRANSFER_BOUND_MS);
            }
            BusStep::SleepMs(ms) => {
                steps.push((e.here(), Action::Sleep));
                e.push(ms);
                e.call(CAP_TIME_SLEEP_MS);
                worst = worst.saturating_add(ms.into());
            }
            BusStep::Poll {
                reg,
                mask,
                want,
                tries,
            } => {
                steps.push((e.here(), Action::Poll(reg)));
                e.poll(address, index as u8, (reg, mask, want, tries))?;
                // Two transfers a try, and the 1 ms pause between tries.
                let each = 2 * I2C_TRANSFER_BOUND_MS + 1;
                worst = worst.saturating_add(u32::from(tries) * each);
            }
        }
    }

    if let ResultSpec::Read { write, n } = *transaction.result() {
        let write = write.as_slice();
        steps.push((e.here(), Action::Read(write.first().copied())));
        e.target(address);
        if write.is_empty() {
            e.push(n.into());
            e.call(CAP_I2C_READ);
        } else {
            e.push_bytes(write);
            e.push(n.into());
            e.call(CAP_I2C_TRANSFER);
        }
        e.op(Op::ReturnTop);
        worst = worst.saturating_add(I2C_TRANSFER_BOUND_MS);
    }

    finish(e, worst, Target::I2c { bus, address }, steps, cap)
}

/// `gpio.open`'s mode argument (BVM01).
const fn input_mode(pull: Pull) -> u16 {
    match pull {
        Pull::None => 0,
        Pull::Up => 2,
        Pull::Down => 3,
    }
}
const OUTPUT_MODE: u16 = 1;

/// Compile one pin program. `rule_too_large` if it would not fit `cap`.
pub fn pin_module(program: PinProgram, pin: u8, cap: UploadCap) -> Result<Module, DeviceError> {
    let mut e = Emitter::new();
    let mut steps = Vec::new();
    let mut calls = 0;
    let mut call = |e: &mut Emitter, capability: u16, action: Action| {
        steps.push((e.here(), action));
        e.call(capability);
        calls += 1;
    };
    e.push(pin.into());
    match program {
        PinProgram::GpioOpen(pull) => {
            e.push(input_mode(pull));
            call(&mut e, CAP_GPIO_OPEN, Action::OpenPin);
        }
        PinProgram::GpioRead(pull) => {
            e.push(input_mode(pull));
            call(&mut e, CAP_GPIO_OPEN, Action::OpenPin);
            call(&mut e, CAP_GPIO_READ, Action::ReadPin);
            e.op(Op::ReturnTop);
        }
        PinProgram::GpioDrive(high) => {
            e.push(OUTPUT_MODE);
            call(&mut e, CAP_GPIO_OPEN, Action::OpenPin);
            e.op(if high { Op::PushTrue } else { Op::PushFalse });
            call(&mut e, CAP_GPIO_WRITE, Action::WritePin);
        }
        PinProgram::AdcRead => {
            call(&mut e, CAP_ADC_READ, Action::SamplePin);
            e.op(Op::ReturnTop);
        }
        PinProgram::PwmDrive(duty) => {
            e.push(duty);
            call(&mut e, CAP_PWM_WRITE, Action::WritePin);
        }
    }
    finish(e, calls * CALL_BOUND_MS, Target::Pin(pin), steps, cap)
}

/// Wrap the code and constants in the BVM1 container, and hold it to the cap.
fn finish(
    e: Emitter,
    worst: u32,
    target: Target,
    steps: Vec<(u32, Action)>,
    cap: UploadCap,
) -> Result<Module, DeviceError> {
    if e.broken {
        return Err(DeviceError::because(
            ErrorKind::Internal,
            "an instruction did not encode",
        ));
    }
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&MODULE_MAGIC);
    bytes.extend_from_slice(&[MODULE_VERSION, 0, e.max_depth as u8, 0]);
    uleb(e.code.len(), &mut bytes);
    bytes.extend_from_slice(&e.code);
    uleb(e.pool.len(), &mut bytes);
    bytes.extend_from_slice(&e.pool);
    if bytes.len() > cap.bytes() {
        return Err(DeviceError::new(ErrorKind::RuleTooLarge));
    }
    Ok(Module {
        bytes,
        instruction_budget: e.instructions.saturating_add(16),
        worst_case_ms: worst,
        target,
        steps,
    })
}
