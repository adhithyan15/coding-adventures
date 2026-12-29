//! What admission promises, checked against what the runtime does.
//!
//! `board_vm_ir::validate` proves, without running anything, that every
//! instruction of a program has one stack depth on every path, never pops an
//! empty stack and never passes the declared `max_stack` (BVM02, "Stack depth
//! on every path"). The runtime still checks every push and pop. This test
//! connects the two: it generates random programs, keeps the ones admission
//! accepts, runs each on a fresh runtime, and requires that none of them ever
//! stops with `StackOverflow` or `StackUnderflow`.
//!
//! Two things are tested at once:
//!
//! * the validator's path rule. An admitted program whose paths disagree
//!   (a loop that pushes once per lap, a jump over a push) would fail here;
//! * the two hand-kept tables of stack effects, `board_vm_ir::stack_effect`
//!   and the pops and pushes each handler and capability really does in the
//!   runtime. If they ever drift apart, an admitted program reaches a depth
//!   the validator did not predict.
//!
//! Every other way a run can end is allowed: a value of the wrong type, a
//! closed handle, an exhausted budget. Admission does not promise those.

use board_vm_ir::{
    encode_op, validate, CapabilitySet, Module, Op, ValidateError, CAP_GPIO_CLOSE, CAP_GPIO_OPEN,
    CAP_GPIO_READ, CAP_GPIO_WRITE, CAP_TIME_NOW_MS, CAP_TIME_SLEEP_MS,
};
use board_vm_runtime::{
    BoardHal, GpioMode, HalError, Level, RunCursor, RunEnd, Runtime, RuntimeErrorKind,
};

const STACK: usize = 4;

/// A board on which every operation succeeds, so a run ends only on its own
/// terms: halt, return, budget, or an error of the program's making.
#[derive(Default)]
struct AgreeableHal {
    next_token: u32,
}

impl BoardHal for AgreeableHal {
    // BVM22 release operations. This fake drives no real pins, so there is
    // nothing to return to a safe state.
    const PIN_COUNT: u16 = 256;
    fn pwm_release(&mut self, _pin: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn dac_release(&mut self, _pin: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn led_matrix_release(&mut self) -> Result<(), HalError> {
        Ok(())
    }
    fn i2c_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn spi_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn uart_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn can_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn fault_stop(&mut self) -> bool {
        true
    }

    /// No buses: nothing for a bus to hold.
    fn bus_lines(&self, _kind: board_vm_runtime::BusKind, _bus: u16) -> board_vm_runtime::BusLines {
        board_vm_runtime::BusLines::NONE
    }

    fn capabilities(&self) -> CapabilitySet {
        CapabilitySet::blink_mvp()
    }

    fn gpio_open(&mut self, _pin: u16, _mode: GpioMode) -> Result<u32, HalError> {
        self.next_token += 1;
        Ok(self.next_token)
    }

    fn gpio_write(&mut self, _token: u32, _level: Level) -> Result<(), HalError> {
        Ok(())
    }

    fn gpio_read(&mut self, _token: u32) -> Result<Level, HalError> {
        Ok(Level::High)
    }

    fn gpio_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }

    fn sleep_ms(&mut self, _duration_ms: u16) -> Result<(), HalError> {
        Ok(())
    }

    fn now_ms(&self) -> u32 {
        7
    }

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        Ok(self.now_ms())
    }
}

/// xorshift64: seeded, so a failing case can be replayed from its number.
fn next_random(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

/// Every instruction the runtime executes except `PUSH_BYTES`, whose constant
/// pool is a separate, cold path. Jumps get their offsets afterwards.
fn random_op(state: &mut u64) -> Op {
    let small = (next_random(state) % 4) as u8;
    let capability = |id: u16| Op::CallU8(id as u8);
    match next_random(state) % 36 {
        0 => Op::Halt,
        1 => Op::Nop,
        2 => Op::PushFalse,
        3 | 4 => Op::PushTrue,
        5 | 6 => Op::PushU8(small),
        7 => Op::PushU16(u16::from(small) + 300),
        8 => Op::PushU32(70_000),
        9 => Op::PushI16(-2),
        10 => Op::Dup,
        11 | 12 => Op::Drop,
        13 => Op::Swap,
        14 => Op::Over,
        15 | 16 => Op::JumpS8(0),
        17 => Op::JumpIfFalseS8(0),
        18 | 19 => Op::JumpIfTrueS8(0),
        20 => capability(CAP_GPIO_OPEN),
        21 => capability(CAP_GPIO_WRITE),
        22 => capability(CAP_GPIO_READ),
        23 => capability(CAP_GPIO_CLOSE),
        24 => capability(CAP_TIME_SLEEP_MS),
        25 => Op::CallU16(CAP_TIME_NOW_MS),
        26 => Op::ReturnTop,
        27 => Op::LocalGet(small),
        28 => Op::LocalSet(small),
        29 => Op::AddU32,
        30 => Op::SubU32,
        31 => Op::EqU32,
        32 => Op::LtU32,
        33 => Op::NezU32,
        34 => Op::BoolToU32,
        _ => [
            Op::MulU32,
            Op::AndU32,
            Op::OrU32,
            Op::XorU32,
            Op::ShlU32,
            Op::ShrU32,
        ][(next_random(state) % 6) as usize],
    }
}

/// A short random program whose jumps land on instruction starts, so that
/// what admission refuses is mostly the stack, not the encoding.
fn random_program(state: &mut u64) -> Vec<u8> {
    let count = 1 + (next_random(state) % 24) as usize;
    let mut code = Vec::new();
    let mut starts = Vec::new();
    let mut jumps = Vec::new();
    for _ in 0..count {
        let op = random_op(state);
        starts.push(code.len());
        if matches!(
            op,
            Op::JumpS8(_) | Op::JumpIfFalseS8(_) | Op::JumpIfTrueS8(_)
        ) {
            jumps.push(code.len());
        }
        let mut buffer = [0u8; 8];
        let len = encode_op(op, &mut buffer).expect("opcode fits");
        code.extend_from_slice(&buffer[..len]);
    }
    starts.push(code.len());
    for &at in &jumps {
        let next = at + 2;
        let target = starts[(next_random(state) % starts.len() as u64) as usize];
        code[at + 1] = (target as isize - next as isize) as i8 as u8;
    }
    code
}

#[test]
fn no_admitted_program_ever_stops_on_a_stack_error() {
    let mut state = 0x2545_F491_4F6C_DD1Du64;
    let mut admitted = 0;
    let mut refused_for_paths = 0;
    for case in 0..200_000 {
        let code = random_program(&mut state);
        let module = Module {
            flags: 0,
            max_stack: STACK as u8,
            code: &code,
            const_pool: &[],
        };
        match validate(&module, CapabilitySet::blink_mvp(), STACK as u8) {
            Ok(()) => admitted += 1,
            Err(ValidateError::StackDepthMismatch(_)) => {
                refused_for_paths += 1;
                continue;
            }
            Err(_) => continue,
        }
        let mut vm: Runtime<AgreeableHal, STACK, 4> = Runtime::new(AgreeableHal::default());
        let mut cursor = RunCursor::new();
        if let Err(error) = vm.run_code_slice(&code, &mut cursor, 2_000, RunEnd::BACKGROUND) {
            assert!(
                !matches!(
                    error.kind,
                    RuntimeErrorKind::StackOverflow | RuntimeErrorKind::StackUnderflow
                ),
                "case {case}: admitted, but stopped with {:?} at {}: {code:02x?}",
                error.kind,
                error.ip
            );
        }
    }
    // Enough of both kinds that the test means something.
    assert!(admitted > 5_000, "only {admitted} programs admitted");
    assert!(
        refused_for_paths > 1_000,
        "only {refused_for_paths} refused for disagreeing paths"
    );
}
