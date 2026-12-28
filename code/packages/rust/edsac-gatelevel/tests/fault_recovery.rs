//! Deterministic faults at the public machine boundary. Each fault checks the
//! full frame as well as the typed error, then the fixture continues execution.

use std::fmt::Debug;

use edsac_gatelevel::EdsacGateLevel;
use edsac_simulator::{
    encode_order, EdsacError, EdsacSimulator, EdsacState, ExecutionResult, Length, Opcode,
    MEMORY_CELLS,
};

const FIRST_INPUT: u8 = 0x15;
const SECOND_INPUT: u8 = 0x07;
const FIRST_OUTPUT: u8 = 0x1b;
const SECOND_OUTPUT: u8 = 0x0e;
const INVALID_TAPE: [u8; 2] = [0x05, 0x20];
const ORDER_COUNT: usize = 6;

struct Machines {
    functional: EdsacSimulator,
    gate: EdsacGateLevel,
}

impl Machines {
    fn new(tape: &[u8]) -> Self {
        let program = [
            (Opcode::I, 100),
            (Opcode::O, 101),
            (Opcode::I, 102),
            (Opcode::O, 103),
            (Opcode::F, 104),
            (Opcode::Z, 0),
        ]
        .map(|(opcode, address)| encode_order(opcode, address, Length::Short));

        let mut functional = EdsacSimulator::new();
        let mut gate = EdsacGateLevel::new();
        functional.load_words(&program, 0).unwrap();
        gate.load_words(&program, 0).unwrap();
        functional.set_input(tape).unwrap();
        gate.set_input(tape).unwrap();
        for (address, code) in [(101, FIRST_OUTPUT), (103, SECOND_OUTPUT)] {
            let word = u32::from(code) << 12;
            functional.write_memory(address, word).unwrap();
            gate.write_memory(address, word).unwrap();
        }

        Self { functional, gate }
    }

    #[track_caller]
    fn state(&self) -> EdsacState {
        let state = self.functional.state();
        assert_eq!(self.gate.state(), state);
        state
    }

    #[track_caller]
    fn expect_atomic_error<T: Debug + PartialEq>(
        &mut self,
        fault: &str,
        error: EdsacError,
        functional: impl FnOnce(&mut EdsacSimulator) -> Result<T, EdsacError>,
        gate: impl FnOnce(&mut EdsacGateLevel) -> Result<T, EdsacError>,
    ) {
        let before = self.state();
        let pc = before.scr;
        assert_eq!(
            functional(&mut self.functional),
            Err(error.clone()),
            "{fault} at {pc}: functional error"
        );
        assert_eq!(
            gate(&mut self.gate),
            Err(error),
            "{fault} at {pc}: gate error"
        );
        assert_eq!(
            self.functional.state(),
            before,
            "{fault} at {pc}: functional state after fault"
        );
        assert_eq!(
            self.gate.state(),
            before,
            "{fault} at {pc}: gate state after fault"
        );
    }

    #[track_caller]
    fn step(&mut self, pc: usize, io_code: Option<u8>) {
        let trace = self.functional.step().unwrap();
        assert_eq!(self.gate.step().unwrap(), trace);
        assert_eq!(trace.pc_before, pc);
        assert_eq!(trace.io_code, io_code);
        self.state();
    }

    #[track_caller]
    fn run(&mut self, steps: usize) -> ExecutionResult {
        let result = self.functional.run(steps).unwrap();
        assert_eq!(self.gate.run(steps).unwrap(), result);
        assert_eq!(self.state(), result.final_state);
        assert!(result.halted);
        result
    }
}

#[test]
fn malformed_replacements_are_atomic_at_every_order_in_the_fixture() {
    let mut machines = Machines::new(&[FIRST_INPUT, SECOND_INPUT]);
    // One complete word precedes the incomplete tail. A parser that commits
    // complete words before rejecting the tail will leave a different store.
    let truncated_image = [1, 0, 0, 0, 0, 0, 0];
    let expected_tape_events = [
        Some(FIRST_INPUT),
        Some(FIRST_OUTPUT),
        Some(SECOND_INPUT),
        Some(SECOND_OUTPUT),
        Some(SECOND_OUTPUT),
        None,
    ];

    for (pc, io_code) in expected_tape_events.into_iter().enumerate() {
        let mut invalid_snapshot = machines.state();
        let length = invalid_snapshot.input.len();
        invalid_snapshot.input_cursor = length + 1;
        invalid_snapshot.memory[106] = 0x12345;
        invalid_snapshot.output.push(SECOND_OUTPUT);

        machines.expect_atomic_error(
            "truncated image",
            EdsacError::InvalidTransportLength {
                bytes: truncated_image.len(),
            },
            |machine| machine.load(&truncated_image, 0),
            |machine| machine.load(&truncated_image, 0),
        );
        machines.expect_atomic_error(
            "invalid replacement tape",
            EdsacError::InvalidInputCode {
                index: 1,
                code: 0x20,
            },
            |machine| machine.set_input(&INVALID_TAPE),
            |machine| machine.set_input(&INVALID_TAPE),
        );
        machines.expect_atomic_error(
            "invalid snapshot cursor",
            EdsacError::InvalidInputCursor {
                cursor: length + 1,
                length,
            },
            |machine| machine.restore(&invalid_snapshot),
            |machine| machine.restore(&invalid_snapshot),
        );
        machines.step(pc, io_code);
    }

    let final_state = machines.state();
    assert!(final_state.halted);
    assert_eq!(final_state.input_cursor, 2);
    assert_eq!(final_state.memory[100], u32::from(FIRST_INPUT));
    assert_eq!(final_state.memory[102], u32::from(SECOND_INPUT));
    assert_eq!(final_state.memory[104], u32::from(SECOND_OUTPUT) << 12);
    assert_eq!(final_state.output, [FIRST_OUTPUT, SECOND_OUTPUT]);
}

#[test]
fn exhausted_run_budget_rolls_back_speculative_tape_and_output() {
    let mut machines = Machines::new(&[FIRST_INPUT, SECOND_INPUT]);

    // Two successful orders would consume one input and emit one output. The
    // clean replay below checks what those same instructions actually do.
    machines.expect_atomic_error(
        "run budget after input and output",
        EdsacError::MaxStepsExceeded { max_steps: 2 },
        |machine| machine.run(2),
        |machine| machine.run(2),
    );
    let replay = machines.run(ORDER_COUNT);
    assert_eq!(replay.traces.len(), ORDER_COUNT);
    assert_eq!(replay.traces[0].io_code, Some(FIRST_INPUT));
    assert_eq!(replay.traces[1].io_code, Some(FIRST_OUTPUT));
    assert_eq!(replay.final_state.input_cursor, 2);
    assert_eq!(replay.final_state.output, [FIRST_OUTPUT, SECOND_OUTPUT]);
}

#[test]
fn replacement_after_tape_exhaustion_preserves_committed_output() {
    let mut machines = Machines::new(&[FIRST_INPUT]);
    machines.step(0, Some(FIRST_INPUT));
    machines.step(1, Some(FIRST_OUTPUT));

    machines.expect_atomic_error(
        "empty tape at second read",
        EdsacError::InputExhausted,
        EdsacSimulator::step,
        EdsacGateLevel::step,
    );
    machines.expect_atomic_error(
        "malformed replacement at second read",
        EdsacError::InvalidInputCode {
            index: 1,
            code: 0x20,
        },
        |machine| machine.set_input(&INVALID_TAPE),
        |machine| machine.set_input(&INVALID_TAPE),
    );
    assert_eq!(machines.state().output, [FIRST_OUTPUT]);

    machines.functional.set_input(&[SECOND_INPUT]).unwrap();
    machines.gate.set_input(&[SECOND_INPUT]).unwrap();
    let recovered = machines.run(ORDER_COUNT - 2);
    assert_eq!(recovered.traces.len(), ORDER_COUNT - 2);
    assert_eq!(recovered.traces[0].pc_before, 2);
    assert_eq!(recovered.traces[0].io_code, Some(SECOND_INPUT));
    assert_eq!(recovered.final_state.input_cursor, 1);
    assert_eq!(recovered.final_state.output, [FIRST_OUTPUT, SECOND_OUTPUT]);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ScheduledFault {
    InvalidSnapshotCursor,
    RunBudgetAfterOneOrder,
}

fn generated_fault_order(seed: u32) -> [ScheduledFault; 2] {
    // One fixed LCG draw chooses order; the seed and resulting pair are logged
    // in each assertion, so a failure can be replayed without ambient entropy.
    let draw = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    if draw & 1 == 0 {
        [
            ScheduledFault::InvalidSnapshotCursor,
            ScheduledFault::RunBudgetAfterOneOrder,
        ]
    } else {
        [
            ScheduledFault::RunBudgetAfterOneOrder,
            ScheduledFault::InvalidSnapshotCursor,
        ]
    }
}

fn independent_recovered_state() -> EdsacState {
    // These raw orders are the literal five-bit EDSAC codes plus ten-bit
    // addresses. The expected frame does not call the instruction encoder or
    // either simulator to derive its memory or I/O values.
    let raw_order = |code: u32, address: u32| (code << 12) | (address << 1);
    let mut memory = Box::new([0; MEMORY_CELLS]);
    for (index, (code, address)) in [
        (8, 100),  // I 100
        (9, 101),  // O 101
        (8, 102),  // I 102
        (9, 103),  // O 103
        (17, 104), // F 104
        (13, 0),   // Z 0
    ]
    .into_iter()
    .enumerate()
    {
        memory[index] = raw_order(code, address);
    }
    memory[100] = u32::from(FIRST_INPUT);
    memory[101] = u32::from(FIRST_OUTPUT) << 12;
    memory[102] = u32::from(SECOND_INPUT);
    memory[103] = u32::from(SECOND_OUTPUT) << 12;
    memory[104] = u32::from(SECOND_OUTPUT) << 12;

    EdsacState {
        memory,
        scr: 6,
        order_tank: 0xd000,
        accumulator: [0; 5],
        multiplier: [0; 3],
        // Z 0 leaves the short operand from raw I 100 (0x80c8) in the tank.
        multiplicand: [0x2032, 0, 0],
        multiplicand_length: Length::Short,
        input: vec![FIRST_INPUT, SECOND_INPUT],
        input_cursor: 2,
        output: vec![FIRST_OUTPUT, SECOND_OUTPUT],
        last_output: SECOND_OUTPUT,
        halted: true,
        loaded_origin: 0,
        loaded_words: ORDER_COUNT,
    }
}

#[test]
fn seeded_fault_orders_restore_a_complete_checkpoint_and_replay() {
    const REPLAY: &str = "cargo test --locked -p edsac-gatelevel --test fault_recovery seeded_fault_orders_restore_a_complete_checkpoint_and_replay -- --exact";
    const SEEDS: [u32; 2] = [0xed5a_0000, 0xed5a_0001];
    assert_ne!(
        generated_fault_order(SEEDS[0]),
        generated_fault_order(SEEDS[1]),
        "the replay corpus must exercise both fault orders"
    );

    for seed in SEEDS {
        let schedule = generated_fault_order(seed);
        let mut machines = Machines::new(&[FIRST_INPUT, SECOND_INPUT]);
        machines.step(0, Some(FIRST_INPUT));
        machines.step(1, Some(FIRST_OUTPUT));
        let checkpoint = machines.state();
        assert_eq!(checkpoint.scr, 2, "seed={seed:#010x} replay={REPLAY}");
        assert_eq!(
            checkpoint.input_cursor, 1,
            "seed={seed:#010x} replay={REPLAY}"
        );
        assert_eq!(
            checkpoint.output,
            [FIRST_OUTPUT],
            "seed={seed:#010x} replay={REPLAY}"
        );

        let checkpoint_summary = format!(
            "scr={} input={:?} input_cursor={} output={:?} memory[0..6]={:?} image=I100/O101/I102/O103/F104/Z0",
            checkpoint.scr,
            checkpoint.input,
            checkpoint.input_cursor,
            checkpoint.output,
            &checkpoint.memory[..6]
        );
        for action in schedule {
            let context = format!(
                "seed={seed:#010x} order={schedule:?} action={action:?} checkpoint=({checkpoint_summary}) replay={REPLAY}"
            );
            match action {
                ScheduledFault::InvalidSnapshotCursor => {
                    let mut malformed = checkpoint.clone();
                    malformed.input_cursor = malformed.input.len() + 1;
                    machines.expect_atomic_error(
                        &context,
                        EdsacError::InvalidInputCursor {
                            cursor: 3,
                            length: 2,
                        },
                        |machine| machine.restore(&malformed),
                        |machine| machine.restore(&malformed),
                    );
                }
                ScheduledFault::RunBudgetAfterOneOrder => machines.expect_atomic_error(
                    &context,
                    EdsacError::MaxStepsExceeded { max_steps: 1 },
                    |machine| machine.run(1),
                    |machine| machine.run(1),
                ),
            }
        }

        // Advance beyond the checkpoint through another read and output. A
        // restore that silently does nothing must fail the exact-frame check
        // below before replay can hide the stale state.
        machines.step(2, Some(SECOND_INPUT));
        machines.step(3, Some(SECOND_OUTPUT));
        let diverged = machines.state();
        assert_ne!(
            diverged, checkpoint,
            "seed={seed:#010x} did not leave the checkpoint"
        );
        assert_eq!(
            diverged.input_cursor, 2,
            "seed={seed:#010x} read did not advance"
        );
        assert_eq!(
            diverged.output,
            [FIRST_OUTPUT, SECOND_OUTPUT],
            "seed={seed:#010x} output did not diverge"
        );

        machines.functional.restore(&checkpoint).unwrap();
        machines.gate.restore(&checkpoint).unwrap();
        assert_eq!(
            machines.state(),
            checkpoint,
            "seed={seed:#010x} restore failed to roll back changed state; order={schedule:?} replay={REPLAY}"
        );
        let replay = machines.run(ORDER_COUNT - 2);
        assert_eq!(
            replay.traces.len(),
            ORDER_COUNT - 2,
            "seed={seed:#010x} incomplete replay; order={schedule:?} replay={REPLAY}"
        );
        assert_eq!(
            replay.final_state,
            independent_recovered_state(),
            "seed={seed:#010x} end-state divergence; order={schedule:?} replay={REPLAY}"
        );
    }
}

#[test]
#[should_panic(expected = "synthetic output leak at 1: gate state after fault")]
fn fault_checker_rejects_the_expected_error_with_changed_output() {
    let mut machines = Machines::new(&[FIRST_INPUT]);
    machines.step(0, Some(FIRST_INPUT));
    let error = EdsacError::InvalidInputCode {
        index: 1,
        code: 0x20,
    };

    machines.expect_atomic_error(
        "synthetic output leak",
        error.clone(),
        |machine| machine.set_input(&INVALID_TAPE),
        |machine| {
            // Change only output. The expected error and all other fields
            // remain intact, so checking only a subset of state cannot pass.
            let mut leaked = machine.state();
            leaked.output.push(FIRST_OUTPUT);
            machine.restore(&leaked).unwrap();
            Err(error)
        },
    );
}
