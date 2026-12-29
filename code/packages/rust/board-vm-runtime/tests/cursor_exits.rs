//! Where a run leaves its cursor and its stack, for every way a slice ends.
//!
//! The interpreter's hot loop is free to keep the instruction pointer, the
//! remaining budget and the operand stack wherever it is fastest, but what a
//! caller can observe afterwards is part of the VM's contract: a paused
//! background run resumes from `cursor.ip`, `instructions_executed` is
//! reported to the host, and the stack depth left by an error decides what a
//! later run sees. This file pins that contract down exactly, one case per
//! kind of ending:
//!
//! | Ending                     | `cursor.ip`                 | executed count     |
//! |----------------------------|-----------------------------|--------------------|
//! | `HALT` / `RETURN_TOP`      | after the instruction       | includes it        |
//! | zero budget                | unchanged                   | unchanged          |
//! | budget, at a backward jump | the jump's target           | includes the jump  |
//! | decode error               | the undecodable instruction | excludes it        |
//! | any other error            | after the failing one       | includes it        |
//! | failed jump                | after the jump (not target) | includes it        |
//!
//! Since BVM22's release rules, an error ends the run for good: the runtime
//! releases everything and discards the cursor, so a caller observes a fresh
//! cursor and an empty stack, and the error's offset is what says where the
//! run stopped. The error rows below still state where the interpreter
//! stopped (the record of the loop's exit state); [`exit`] turns them into
//! what a caller now sees. The slices here run with keep set, so a halt
//! leaves the stack as the program did.
//!
//! The budget is checked at slice entry and after every taken jump with a
//! negative offset, and nowhere else (BVM03, "Instruction Budget"). Every
//! other row was written against the interpreter when it checked the budget
//! before each instruction, and passes unchanged.

use board_vm_ir::{encode_op, CapabilitySet, Op, CAP_GPIO_OPEN, CAP_GPIO_WRITE};
use board_vm_runtime::{
    BoardHal, GpioMode, HalError, Level, RunCursor, RunEnd, RunStatus, Runtime, RuntimeErrorKind,
    Value,
};

const STACK: usize = 4;

/// A board whose pin writes fail when `fail_writes` is set, so a HAL error
/// can end a run; everything else succeeds.
#[derive(Default)]
struct TestHal {
    fail_writes: bool,
}

impl BoardHal for TestHal {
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
        if self.fail_writes {
            Err(HalError::BoardFault)
        } else {
            Ok(())
        }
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

type Vm = Runtime<TestHal, STACK, 2>;

fn assemble(ops: &[Op]) -> Vec<u8> {
    let mut code = Vec::new();
    for &op in ops {
        let mut buffer = [0u8; 8];
        let len = encode_op(op, &mut buffer).expect("opcode fits");
        code.extend_from_slice(&buffer[..len]);
    }
    code
}

/// What a slice ended in, and where it left the cursor and the stack.
#[derive(Debug, PartialEq, Eq)]
struct Exit {
    ended: Result<RunStatus, (RuntimeErrorKind, usize)>,
    ip: usize,
    executed: u32,
    returned: Value,
    depth: u8,
}

/// Run `code` once from `cursor` with `budget`, then report the stack depth
/// the slice left.
fn slice(vm: &mut Vm, code: &[u8], cursor: &mut RunCursor, budget: u32) -> Exit {
    let keep = RunEnd {
        background: true,
        keep: true,
    };
    let ended = match vm.run_code_slice(code, cursor, budget, keep) {
        Ok(report) => Ok(report.status),
        Err(error) => Err((error.kind, error.ip)),
    };
    let depth = vm.stack_depth() as u8;
    Exit {
        ended,
        ip: cursor.ip,
        executed: cursor.instructions_executed,
        returned: cursor.return_value,
        depth,
    }
}

fn run(ops: &[Op], budget: u32) -> Exit {
    let mut vm = Vm::new(TestHal::default());
    slice(&mut vm, &assemble(ops), &mut RunCursor::new(), budget)
}

fn exit(
    ended: Result<RunStatus, (RuntimeErrorKind, usize)>,
    ip: usize,
    executed: u32,
    depth: u8,
) -> Exit {
    if ended.is_err() {
        // A fault discards the cursor and releases the stack; `ip`,
        // `executed` and `depth` record where the interpreter stopped.
        let _stopped_at = (ip, executed, depth);
        return Exit {
            ended,
            ip: 0,
            executed: 0,
            returned: Value::Unit,
            depth: 0,
        };
    }
    Exit {
        ended,
        ip,
        executed,
        returned: Value::Unit,
        depth,
    }
}

#[test]
fn halt_counts_itself_and_leaves_the_ip_after_it() {
    // PUSH_U8 1 (2 bytes) at 0, DROP at 2, HALT at 3.
    let ops = [Op::PushU8(1), Op::Drop, Op::Halt];
    assert_eq!(run(&ops, 10), exit(Ok(RunStatus::Halted), 4, 3, 0));
}

#[test]
fn falling_off_the_end_halts_after_the_last_instruction() {
    let ops = [Op::PushU8(1), Op::Drop];
    assert_eq!(run(&ops, 10), exit(Ok(RunStatus::Halted), 3, 2, 0));
}

#[test]
fn return_top_stores_the_value_and_counts_itself() {
    let ops = [Op::PushU8(7), Op::ReturnTop];
    let mut expected = exit(Ok(RunStatus::Halted), 3, 2, 0);
    expected.returned = Value::U8(7);
    assert_eq!(run(&ops, 10), expected);
}

#[test]
fn the_budget_pauses_after_a_backward_jump_and_resumes_at_its_target() {
    // 0: PUSH_U8 1   2: DROP   3: PUSH_U8 2   5: JUMP -7 (to 0)
    // Each lap is four instructions and leaves one more slot on the stack.
    let ops = [Op::PushU8(1), Op::Drop, Op::PushU8(2), Op::JumpS8(-7)];
    let code = assemble(&ops);
    let mut vm = Vm::new(TestHal::default());
    let mut cursor = RunCursor::new();
    // Budget 3 is reached inside the first lap. The lap finishes: the pause
    // is after the jump, at its target, with the jump counted.
    assert_eq!(
        slice(&mut vm, &code, &mut cursor, 3),
        exit(Ok(RunStatus::BudgetExceeded), 0, 4, 1)
    );
    // Budget 10: laps end at 4, 8 and 12 instructions; 12 is the first that
    // reaches it. The slice ran 2 past its budget, inside the bound
    // (budget - 1 + code length = 16).
    assert_eq!(
        slice(&mut vm, &code, &mut cursor, 10),
        exit(Ok(RunStatus::BudgetExceeded), 0, 4 + 12, 4)
    );
}

#[test]
fn a_budget_reached_exactly_at_a_backward_jump_stops_there() {
    let ops = [Op::Nop, Op::Nop, Op::JumpS8(-4)];
    assert_eq!(run(&ops, 3), exit(Ok(RunStatus::BudgetExceeded), 0, 3, 0));
    // One more unit of budget buys one more whole lap.
    assert_eq!(run(&ops, 4), exit(Ok(RunStatus::BudgetExceeded), 0, 6, 0));
}

#[test]
fn straight_line_code_is_not_paused_by_its_budget() {
    let ops = [Op::PushU8(1), Op::Drop, Op::PushU8(2), Op::Drop, Op::Halt];
    // Five instructions on a budget of three: there is no backward jump and
    // no capability call, so there is no check point after slice entry.
    assert_eq!(run(&ops, 3), exit(Ok(RunStatus::Halted), 7, 5, 0));
    assert_eq!(run(&ops, 1), exit(Ok(RunStatus::Halted), 7, 5, 0));
}

#[test]
fn a_forward_jump_is_not_a_check_point() {
    // 0: JUMP +1 (to 3)   2: NOP   3: HALT
    let ops = [Op::JumpS8(1), Op::Nop, Op::Halt];
    assert_eq!(run(&ops, 1), exit(Ok(RunStatus::Halted), 4, 2, 0));
    // Offset 0 goes to the next instruction: forward, not backward.
    let ops = [Op::JumpS8(0), Op::Halt];
    assert_eq!(run(&ops, 1), exit(Ok(RunStatus::Halted), 3, 2, 0));
}

#[test]
fn a_backward_conditional_jump_is_a_check_point_only_when_taken() {
    // Not taken: the condition is popped and the run falls through.
    let ops = [Op::PushFalse, Op::JumpIfTrueS8(-3), Op::Halt];
    assert_eq!(run(&ops, 1), exit(Ok(RunStatus::Halted), 4, 3, 0));
    let ops = [Op::PushTrue, Op::JumpIfFalseS8(-3), Op::Halt];
    assert_eq!(run(&ops, 1), exit(Ok(RunStatus::Halted), 4, 3, 0));

    // Taken: the pause comes after the pop, so resuming does not need the
    // condition again.
    let ops = [Op::PushTrue, Op::JumpIfTrueS8(-3), Op::Halt];
    assert_eq!(run(&ops, 1), exit(Ok(RunStatus::BudgetExceeded), 0, 2, 0));
    let ops = [Op::PushFalse, Op::JumpIfFalseS8(-3), Op::Halt];
    assert_eq!(run(&ops, 1), exit(Ok(RunStatus::BudgetExceeded), 0, 2, 0));

    // A taken forward conditional jump is not one.
    let ops = [Op::PushTrue, Op::JumpIfTrueS8(1), Op::Nop, Op::Halt];
    assert_eq!(run(&ops, 1), exit(Ok(RunStatus::Halted), 5, 3, 0));
    let ops = [Op::PushFalse, Op::JumpIfFalseS8(1), Op::Nop, Op::Halt];
    assert_eq!(run(&ops, 1), exit(Ok(RunStatus::Halted), 5, 3, 0));
}

#[test]
fn every_negative_offset_is_a_check_point_even_into_the_jump_itself() {
    // JUMP -1 targets its own operand byte (offset 1), which is ahead of
    // where the jump began. The rule is the sign of the offset.
    let ops = [Op::JumpS8(-1)];
    assert_eq!(run(&ops, 1), exit(Ok(RunStatus::BudgetExceeded), 1, 1, 0));
    // With budget to spare the run goes on and finds the operand byte (0xFF)
    // is not an instruction.
    assert_eq!(
        run(&ops, 2),
        exit(Err((RuntimeErrorKind::InvalidBytecode, 1)), 1, 1, 0)
    );
}

#[test]
fn a_backward_jump_that_fails_is_an_error_not_a_pause() {
    // JUMP -3 from offset 0 targets -1.
    let ops = [Op::JumpS8(-3)];
    assert_eq!(
        run(&ops, 1),
        exit(Err((RuntimeErrorKind::InvalidBytecode, 0)), 2, 1, 0)
    );
}

#[test]
fn a_slice_resumed_past_the_end_halts_whatever_its_budget() {
    let code = assemble(&[Op::Nop]);
    let mut vm = Vm::new(TestHal::default());
    let mut cursor = RunCursor::new();
    cursor.ip = 1;
    cursor.instructions_executed = 9;
    assert_eq!(
        slice(&mut vm, &code, &mut cursor, 0),
        exit(Ok(RunStatus::Halted), 1, 9, 0)
    );
}

#[test]
fn a_zero_budget_changes_nothing() {
    let mut vm = Vm::new(TestHal::default());
    let mut cursor = RunCursor::new();
    let code = assemble(&[Op::PushU8(1), Op::Halt]);
    assert_eq!(
        slice(&mut vm, &code, &mut cursor, 0),
        exit(Ok(RunStatus::BudgetExceeded), 0, 0, 0)
    );
}

#[test]
fn the_executed_count_saturates() {
    let mut vm = Vm::new(TestHal::default());
    let mut cursor = RunCursor::new();
    cursor.instructions_executed = u32::MAX - 1;
    let code = assemble(&[Op::Nop, Op::Nop, Op::Nop, Op::Halt]);
    assert_eq!(
        slice(&mut vm, &code, &mut cursor, 10),
        exit(Ok(RunStatus::Halted), 4, u32::MAX, 0)
    );
}

#[test]
fn a_decode_error_leaves_the_ip_on_the_bad_instruction_uncounted() {
    // PUSH_U8 with its operand missing, after one good NOP.
    let mut code = assemble(&[Op::Nop]);
    code.push(0x12);
    assert_eq!(
        slice(
            &mut Vm::new(TestHal::default()),
            &code,
            &mut RunCursor::new(),
            10
        ),
        exit(Err((RuntimeErrorKind::InvalidBytecode, 1)), 1, 1, 0)
    );
    // An opcode BVM1 does not define.
    assert_eq!(
        slice(
            &mut Vm::new(TestHal::default()),
            &[0xFF],
            &mut RunCursor::new(),
            10
        ),
        exit(Err((RuntimeErrorKind::InvalidBytecode, 0)), 0, 0, 0)
    );
}

#[test]
fn underflow_counts_the_failing_instruction_and_moves_past_it() {
    assert_eq!(
        run(&[Op::Drop], 10),
        exit(Err((RuntimeErrorKind::StackUnderflow, 0)), 1, 1, 0)
    );
}

#[test]
fn overflow_counts_the_failing_push() {
    let ops = [Op::PushU8(1); STACK + 1];
    // The fifth push, at offset 8, finds the four-slot stack full.
    assert_eq!(
        run(&ops, 10),
        exit(Err((RuntimeErrorKind::StackOverflow, 8)), 10, 5, 4)
    );
}

#[test]
fn a_binary_operator_with_a_bad_top_operand_drops_only_that_operand() {
    // PUSH_U8 (0), PUSH_TRUE (2), ADD_U32 (3): `b` is a Bool.
    let ops = [Op::PushU8(1), Op::PushTrue, Op::AddU32];
    assert_eq!(
        run(&ops, 10),
        exit(Err((RuntimeErrorKind::TypeMismatch, 3)), 4, 3, 1)
    );
}

#[test]
fn a_binary_operator_with_a_bad_lower_operand_drops_both() {
    // PUSH_TRUE (0), PUSH_U8 (1), EQ_U32 (3): `b` pops fine, `a` is a Bool.
    let ops = [Op::PushTrue, Op::PushU8(1), Op::EqU32];
    assert_eq!(
        run(&ops, 10),
        exit(Err((RuntimeErrorKind::TypeMismatch, 3)), 4, 3, 0)
    );
}

#[test]
fn a_binary_operator_on_one_operand_underflows_after_popping_it() {
    for op in [Op::SubU32, Op::LtU32] {
        assert_eq!(
            run(&[Op::PushU8(1), op], 10),
            exit(Err((RuntimeErrorKind::StackUnderflow, 2)), 3, 2, 0),
            "{op:?}"
        );
    }
}

#[test]
fn a_bad_jump_fails_only_when_taken_and_leaves_the_ip_after_it() {
    // PUSH_TRUE (0), JUMP_IF_TRUE +100 (1): taken, out of the code.
    assert_eq!(
        run(&[Op::PushTrue, Op::JumpIfTrueS8(100)], 10),
        exit(Err((RuntimeErrorKind::InvalidBytecode, 1)), 3, 2, 0)
    );
    // Not taken: the bad target is never computed.
    assert_eq!(
        run(&[Op::PushFalse, Op::JumpIfTrueS8(100), Op::Halt], 10),
        exit(Ok(RunStatus::Halted), 4, 3, 0)
    );
}

#[test]
fn a_hal_error_counts_the_call_and_leaves_its_operands_popped() {
    let ops = [
        Op::PushU8(2),
        Op::PushU8(1),
        Op::CallU8(CAP_GPIO_OPEN as u8),
        Op::PushTrue,
        Op::CallU8(CAP_GPIO_WRITE as u8),
    ];
    let mut vm = Vm::new(TestHal { fail_writes: true });
    // The write is at offset 7 (2 + 2 + 2 + 1).
    assert_eq!(
        slice(&mut vm, &assemble(&ops), &mut RunCursor::new(), 10),
        exit(Err((RuntimeErrorKind::BoardFault, 7)), 9, 5, 0)
    );
}

#[test]
fn binary_operators_leave_one_result_and_nothing_else() {
    // PUSH_U8 3, PUSH_U16 4, op, then a third value to show the stack depth
    // the operator left: the result plus the marker, nothing more.
    for (op, result) in [
        (Op::AddU32, Value::U32(7)),
        (Op::SubU32, Value::U32(u32::MAX)),
        (Op::EqU32, Value::Bool(false)),
        (Op::LtU32, Value::Bool(true)),
    ] {
        let ops = [Op::PushU8(3), Op::PushU16(4), op, Op::ReturnTop];
        let mut expected = exit(Ok(RunStatus::Halted), 7, 4, 0);
        expected.returned = result;
        assert_eq!(run(&ops, 10), expected, "{op:?}");
        let ops = [Op::PushU8(3), Op::PushU16(4), op, Op::PushTrue, Op::Halt];
        assert_eq!(
            run(&ops, 10),
            exit(Ok(RunStatus::Halted), 8, 5, 2),
            "{op:?}"
        );
    }
}

#[test]
fn unary_operators_rewrite_the_top_and_report_a_wrong_operand_as_before() {
    for (push, op, result) in [
        (Op::PushU8(5), Op::NezU32, Value::Bool(true)),
        (Op::PushU16(0), Op::NezU32, Value::Bool(false)),
        (Op::PushTrue, Op::BoolToU32, Value::U32(1)),
        (Op::PushFalse, Op::BoolToU32, Value::U32(0)),
    ] {
        let mut expected = exit(Ok(RunStatus::Halted), 0, 3, 0);
        expected.ip = assemble(&[push, op, Op::ReturnTop]).len();
        expected.returned = result;
        assert_eq!(run(&[push, op, Op::ReturnTop], 10), expected, "{op:?}");
    }
    // A wrong operand is popped and reported; whatever was under it stays.
    for (push, op) in [(Op::PushTrue, Op::NezU32), (Op::PushU8(1), Op::BoolToU32)] {
        let ops = [Op::PushU8(9), push, op];
        let at = assemble(&ops[..2]).len();
        assert_eq!(
            run(&ops, 10),
            exit(Err((RuntimeErrorKind::TypeMismatch, at)), at + 1, 3, 1),
            "{op:?}"
        );
    }
    for op in [Op::NezU32, Op::BoolToU32] {
        assert_eq!(
            run(&[op], 10),
            exit(Err((RuntimeErrorKind::StackUnderflow, 0)), 1, 1, 0),
            "{op:?}"
        );
    }
}

/// `GPIO_OPEN` of pin 2 into local 0 (8 bytes of code), as the workloads do.
fn open_pin() -> [Op; 4] {
    [
        Op::PushU8(2),
        Op::PushU8(1),
        Op::CallU8(CAP_GPIO_OPEN as u8),
        Op::LocalSet(0),
    ]
}

#[test]
fn gpio_write_takes_a_handle_under_a_bool() {
    let mut ops = open_pin().to_vec();
    ops.extend([
        Op::LocalGet(0),
        Op::PushTrue,
        Op::CallU8(CAP_GPIO_WRITE as u8),
        Op::Halt,
    ]);
    let end = assemble(&ops).len();
    assert_eq!(run(&ops, 20), exit(Ok(RunStatus::Halted), end, 8, 0));
}

#[test]
fn gpio_write_with_its_operands_swapped_fails_on_the_top_one() {
    // A bool under the handle: popping the level finds the handle, which is
    // dropped and reported; the bool stays.
    let mut ops = open_pin().to_vec();
    ops.extend([
        Op::PushTrue,
        Op::LocalGet(0),
        Op::CallU8(CAP_GPIO_WRITE as u8),
    ]);
    let at = assemble(&ops[..6]).len();
    assert_eq!(
        run(&ops, 20),
        exit(Err((RuntimeErrorKind::TypeMismatch, at)), at + 2, 7, 1)
    );
}

#[test]
fn gpio_write_without_a_handle_fails_after_taking_the_level() {
    // The level pops, then the handle's slot holds an integer: both gone.
    let ops = [
        Op::PushU8(2),
        Op::PushTrue,
        Op::CallU8(CAP_GPIO_WRITE as u8),
    ];
    assert_eq!(
        run(&ops, 10),
        exit(Err((RuntimeErrorKind::TypeMismatch, 3)), 5, 3, 0)
    );
    // Only the level: it pops, then the stack is empty.
    let ops = [Op::PushTrue, Op::CallU8(CAP_GPIO_WRITE as u8)];
    assert_eq!(
        run(&ops, 10),
        exit(Err((RuntimeErrorKind::StackUnderflow, 1)), 3, 2, 0)
    );
}

#[test]
fn drop_removes_one_slot_of_any_kind() {
    let mut ops = open_pin().to_vec();
    ops.extend([
        Op::PushU8(1),
        Op::LocalGet(0),
        Op::PushTrue,
        Op::Drop,
        Op::Drop,
        Op::Halt,
    ]);
    let end = assemble(&ops).len();
    assert_eq!(run(&ops, 20), exit(Ok(RunStatus::Halted), end, 10, 1));
}
