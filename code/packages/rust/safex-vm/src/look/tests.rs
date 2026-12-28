//! Constructor parity for the same lowered program, including short charges.
use super::*;
use crate::ir::{Ir, LineFamily};
use crate::{
    CheckedPattern, DiagnosticId, ExecutionBackend, Limits, MatchResource, Pattern, Usage,
};

// The former constructor. Keep this independent of the new selector.
fn original(program: &Program) -> Result<Scratch, MatchError> {
    let mut scratch = Scratch::default();
    if program.looks.is_empty() {
        return Ok(scratch);
    }
    let code = program.longest_look();
    let failed = |_| MatchError::AllocationFailed;
    scratch
        .seen
        .try_reserve_exact(program.insts.len())
        .map_err(failed)?;
    scratch.seen.resize(program.insts.len(), 0);
    scratch
        .stack
        .try_reserve_exact(3 * code + 1)
        .map_err(failed)?;
    scratch.waiting.try_reserve_exact(code).map_err(failed)?;
    Ok(scratch)
}

fn prepared(s: &Scratch, program: &Program) -> bool {
    if s.generation != 0 || !s.stack.is_empty() || !s.waiting.is_empty() {
        return false;
    }
    if program.looks.is_empty() {
        return s.seen.capacity() == 0 && s.stack.capacity() == 0 && s.waiting.capacity() == 0;
    }
    let code = program.longest_look();
    s.seen.len() == program.insts.len()
        && s.seen.iter().all(|&mark| mark == 0)
        && s.stack.capacity() > 3 * code
        && s.waiting.capacity() >= code
}

fn beside(behind: Option<bool>) -> Pattern {
    let mut ir = Ir::new();
    let x = ir.literal("x");
    let body = ir.capture("body", x);
    let root = match behind {
        None => body,
        Some(back) => {
            let accent = ir.literal("é");
            let guard = ir.context(back, false, accent);
            if back {
                ir.seq(&[guard, body])
            } else {
                ir.seq(&[body, guard])
            }
        }
    };
    ir.finish(root, Extent::Search)
}

#[test]
fn only_programs_without_windows_start_with_empty_storage() {
    for behind in [None, Some(true), Some(false)] {
        let checked = CheckedPattern::compile(&beside(behind), Limits::default()).unwrap();
        let program = checked.program();
        assert_eq!(program.looks.len(), usize::from(behind.is_some()));
        assert_eq!(prepared(&Scratch::default(), program), behind.is_none());
        for s in [original(program).unwrap(), Scratch::new(program).unwrap()] {
            assert!(prepared(&s, program));
        }
        // A one-scalar window has one Char and one Match.
        let bytes = behind.map_or(0, |_| 8 * (program.insts.len() as u64 + 9));
        assert_eq!(Scratch::bytes(program), Some(bytes));
    }
}

#[test]
fn both_directions_preserve_charges_and_reuse_after_refusal() {
    for (back, text, at) in [(false, "xé", 1), (true, "éx", 2)] {
        let checked = CheckedPattern::compile(&beside(Some(back)), Limits::default()).unwrap();
        let program = checked.program();
        let pc = program
            .insts
            .iter()
            .position(|i| matches!(i, Inst::Look(0)))
            .unwrap();
        for mut scratch in [original(program).unwrap(), Scratch::new(program).unwrap()] {
            for (allow, expected) in [(1, Err(1)), (2, Ok(true)), (2, Ok(true))] {
                let mut charges = Vec::new();
                let actual = scratch.test(program, &[], text, pc, 0, at, |cost| {
                    charges.push(cost);
                    if charges.len() > allow {
                        Err(cost)
                    } else {
                        Ok(())
                    }
                });
                assert_eq!(actual, expected);
                assert_eq!(charges, [1, 1]);
            }
        }
    }
}

#[test]
fn a_guard_in_one_alternative_keeps_its_line_boundary() {
    let mut ir = Ir::new();
    let x = ir.literal("x");
    let a_or_break = ir.set(&[('\n', '\n'), ('a', 'a')]);
    let window = ir.context(false, false, a_or_break);
    let a = ir.literal("a");
    let suffix = ir.repeat(a, 0, Some(1));
    let guarded = ir.seq(&[x, window, suffix]);
    let plain = ir.literal("y");
    let root = ir.choice(&[plain, guarded]);
    let pattern = ir.finish(root, Extent::EachLine(LineFamily::Safex));
    let checked = CheckedPattern::compile(&pattern, Limits::default()).unwrap();
    assert_eq!(checked.program().looks.len(), 1);
    let matches = checked.find_all("x\ny\nxa").unwrap();
    assert_eq!(
        matches.iter().map(|m| m.span.clone()).collect::<Vec<_>>(),
        [2..3, 4..6]
    );
}

#[test]
fn a_longer_second_window_sets_the_capacity_even_on_an_early_hit() {
    let mut ir = Ir::new();
    let x = ir.literal("x");
    let a = ir.literal("a");
    let short = ir.context(false, false, a);
    let first = ir.seq(&[x, short]);
    let y = ir.literal("y");
    let tail = ir.literal("abc");
    let long = ir.context(false, false, tail);
    let second = ir.seq(&[y, long]);
    let root = ir.choice(&[first, second]);
    let pattern = ir.finish(root, Extent::Search);
    let checked = CheckedPattern::compile(&pattern, Limits::default()).unwrap();
    let program = checked.program();
    assert_eq!(program.looks.len(), 2);
    assert_eq!(program.longest_look(), 4);
    let scratch = Scratch::new(program).unwrap();
    assert!(prepared(&scratch, program));
    for text in ["xa", "yabc"] {
        assert_eq!(checked.find(text).unwrap().unwrap().span, 0..1);
    }
}

#[test]
fn workspace_precedes_steps_but_follows_input_admission() {
    for behind in [None, Some(true), Some(false)] {
        let pattern = beside(behind);
        let base = CheckedPattern::compile(&pattern, Limits::default()).unwrap();
        let required = crate::vm::workspace_bytes(base.program()).unwrap();
        let exact = Limits {
            max_vm_workspace_bytes: required,
            ..Limits::default()
        };
        let checked = CheckedPattern::compile(&pattern, exact).unwrap();
        let text = "éxé";
        let hit = checked.find_reported(text);
        #[cfg(feature = "trace")]
        assert_eq!(checked.visited(text), base.visited(text));
        assert_eq!(hit, base.find_reported(text));
        assert_eq!(hit.usage.workspace_bytes, required);
        assert_eq!(hit.result.unwrap().unwrap().captures, [Some(2..3)]);
        let short = Limits {
            max_vm_workspace_bytes: required - 1,
            max_match_steps: 0,
            ..exact
        };
        assert_eq!(
            CheckedPattern::compile(&pattern, short).unwrap_err().id,
            DiagnosticId::WorkspaceLimit
        );
        let fail = checked.with_limits(short).find_reported(text);
        assert_eq!(
            fail.result,
            Err(MatchError::LimitExceeded {
                resource: MatchResource::WorkspaceBytes,
                limit: required - 1,
            })
        );
        assert_eq!(fail.usage, Usage::default());
        assert_eq!(fail.execution.backend(), Some(ExecutionBackend::Reference));
        let denied = checked
            .with_limits(Limits {
                max_input_bytes: 0,
                ..short
            })
            .find_reported(text);
        assert_eq!(
            denied.result,
            Err(MatchError::LimitExceeded {
                resource: MatchResource::InputBytes,
                limit: 0,
            })
        );
        assert_eq!(denied.usage, Usage::default());
        assert_eq!(denied.execution.backend(), None);
    }
}
