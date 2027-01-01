//! BVM25 verification, timed slices: the fast loop against the stack
//! interpreter's [`Runtime::run_module_timed_slice`], slice by slice.
//!
//! Both loops use one slice entry and one test after a waiting call, so under
//! the same clock they must pause at the same places, sleep in the same
//! quanta, read the clock the same number of times and fault at the same
//! offsets:
//!
//! ```text
//!   stack:  slice 1 | slice 2 (asleep) | slice 3 | ... halt
//!   fast:   slice 1 | slice 2 (asleep) | slice 3 | ... halt
//!           report, events, clock and `sleep_owed` compared after each
//! ```

use std::collections::BTreeMap;

use board_vm_asm::Assembler;
use board_vm_ir::{Op, *};
use board_vm_runtime::fast::{FastRunError, ProgramId, RanIn, Workspace};
use board_vm_runtime::{
    Dispatch, HalError, RunCursor, RunEnd, RunStatus, Runtime, RuntimeErrorKind, SliceLimits,
    DISPATCH_FORM,
};

use super::common::*;

#[derive(Debug, Clone, Copy)]
struct Timing {
    limits: SliceLimits,
    keep: bool,
    tick: u32,
    sleep_moves: bool,
    fail_at: Option<(u32, HalError)>,
    /// After this many timed slices, finish with untimed resumes.
    untimed_after: usize,
    /// After this many slices, allow no instructions.
    nothing_after: usize,
    /// The clock stands still after this many readings.
    stops_after: Option<u32>,
}

const SLICES: usize = 60;

/// What `request` translates.
const PROGRAM: ProgramId = ProgramId {
    slot: 0,
    generation: 1,
};

fn timing(instructions: u32, wall_ms: u32) -> Timing {
    Timing {
        limits: SliceLimits {
            instructions,
            wall_ms,
            poll_interval_ms: 10,
            stuck_clock_instructions: u32::MAX,
        },
        keep: false,
        tick: 7,
        sleep_moves: true,
        fail_at: None,
        untimed_after: SLICES,
        nothing_after: SLICES,
        stops_after: None,
    }
}

fn new_vm(timing: Timing) -> Vm {
    Runtime::new(FakeHal::from_model(Rec {
        tick: Some(timing.tick),
        sleep_moves: timing.sleep_moves,
        fail_at: timing.fail_at,
        stops_after: timing.stops_after,
        ..Rec::default()
    }))
}

/// The same, with the entry handle a flagged module is written to receive.
fn vm_for(flags: u8, timing: Timing) -> Vm {
    let mut vm = new_vm(timing);
    if flags & FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES != 0 {
        vm.hal_mut().fail_at = None;
        leave_a_handle(&mut vm);
        vm.hal_mut().fail_at = timing.fail_at;
    }
    vm
}

/// How often each thing the comparison is for was seen.
#[derive(Default)]
struct Seen(BTreeMap<&'static str, u32>);

impl Seen {
    fn saw(&mut self, what: &'static str) {
        *self.0.entry(what).or_default() += 1;
    }
}

/// Run `bytes` both ways under `timing`. `false` if it has no fast run.
fn compare(bytes: &[u8], timing: Timing, seen: &mut Seen) -> bool {
    let module = parse(bytes);
    let mut words = vec![0; WORDS];
    let mut board = FastBoard::new(&mut words);
    let mut workspace = Workspace::new();
    if board.translate(request(&module), &mut workspace).is_err() {
        return false;
    }
    let mut stack = vm_for(module.flags, timing);
    let mut fast = vm_for(module.flags, timing);
    let end = RunEnd {
        background: true,
        keep: timing.keep,
    };
    if fast
        .fast_refusal(
            &board.form,
            board.program,
            &module,
            timing.limits.instructions,
            end,
        )
        .is_some()
    {
        return false;
    }
    let mut cursor = RunCursor::new();
    let mut paused = false;
    for slice in 0..SLICES {
        let untimed = slice >= timing.untimed_after;
        let mut limits = timing.limits;
        if slice >= timing.nothing_after {
            limits.instructions = 0;
        }
        if untimed && cursor.sleep_owed() {
            seen.saw("an untimed resume of an owed sleep");
        }
        let (expected, got) = if untimed {
            (
                stack.run_module_slice(&module, &mut cursor, 40, end),
                board.resume(&mut fast, &module, &mut workspace, 40, end),
            )
        } else {
            let expected = stack.run_module_timed_slice(&module, &mut cursor, &limits, timing.keep);
            board.form.did_not_end = false;
            let got = fast
                .run_module_fast_timed_slice(
                    &mut board.form,
                    board.program,
                    &module,
                    &mut workspace,
                    &mut board.cursor,
                    &limits,
                    timing.keep,
                )
                .map_err(|error| match error {
                    FastRunError::Run(error) => error,
                    other => panic!("{other:?}"),
                });
            (expected, Ok(got))
        };
        let context = format!(
            "slice {slice}, {timing:?}\nmodule {bytes:02X?}\nimage {}",
            listing(board.form.image().words())
        );
        assert_eq!(got, Ok(expected), "{context}");
        assert_eq!(fast.hal().events, stack.hal().events, "{context}");
        assert_eq!(fast.hal().now.get(), stack.hal().now.get(), "{context}");
        assert_eq!(board.cursor.sleep_owed(), cursor.sleep_owed(), "{context}");
        paused = matches!(expected, Ok(r) if r.status == RunStatus::BudgetExceeded);
        match expected {
            Ok(report) if report.status == RunStatus::BudgetExceeded => {
                assert_eq!(
                    board.cursor.instructions_executed, cursor.instructions_executed,
                    "{context}"
                );
                if cursor.sleep_owed() {
                    seen.saw("a pause in an owed sleep");
                    if cursor.ip == module.code.len() {
                        seen.saw("a pause in the last sleep");
                    }
                } else {
                    seen.saw("a pause at a check point");
                }
            }
            Ok(_) => {
                seen.saw("a halt");
                break;
            }
            Err(error) => {
                if error.kind == RuntimeErrorKind::ClockStuck {
                    let in_sleep = matches!(
                        decode_next(module.code, error.ip),
                        Ok((Op::CallU8(id), _)) if u16::from(id) == CAP_TIME_SLEEP_MS
                    );
                    seen.saw(if in_sleep {
                        "a stopped clock in a sleep"
                    } else {
                        "a stopped clock in compute"
                    });
                } else {
                    seen.saw("a HAL fault");
                }
                break;
            }
        }
    }
    // While a run is paused the stack interpreter holds its live stack and
    // the fast form a frame; neither is observable by a host.
    if !paused {
        assert_eq!(fast.stack_depth(), stack.stack_depth());
        for index in 0..stack.stack_depth() {
            assert_eq!(fast.kept_value(index), stack.kept_value(index));
        }
    }
    // What releasing afterwards does.
    fast.hal_mut().events.clear();
    stack.hal_mut().events.clear();
    fast.hal_mut().fail_at = None;
    stack.hal_mut().fail_at = None;
    assert_eq!(fast.release_all(), stack.release_all());
    assert_eq!(fast.hal().events, stack.hal().events);
    assert_eq!(fast.hal().bad_tokens, []);
    true
}

/// A counted loop of `laps` around `body`.
fn laps(asm: &mut Assembler, laps: u16, body: impl Fn(&mut Assembler)) {
    asm.op(Op::PushU16(laps)).op(Op::LocalSet(5));
    let top = asm.label();
    asm.bind(top);
    body(asm);
    for op in [Op::LocalGet(5), Op::PushU8(1), Op::SubU32, Op::LocalSet(5)] {
        asm.op(op);
    }
    asm.op(Op::LocalGet(5)).op(Op::NezU32);
    asm.jump_if_true(top);
}

fn sleep(asm: &mut Assembler, ms: u16) {
    asm.op(Op::PushU16(ms)).op(call(CAP_TIME_SLEEP_MS));
}

/// Programs made of waiting calls: sleeps of every length class, a last
/// sleep, the program's own clock reads and a bridged call that waits.
fn programs() -> Vec<Vec<u8>> {
    let mut programs = Vec::new();
    for ms in [0u16, 1, 10, 11, 35, 200] {
        programs.push(module_of(0, |asm| laps(asm, 3, |asm| sleep(asm, ms))));
        // The sleep is the last instruction.
        programs.push(module_of(0, |asm| {
            laps(asm, 3, |_| {});
            sleep(asm, ms);
        }));
        programs.push(module_of(0, |asm| {
            asm.op(Op::PushU8(2))
                .op(Op::PushU8(1))
                .op(call(CAP_GPIO_OPEN));
            asm.op(Op::LocalSet(6));
            laps(asm, 4, |asm| {
                asm.op(Op::LocalGet(6))
                    .op(Op::PushTrue)
                    .op(call(CAP_GPIO_WRITE));
                asm.op(call(CAP_TIME_NOW_MS)).op(Op::Drop);
                asm.op(call(CAP_WATCHDOG_KICK));
                sleep(asm, ms);
            });
        }));
    }
    // Compute only, for the instruction count against a stopped clock, with
    // a clock read and a waiting call in the middle of a block.
    programs.push(module_of(0, |asm| laps(asm, 200, |_| {})));
    programs.push(module_of(0, |asm| {
        laps(asm, 30, |asm| {
            asm.op(Op::Nop).op(call(CAP_WATCHDOG_KICK)).op(Op::Nop);
        });
    }));
    programs.push(module_of(0, |asm| {
        laps(asm, 30, |asm| {
            asm.op(call(CAP_TIME_NOW_MS)).op(Op::Drop);
        });
    }));
    // A flagged module, which takes the entry handle and keeps it.
    programs.push(module_of(FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES, |asm| {
        asm.op(Op::LocalSet(6));
        laps(asm, 3, |asm| {
            asm.op(Op::LocalGet(6))
                .op(Op::PushTrue)
                .op(call(CAP_GPIO_WRITE));
            sleep(asm, 35);
        });
        asm.op(Op::LocalGet(6));
    }));
    // Values under the loop, kept by a halt.
    programs.push(module_of(0, |asm| {
        asm.op(Op::PushU8(9)).op(Op::PushU32(70_000));
        laps(asm, 5, |asm| sleep(asm, 35));
    }));
    programs
}

#[test]
fn timed_slices_agree_with_the_stack_interpreter() {
    let mut seen = Seen::default();
    for bytes in programs() {
        for instructions in [0u32, 1, 3, 17, 100_000] {
            for wall_ms in [0u32, 1, 30, u32::MAX] {
                for (tick, sleep_moves, stuck) in [
                    (7, true, u32::MAX),
                    (0, true, u32::MAX),
                    (7, false, u32::MAX),
                    (0, false, u32::MAX),
                    (0, false, 0),
                    (0, false, 9),
                    (0, false, 60),
                    (1, true, 9),
                ] {
                    let mut plan = timing(instructions, wall_ms);
                    plan.tick = tick;
                    plan.sleep_moves = sleep_moves;
                    plan.limits.stuck_clock_instructions = stuck;
                    assert!(compare(&bytes, plan, &mut seen), "{bytes:02X?}");
                    let mut kept = plan;
                    kept.keep = true;
                    compare(&bytes, kept, &mut seen);
                }
            }
        }
        // A poll interval of 0 is 1.
        let mut plan = timing(17, 30);
        plan.limits.poll_interval_ms = 0;
        assert!(compare(&bytes, plan, &mut seen));
        // The rest of an owed sleep, slept at once by an untimed resume.
        for after in 1..6 {
            let mut plan = timing(100_000, 1);
            plan.untimed_after = after;
            assert!(compare(&bytes, plan, &mut seen));
        }
    }
    for what in [
        "a halt",
        "a pause at a check point",
        "a pause in an owed sleep",
        "a pause in the last sleep",
        "a stopped clock in a sleep",
        "a stopped clock in compute",
        "an untimed resume of an owed sleep",
    ] {
        assert!(seen.0.contains_key(what), "never saw {what}: {:?}", seen.0);
    }
}

/// The stopped-clock test counts instructions from where the clock was last
/// seen to move, to the instruction: by a call's test, or by the program's own
/// reading. So the clock stops after each reading in turn, under limits small
/// enough that a few instructions decide the slice that faults.
#[test]
fn the_stopped_clock_test_counts_from_the_same_instruction() {
    let mut seen = Seen::default();
    let padded = |body: &dyn Fn(&mut Assembler)| {
        module_of(0, |asm| {
            laps(asm, 40, |asm| {
                for _ in 0..9 {
                    asm.op(Op::Nop);
                }
                body(asm);
                for _ in 0..5 {
                    asm.op(Op::Nop);
                }
            });
        })
    };
    let programs = [
        padded(&|asm| {
            asm.op(call(CAP_WATCHDOG_KICK));
        }),
        padded(&|asm| {
            asm.op(call(CAP_TIME_NOW_MS)).op(Op::Drop);
        }),
        padded(&|asm| sleep(asm, 1)),
    ];
    for bytes in programs {
        for stops_after in 1..8 {
            for stuck in (0..120).step_by(3) {
                for instructions in [7u32, 40, 100_000] {
                    let mut plan = timing(instructions, u32::MAX);
                    plan.stops_after = Some(stops_after);
                    plan.sleep_moves = false;
                    plan.limits.stuck_clock_instructions = stuck;
                    assert!(compare(&bytes, plan, &mut seen));
                }
            }
        }
    }
    assert!(
        seen.0.contains_key("a stopped clock in compute"),
        "{:?}",
        seen.0
    );
}

/// A slice may be allowed nothing at any pause. After a last sleep there is
/// only the `HALT` left, which needs no allowance.
#[test]
fn a_slice_of_nothing_at_every_pause() {
    let mut seen = Seen::default();
    for bytes in programs() {
        for after in 1..12 {
            for wall_ms in [1, u32::MAX] {
                let mut plan = timing(100_000, wall_ms);
                plan.nothing_after = after;
                assert!(compare(&bytes, plan, &mut seen));
            }
        }
    }
    assert!(
        seen.0.contains_key("a pause in the last sleep"),
        "{:?}",
        seen.0
    );
    assert!(seen.0.contains_key("a halt"), "{:?}", seen.0);
}

/// Every HAL error at every call, sleeps in later slices and in an untimed
/// resume among them.
#[test]
fn timed_faults_agree_with_the_stack_interpreter() {
    let mut seen = Seen::default();
    for bytes in programs() {
        for index in 0..30 {
            for (instructions, wall_ms, after) in [
                (100_000, 30, SLICES),
                (100_000, 1, 1),
                (3, u32::MAX, SLICES),
            ] {
                let mut plan = timing(instructions, wall_ms);
                plan.untimed_after = after;
                plan.fail_at = Some((index, HalError::BoardFault));
                assert!(compare(&bytes, plan, &mut seen));
            }
        }
    }
    assert!(
        seen.0.get("a HAL fault").is_some_and(|&n| n > 100),
        "{:?}",
        seen.0
    );
}

/// The entry's other answers: a limit the counter has no headroom for runs in
/// the stack interpreter, a paused run takes such a limit cut short, and a
/// timed resume of a run that is gone ends it.
#[test]
fn a_timed_entry_falls_back_cuts_and_invalidates() {
    let bytes = module_of(0, |asm| {
        asm.op(Op::PushU8(2))
            .op(Op::PushU8(1))
            .op(call(CAP_GPIO_OPEN));
        asm.op(Op::LocalSet(6));
        laps(asm, 100, |asm| sleep(asm, 1));
    });
    let module = parse(&bytes);
    let mut words = vec![0; WORDS];
    let mut board = FastBoard::new(&mut words);
    let mut workspace = Workspace::new();
    board
        .translate(request(&module), &mut workspace)
        .expect("an image");
    let mut run = |vm: &mut Vm, form: &mut _, cursor: &mut RunCursor, instructions| {
        let limits = timing(instructions, u32::MAX).limits;
        vm.run_module_fast_timed_slice(
            form,
            PROGRAM,
            &module,
            &mut workspace,
            cursor,
            &limits,
            false,
        )
    };

    let mut vm = new_vm(timing(1, 1));
    let mut cursor = RunCursor::new();
    let report = run(&mut vm, &mut board.form, &mut cursor, u32::MAX).unwrap();
    assert_eq!(report.status, RunStatus::Halted);
    let mut stack = new_vm(timing(1, 1));
    let expected = stack
        .run_module_timed_slice(
            &module,
            &mut RunCursor::new(),
            &timing(u32::MAX, u32::MAX).limits,
            false,
        )
        .unwrap();
    assert_eq!(report, expected);

    let mut vm = new_vm(timing(1, 1));
    let mut cursor = RunCursor::new();
    let paused = run(&mut vm, &mut board.form, &mut cursor, 8).unwrap();
    assert_eq!(paused.status, RunStatus::BudgetExceeded);
    let report = run(&mut vm, &mut board.form, &mut cursor, u32::MAX).unwrap();
    assert_eq!(report.status, RunStatus::Halted);

    let mut cursor = RunCursor::new();
    run(&mut vm, &mut board.form, &mut cursor, 8).unwrap();
    vm.release_all().unwrap();
    assert_eq!(
        run(&mut vm, &mut board.form, &mut cursor, 8),
        Err(FastRunError::CursorInvalidated)
    );
    assert_eq!(cursor, RunCursor::new());
}

/// A timed entry clears the record before anything can turn it away. Each way
/// of leaving early follows a run that was fast, and must not look like one.
#[test]
fn a_timed_entry_that_refuses_keeps_no_record() {
    let bytes = module_of(0, |asm| {
        asm.op(Op::PushU8(2))
            .op(Op::PushU8(1))
            .op(call(CAP_GPIO_OPEN));
        asm.op(Op::LocalSet(6));
        laps(asm, 100, |asm| {
            asm.op(Op::Nop);
        });
    });
    let module = parse(&bytes);
    let mut words = vec![0; WORDS];
    let mut board = FastBoard::new(&mut words);
    let mut workspace = Workspace::new();
    board
        .translate(request(&module), &mut workspace)
        .expect("an image");
    let mut run = |vm: &mut Vm, form: &mut _, cursor: &mut RunCursor, limits: &SliceLimits| {
        vm.run_module_fast_timed_slice(
            form,
            PROGRAM,
            &module,
            &mut workspace,
            cursor,
            limits,
            false,
        )
    };
    let short = timing(8, u32::MAX).limits;
    for exit in [
        "the pause is gone",
        "cleanup is pending",
        "the clock stopped",
    ] {
        let mut vm = new_vm(timing(1, 1));
        let mut cursor = RunCursor::new();
        let report = run(&mut vm, &mut board.form, &mut cursor, &short).unwrap();
        assert_eq!(report.status, RunStatus::BudgetExceeded, "{exit}");
        assert_eq!(vm.ran_in(), Some(RanIn::Fast), "{exit}");

        let mut limits = short;
        let expected = match exit {
            "the pause is gone" => {
                vm.release_all().unwrap();
                None
            }
            "cleanup is pending" => {
                // A release failed, and must succeed before anything new
                // starts.
                vm.hal_mut().fail_close = true;
                assert!(vm.release_all().is_err());
                cursor = RunCursor::new();
                Some(RuntimeErrorKind::CleanupPending)
            }
            _ => {
                // By the time the resume reads it.
                vm.hal_mut().stops_after = Some(0);
                limits.stuck_clock_instructions = 0;
                Some(RuntimeErrorKind::ClockStuck)
            }
        };
        let refused = run(&mut vm, &mut board.form, &mut cursor, &limits);
        let kind = refused.map_err(|error| match error {
            FastRunError::Run(error) => Some(error.kind),
            FastRunError::CursorInvalidated => None,
        });
        assert_eq!(kind, Err(expected), "{exit}");
        assert_eq!(vm.ran_in(), None, "{exit}");
    }
}

/// A build with the fast form names it: this suite only builds with the
/// feature, so the answer is written out rather than worked out.
#[test]
fn a_build_with_the_fast_form_says_so() {
    assert_eq!(DISPATCH_FORM.dispatch, Dispatch::FastPairedRetained2);
}

#[test]
fn generated_programs_agree_under_timed_slices() {
    let mut seen = Seen::default();
    let mut compared = 0;
    for seed in 0..4000 {
        let Some(bytes) = generate(seed) else {
            continue;
        };
        for (instructions, wall_ms, tick, stuck) in [
            (5, u32::MAX, 7, u32::MAX),
            (100_000, 0, 7, u32::MAX),
            (40, 30, 0, 25),
        ] {
            let mut plan = timing(instructions, wall_ms);
            plan.tick = tick;
            plan.sleep_moves = tick != 0;
            plan.limits.stuck_clock_instructions = stuck;
            compared += u32::from(compare(&bytes, plan, &mut seen));
        }
    }
    assert!(compared > 2_000, "{compared}");
}
