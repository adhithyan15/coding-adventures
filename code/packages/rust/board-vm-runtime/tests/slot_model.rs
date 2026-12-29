//! # The eight-byte stack slots against a reference model
//!
//! The runtime stores its operand stack and locals as eight-byte [`Slot`]s,
//! with any byte buffer kept in a side table at the same index (see `Slot` in
//! `src/lib.rs` for why). That representation is an optimisation: programs
//! must not be able to tell it from the plain `[Value; N]` stack it replaced.
//!
//! This file checks exactly that. [`Model`] is a deliberately naive
//! interpreter for the stack and local instructions, written straight from
//! the BVM1 rules with a `Vec<Value>` stack and an array of `Value` locals:
//! no slots, no side tables, nothing shared with the runtime's code. Seeded
//! random programs run on both; the result (returned value or error kind and
//! ip, and the stack depth) must agree, case by case.
//!
//! The programs are not validated (they reach the interpreter through
//! `run_admitted_module_slice`, which trusts its caller), so underflow,
//! overflow, bad local indexes and bad constant ranges are all exercised, not
//! just the happy path. Every case also runs in random budget slices, so a
//! paused run's stack and locals must survive between slices, and every
//! runtime is reused across cases, so a fresh run must not see the previous
//! program's locals.
//!
//! A slice only pauses after a taken backward jump (BVM03, "Instruction
//! Budget"), and stack programs are straight-line. So the generator scatters
//! [`PAUSE`] through each program: three jumps that touch neither the stack
//! nor the locals, go backwards once, and continue with the instruction after
//! them. The model treats a jump as a no-op, which for these three is exactly
//! what they are.
//!
//! [`Slot`]: board_vm_runtime

use board_vm_ir::{encode_op, CapabilitySet, Module, Op, CAP_GPIO_CLOSE, CAP_GPIO_OPEN};
use board_vm_runtime::{
    BoardHal, ByteBuffer, GpioMode, HalError, Level, RunCursor, RunEnd, RunStatus, Runtime,
    RuntimeErrorKind, Value,
};

const STACK: usize = 12;
const LOCALS: usize = board_vm_ir::MAX_LOCALS;

/// A board that accepts every GPIO operation; these tests are about the
/// stack, so the HAL only has to stay out of the way.
#[derive(Default)]
struct QuietHal {
    writes: u32,
}

impl BoardHal for QuietHal {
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
    fn gpio_open(&mut self, pin: u16, _mode: GpioMode) -> Result<u32, HalError> {
        Ok(pin as u32)
    }
    fn gpio_write(&mut self, _token: u32, _level: Level) -> Result<(), HalError> {
        self.writes += 1;
        Ok(())
    }
    fn gpio_read(&mut self, _token: u32) -> Result<Level, HalError> {
        Ok(Level::Low)
    }
    fn gpio_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn sleep_ms(&mut self, _duration_ms: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn now_ms(&self) -> u32 {
        0
    }

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        Ok(self.now_ms())
    }
}

type Vm = Runtime<QuietHal, STACK, 4>;

fn assemble(ops: &[Op]) -> Vec<u8> {
    let mut code = Vec::new();
    for &op in ops {
        let mut buffer = [0u8; 8];
        let len = encode_op(op, &mut buffer).expect("opcode fits");
        code.extend_from_slice(&buffer[..len]);
    }
    code
}

/// Marsaglia's xorshift64, seeded so a failing case can be replayed.
struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % bound
    }
}

/// A place where a sliced run can pause, with no other effect:
///
/// ```text
///   p+0: JUMP +2  (to p+4) --.
///   p+2: JUMP +2  (to p+6) <-|--.   third, and out
///   p+4: JUMP -4  (to p+2) <-'  |   second: backwards, a check point
///   p+6: ...                 <--'
/// ```
///
/// All three run exactly once, so they count as three instructions and move
/// the instruction pointer by their six bytes, as three no-ops would.
const PAUSE: [Op; 3] = [Op::JumpS8(2), Op::JumpS8(2), Op::JumpS8(-4)];

/// What a run ends in: a returned value and the stack depth left behind,
/// or an error kind at an instruction offset.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Outcome {
    Returned { value: Value, depth: usize },
    Halted { depth: usize },
    Failed { kind: RuntimeErrorKind, ip: usize },
}

/// The reference: BVM1's stack and local rules, written plainly.
struct Model<'a> {
    stack: Vec<Value>,
    locals: [Value; LOCALS],
    pool: &'a [u8],
}

impl<'a> Model<'a> {
    fn run(pool: &'a [u8], ops: &[Op]) -> Outcome {
        let mut model = Model {
            stack: Vec::new(),
            locals: [Value::Unit; LOCALS],
            pool,
        };
        let mut ip = 0;
        for &op in ops {
            let mut buffer = [0u8; 8];
            let len = encode_op(op, &mut buffer).unwrap();
            if let Err(kind) = model.step(op) {
                return Outcome::Failed { kind, ip };
            }
            if op == Op::ReturnTop {
                // `step` left the returned value on a scratch push; take it.
                let value = model.stack.pop().unwrap();
                return Outcome::Returned {
                    value,
                    depth: model.stack.len(),
                };
            }
            ip += len;
        }
        Outcome::Halted {
            depth: model.stack.len(),
        }
    }

    fn push(&mut self, value: Value) -> Result<(), RuntimeErrorKind> {
        if self.stack.len() >= STACK {
            return Err(RuntimeErrorKind::StackOverflow);
        }
        self.stack.push(value);
        Ok(())
    }

    fn pop(&mut self) -> Result<Value, RuntimeErrorKind> {
        self.stack.pop().ok_or(RuntimeErrorKind::StackUnderflow)
    }

    fn step(&mut self, op: Op) -> Result<(), RuntimeErrorKind> {
        match op {
            Op::PushFalse => self.push(Value::Bool(false)),
            Op::PushTrue => self.push(Value::Bool(true)),
            Op::PushU8(v) => self.push(Value::U8(v)),
            Op::PushU16(v) => self.push(Value::U16(v)),
            Op::PushU32(v) => self.push(Value::U32(v)),
            Op::PushI16(v) => self.push(Value::I16(v)),
            Op::PushBytes { offset, len } => {
                let start = offset as usize;
                let end = start + len as usize;
                let bytes = self
                    .pool
                    .get(start..end)
                    .ok_or(RuntimeErrorKind::InvalidBytecode)?;
                let buffer = ByteBuffer::from_slice(bytes)
                    .map_err(|_| RuntimeErrorKind::ByteBufferTooLarge)?;
                self.push(Value::Bytes(buffer))
            }
            Op::Dup => {
                let top = *self.stack.last().ok_or(RuntimeErrorKind::StackUnderflow)?;
                self.push(top)
            }
            Op::Over => {
                if self.stack.len() < 2 {
                    return Err(RuntimeErrorKind::StackUnderflow);
                }
                let second = self.stack[self.stack.len() - 2];
                self.push(second)
            }
            Op::Swap => {
                let n = self.stack.len();
                if n < 2 {
                    return Err(RuntimeErrorKind::StackUnderflow);
                }
                self.stack.swap(n - 1, n - 2);
                Ok(())
            }
            Op::Drop => self.pop().map(|_| ()),
            Op::LocalGet(index) => {
                let value = *self
                    .locals
                    .get(index as usize)
                    .ok_or(RuntimeErrorKind::InvalidBytecode)?;
                self.push(value)
            }
            Op::LocalSet(index) => {
                let value = self.pop()?;
                let local = self
                    .locals
                    .get_mut(index as usize)
                    .ok_or(RuntimeErrorKind::InvalidBytecode)?;
                *local = value;
                Ok(())
            }
            Op::ReturnTop => {
                let value = self.pop()?;
                self.stack.push(value); // taken by `run`
                Ok(())
            }
            // Only ever part of `PAUSE`, whose three jumps together do
            // nothing but pass six bytes.
            Op::JumpS8(_) => Ok(()),
            other => panic!("the model does not cover {other:?}"),
        }
    }
}

/// One random instruction from the stack and local set. Local indexes go one
/// past the last local and constant ranges can run past the pool's end, so
/// the error paths are drawn as well as the happy ones.
fn random_op(rng: &mut Rng, pool_len: usize) -> Op {
    match rng.below(14) {
        0 => Op::PushFalse,
        1 => Op::PushTrue,
        2 => Op::PushU8(rng.below(256) as u8),
        3 => Op::PushU16(rng.below(65_536) as u16),
        4 => Op::PushU32(rng.below(u64::MAX) as u32),
        5 => Op::PushI16(rng.below(65_536) as u16 as i16),
        6 | 7 => Op::PushBytes {
            offset: rng.below(pool_len as u64 + 1) as u16,
            len: rng.below(24) as u8,
        },
        8 => Op::Dup,
        9 => Op::Over,
        10 => Op::Swap,
        11 => Op::Drop,
        12 => Op::LocalGet(rng.below(LOCALS as u64 + 1) as u8),
        _ => Op::LocalSet(rng.below(LOCALS as u64 + 1) as u8),
    }
}

/// Run `code` to its end in slices of random size, as a background run is.
/// `returns` says whether the program ends in `RETURN_TOP`: such a program
/// can only halt without an error by executing it. `pauses` counts the
/// slices that stopped for their budget.
fn run_in_slices(
    vm: &mut Vm,
    module: &Module<'_>,
    returns: bool,
    rng: &mut Rng,
    pauses: &mut usize,
) -> Outcome {
    let mut cursor = RunCursor::new();
    // Kept, so a halt leaves the stack as the program did and its depth can
    // be compared with the model; the case then releases it itself, as a
    // host's RESET_VM would, so the next case starts on an empty stack.
    let keep = RunEnd {
        background: true,
        keep: true,
    };
    let outcome = loop {
        let budget = 1 + rng.below(6) as u32;
        let admitted = vm.hal().capabilities();
        match vm.run_admitted_module_slice(module, admitted, &mut cursor, budget, keep) {
            Ok(report) => match report.status {
                RunStatus::BudgetExceeded => {
                    *pauses += 1;
                    continue;
                }
                RunStatus::Halted if !returns => {
                    break Outcome::Halted {
                        depth: report.stack_depth as usize,
                    }
                }
                RunStatus::Halted => {
                    break Outcome::Returned {
                        value: report.return_value,
                        depth: report.stack_depth as usize,
                    }
                }
                RunStatus::Faulted => panic!("a stack program cannot fault the board"),
            },
            Err(error) => {
                break Outcome::Failed {
                    kind: error.kind,
                    ip: error.ip,
                }
            }
        }
    };
    vm.release_all()
        .expect("the quiet board releases everything");
    outcome
}

#[test]
fn random_stack_and_local_programs_match_the_value_stack_model() {
    const SEED: u64 = 0x5107_5107_0000_0001;
    let mut rng = Rng(SEED);
    // Distinct byte values, so a buffer that came from the wrong slot or the
    // wrong offset would compare unequal.
    let pool: Vec<u8> = (0..48u8)
        .map(|b| b.wrapping_mul(37).wrapping_add(11))
        .collect();
    let mut vm: Vm = Runtime::new(QuietHal::default());
    let mut outcomes = [0usize; 3];
    let mut pauses = 0usize;
    for case in 0..20_000 {
        let mut ops: Vec<Op> = Vec::new();
        for _ in 0..rng.below(24) {
            ops.push(random_op(&mut rng, pool.len()));
            if rng.below(4) == 0 {
                ops.extend(PAUSE);
            }
        }
        let returns = rng.below(3) != 0;
        if returns {
            ops.push(Op::ReturnTop);
        }
        let code = assemble(&ops);
        let module = Module {
            flags: 0,
            max_stack: STACK as u8,
            code: &code,
            const_pool: &pool,
        };
        let expected = Model::run(&pool, &ops);
        let actual = run_in_slices(&mut vm, &module, returns, &mut rng, &mut pauses);
        assert_eq!(actual, expected, "seed {SEED:#x} case {case}: {ops:?}");
        outcomes[match expected {
            Outcome::Returned { .. } => 0,
            Outcome::Halted { .. } => 1,
            Outcome::Failed { .. } => 2,
        }] += 1;
        // A failed run leaves the VM needing a reset, as on a device.
        vm.release_all().unwrap();
    }
    // The generator must reach every ending, or the comparison is hollow.
    assert!(
        outcomes.iter().all(|&n| n > 1_500),
        "endings drawn too unevenly: {outcomes:?}"
    );
    // And the runs really were cut into slices: without pauses this test
    // would say nothing about state surviving between them.
    assert!(pauses > 10_000, "only {pauses} slices paused");
    eprintln!("endings (returned, halted, failed): {outcomes:?}, pauses: {pauses}");
}

#[test]
fn bytes_survive_every_stack_and_local_move() {
    // One program that walks a buffer through every move that copies or
    // relocates a slot, then returns it: the exact bytes must come back.
    let pool = b"board-vm";
    let ops = [
        Op::PushU8(7),
        Op::PushBytes { offset: 0, len: 8 },
        Op::Swap, // bytes below the u8
        Op::Over, // copy of the bytes on top
        Op::LocalSet(3),
        Op::Drop, // the u8
        Op::Dup,
        Op::LocalSet(5),
        Op::Drop,
        Op::PushTrue,
        Op::LocalGet(3),
        Op::LocalGet(5),
        Op::Swap,
        Op::Drop,
        Op::ReturnTop,
    ];
    let code = assemble(&ops);
    let module = Module {
        flags: 0,
        max_stack: STACK as u8,
        code: &code,
        const_pool: pool,
    };
    let mut vm: Vm = Runtime::new(QuietHal::default());
    // Kept, so the halt leaves the stack for the depth check below.
    let report = vm
        .run_module_slice(
            &module,
            &mut RunCursor::new(),
            100,
            RunEnd {
                background: false,
                keep: true,
            },
        )
        .unwrap();
    assert_eq!(
        report.return_value,
        Value::Bytes(ByteBuffer::from_slice(pool).unwrap())
    );
    assert_eq!(report.stack_depth, 1, "the bool remains");
    assert_eq!(
        Model::run(pool, &ops),
        Outcome::Returned {
            value: report.return_value,
            depth: 1,
        }
    );
}

#[test]
fn a_fresh_run_does_not_see_the_previous_runs_bytes_in_a_local() {
    let pool = b"secret";
    let mut vm: Vm = Runtime::new(QuietHal::default());
    let store = assemble(&[Op::PushBytes { offset: 0, len: 6 }, Op::LocalSet(0)]);
    let store = Module {
        flags: 0,
        max_stack: STACK as u8,
        code: &store,
        const_pool: pool,
    };
    vm.run_module(&store, 10).unwrap();
    let read = assemble(&[Op::LocalGet(0), Op::ReturnTop]);
    let read = Module {
        flags: 0,
        max_stack: STACK as u8,
        code: &read,
        const_pool: &[],
    };
    let report = vm.run_module(&read, 10).unwrap();
    assert_eq!(report.return_value, Value::Unit);
}

/// A handle copied into a local must stop working once it is closed, even
/// after its slot's 8-bit generation has wrapped all the way round to the
/// same value and the slot is open again.
///
/// The program keeps a copy of a GPIO handle in local 1, closes it, then
/// opens and closes the same slot 254 more times, and opens it once more
/// (the 256th open, whose generation equals the first). Writing through the
/// stale copy must fail. Before locals were tombstoned on close, it reached
/// the new, unrelated open pin.
#[test]
fn a_closed_handle_kept_in_a_local_stays_dead_after_its_generation_wraps() {
    let open = [Op::PushU16(2), Op::PushU8(1), Op::CallU16(CAP_GPIO_OPEN)];
    let mut ops = Vec::new();
    ops.extend(open);
    ops.extend([Op::Dup, Op::LocalSet(1), Op::CallU16(CAP_GPIO_CLOSE)]);
    ops.extend([Op::PushU32(254), Op::LocalSet(2)]);
    let top = assemble(&ops).len();
    ops.extend(open);
    ops.push(Op::CallU16(CAP_GPIO_CLOSE));
    ops.extend([
        Op::LocalGet(2),
        Op::PushU8(1),
        Op::SubU32,
        Op::LocalSet(2),
        Op::LocalGet(2),
        Op::NezU32,
    ]);
    let here = assemble(&ops).len() + 2; // after the jump itself
    ops.push(Op::JumpIfTrueS8((top as isize - here as isize) as i8));
    ops.extend(open);
    ops.push(Op::LocalSet(3)); // the live handle, same slot and generation
    ops.extend([
        Op::LocalGet(1),
        Op::PushTrue,
        Op::CallU16(board_vm_ir::CAP_GPIO_WRITE),
    ]);
    let code = assemble(&ops);
    let mut vm: Vm = Runtime::new(QuietHal::default());
    let error = vm.run_code(&code, 100_000).unwrap_err();
    assert_eq!(error.kind, RuntimeErrorKind::HandleNotFound);
    assert_eq!(vm.hal().writes, 0, "the stale handle reached the board");
}
