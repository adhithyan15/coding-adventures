//! # The benchmark workloads, as Board VM bytecode
//!
//! Each workload is written once, here, with the label assembler. The same
//! bytes are uploaded to the live VM, compiled into the embedded image, and
//! ejected to C, so all three deployments run one program.
//!
//! Pins: GPIO2 is the DevKit's blue LED (output). GPIO4 is an input with the
//! internal pull-up and nothing attached, so it reads HIGH every time.
//!
//! Argument order follows the runtime: `gpio.open` takes (pin, mode) and
//! `gpio.write` takes (handle, level), each pushed left to right.

use board_vm_asm::{AsmError, Assembler};
use board_vm_ir::{
    FeatureSet, Op, CAP_GPIO_CLOSE, CAP_GPIO_OPEN, CAP_GPIO_READ, CAP_GPIO_WRITE, CAP_TIME_SLEEP_MS,
};

mod bmp388;
pub use bmp388::{sensor_edit, sensor_loop};

pub const LED: u8 = 2;
pub const INPUT: u8 = 4;
pub const MODE_OUTPUT: u8 = 1;
pub const MODE_INPUT_PULLUP: u8 = 2;

/// The ESP32 production VM's stack bound; workloads must validate against it.
pub const BOARD_MAX_STACK: u8 = 32;

/// `mix`: the state update constants. Knuth's MMIX LCG multiplier and
/// increment, then an xorshift, so every iteration exercises MUL, ADD, SHR
/// and XOR on full 32-bit values.
pub const MIX_SEED: u32 = 0x1234_5678;
pub const MIX_MUL: u32 = 1_664_525;
pub const MIX_ADD: u32 = 1_013_904_223;
pub const MIX_SHIFT: u8 = 13;
pub const MIX_ITERATIONS: u16 = 256;

/// 500, not the pilot's 1000: every workload's trace must fit the bench's
/// trace buffer on the smallest board (Uno R4 WiFi, 32 KB RAM) beside the
/// live endpoint. The largest trace is now mix (516 events).
pub const TOGGLE_WRITES: u16 = 500;

pub const PULSES: u8 = 5;
pub const PULSE_HIGH_MS: u16 = 100;
pub const PULSE_LOW_MS: u16 = 200;

const fn call(cap: u16) -> Op {
    Op::CallU8(cap as u8)
}

fn open(asm: &mut Assembler, pin: u8, mode: u8, local: u8) {
    asm.op(Op::PushU8(pin))
        .op(Op::PushU8(mode))
        .op(call(CAP_GPIO_OPEN))
        .op(Op::LocalSet(local));
}

fn close(asm: &mut Assembler, local: u8) {
    asm.op(Op::LocalGet(local)).op(call(CAP_GPIO_CLOSE));
}

/// `local -= 1; if local != 0 goto top`
fn count_down(asm: &mut Assembler, local: u8, top: board_vm_asm::Label) {
    asm.op(Op::LocalGet(local))
        .op(Op::PushU8(1))
        .op(Op::SubU32)
        .op(Op::LocalSet(local))
        .op(Op::LocalGet(local))
        .op(Op::NezU32)
        .jump_if_true(top);
}

fn finish(asm: Assembler, max_stack: u8) -> Result<Vec<u8>, AsmError> {
    asm.finish(max_stack, 0, FeatureSet::blink_mvp(), BOARD_MAX_STACK)
}

/// ```text
/// led = open(2, OUTPUT); input = open(4, INPUT_PULLUP)
/// state = SEED; n = 256
/// do {
///   state = state * MUL + ADD + (read(input) ? 1 : 0)
///   state = state ^ (state >> 13)
///   write(led, (state >> 31) != 0)
/// } while (--n != 0)
/// write(led, LOW); close(led); close(input)
/// return state
/// ```
pub fn mix() -> Result<Vec<u8>, AsmError> {
    mix_seed(MIX_SEED)
}

pub fn mix_edit(edit: u16) -> Result<Vec<u8>, AsmError> {
    mix_seed(MIX_SEED ^ u32::from(edit))
}

fn mix_seed(seed: u32) -> Result<Vec<u8>, AsmError> {
    let mut asm = Assembler::new();
    open(&mut asm, LED, MODE_OUTPUT, 0);
    open(&mut asm, INPUT, MODE_INPUT_PULLUP, 1);
    asm.op(Op::PushU32(seed)).op(Op::LocalSet(2));
    asm.op(Op::PushU16(MIX_ITERATIONS)).op(Op::LocalSet(3));
    let top = asm.label();
    asm.bind(top);
    asm.op(Op::LocalGet(2))
        .op(Op::PushU32(MIX_MUL))
        .op(Op::MulU32)
        .op(Op::PushU32(MIX_ADD))
        .op(Op::AddU32)
        .op(Op::LocalGet(1))
        .op(call(CAP_GPIO_READ))
        .op(Op::BoolToU32)
        .op(Op::AddU32)
        .op(Op::LocalSet(2));
    asm.op(Op::LocalGet(2))
        .op(Op::LocalGet(2))
        .op(Op::PushU8(MIX_SHIFT))
        .op(Op::ShrU32)
        .op(Op::XorU32)
        .op(Op::LocalSet(2));
    asm.op(Op::LocalGet(0))
        .op(Op::LocalGet(2))
        .op(Op::PushU8(31))
        .op(Op::ShrU32)
        .op(Op::NezU32)
        .op(call(CAP_GPIO_WRITE));
    count_down(&mut asm, 3, top);
    asm.op(Op::LocalGet(0))
        .op(Op::PushFalse)
        .op(call(CAP_GPIO_WRITE));
    close(&mut asm, 0);
    close(&mut asm, 1);
    asm.op(Op::LocalGet(2)).op(Op::ReturnTop);
    finish(asm, 4)
}

/// ```text
/// led = open(2, OUTPUT); n = count
/// do { write(led, (n & 1) == 0) } while (--n != 0)   // HIGH, LOW, ... LOW
/// close(led)
/// ```
///
/// `count` is 1,000 for the benchmark; the iteration-latency runs edit it.
pub fn toggle_n(count: u16) -> Result<Vec<u8>, AsmError> {
    let mut asm = Assembler::new();
    open(&mut asm, LED, MODE_OUTPUT, 0);
    asm.op(Op::PushU16(count)).op(Op::LocalSet(1));
    let top = asm.label();
    asm.bind(top);
    asm.op(Op::LocalGet(0))
        .op(Op::LocalGet(1))
        .op(Op::PushU8(1))
        .op(Op::AndU32)
        .op(Op::PushU8(0))
        .op(Op::EqU32)
        .op(call(CAP_GPIO_WRITE));
    count_down(&mut asm, 1, top);
    close(&mut asm, 0);
    asm.op(Op::Halt);
    finish(asm, 3)
}

pub fn toggle() -> Result<Vec<u8>, AsmError> {
    toggle_n(TOGGLE_WRITES)
}

/// ```text
/// led = open(2, OUTPUT); n = 5
/// do { write(led, HIGH); sleep(100); write(led, LOW); sleep(200) } while (--n != 0)
/// close(led)
/// ```
pub fn pulse() -> Result<Vec<u8>, AsmError> {
    let mut asm = Assembler::new();
    open(&mut asm, LED, MODE_OUTPUT, 0);
    asm.op(Op::PushU8(PULSES)).op(Op::LocalSet(1));
    let top = asm.label();
    asm.bind(top);
    asm.op(Op::LocalGet(0))
        .op(Op::PushTrue)
        .op(call(CAP_GPIO_WRITE));
    asm.op(Op::PushU16(PULSE_HIGH_MS))
        .op(call(CAP_TIME_SLEEP_MS));
    asm.op(Op::LocalGet(0))
        .op(Op::PushFalse)
        .op(call(CAP_GPIO_WRITE));
    asm.op(Op::PushU16(PULSE_LOW_MS))
        .op(call(CAP_TIME_SLEEP_MS));
    count_down(&mut asm, 1, top);
    close(&mut asm, 0);
    asm.op(Op::Halt);
    finish(asm, 2)
}

/// The program the iteration-latency runs edit: `toggle` with a count that
/// changes on every edit, so each edit is a real change to the program.
pub fn edit(edit_number: u16) -> Result<Vec<u8>, AsmError> {
    toggle_n(10 + 2 * edit_number)
}

pub fn by_name(name: &str) -> Option<Result<Vec<u8>, AsmError>> {
    match name {
        "sensor_loop" => Some(sensor_loop()),
        "mix" => Some(mix()),
        "toggle" => Some(toggle()),
        "pulse" => Some(pulse()),
        _ => name
            .strip_prefix("edit")
            .and_then(|n| n.parse::<u16>().ok())
            .map(edit),
    }
}

pub const NAMES: [&str; 3] = ["mix", "toggle", "pulse"];
