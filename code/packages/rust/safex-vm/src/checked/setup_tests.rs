//! Compare the reference scan with an owned VM for a single anchored
//! window. The oracle moves the success out of the constructor result,
//! just as the original scan did. It never calls the scan under test.

use super::*;
use crate::ir::{Ir, LineFamily};

#[derive(Debug, PartialEq, Eq)]
enum Answer {
    Boolean(bool),
    First(Option<Match>),
}

fn anchored(
    pattern: &CheckedPattern,
    text: &str,
    boolean: bool,
    owned: bool,
) -> (ExecutionOutcome<Answer>, Vec<u8>) {
    assert_eq!(pattern.extent(), Extent::WholeText);
    let mut meters = Meters::new(&pattern.limits, false);
    #[cfg(feature = "trace")]
    {
        meters.trace = vec![0; pattern.program.insts.len()];
    }
    let op = if boolean {
        Operation::Matches
    } else {
        Operation::Find
    };
    let result = pattern.admit(op, text).and_then(|()| {
        let convert = |found: Option<Found>| {
            if boolean {
                Ok(Answer::Boolean(found.is_some()))
            } else {
                let first = found.map(|f| pattern.to_match(&f, &mut 0)).transpose()?;
                Ok(Answer::First(first))
            }
        };
        if owned {
            meters.execution.enter(ExecutionBackend::Reference);
            let mut vm = Vm::new(&pattern.program, text, &pattern.limits, &mut meters)?;
            vm.use_class_sets(&pattern.class_sets);
            let window = Window {
                from: 0,
                to: text.len(),
                unanchored: false,
                first_is_enough: boolean,
            };
            return convert(vm.search(&mut meters, &window)?);
        }
        let mut answer = None;
        pattern.scan(text, &mut meters, boolean, Rule::Off, &mut |found, _| {
            answer = Some(convert(Some(found))?);
            Ok(ControlFlow::Break(()))
        })?;
        answer.map_or_else(|| convert(None), Ok)
    });
    #[cfg(feature = "trace")]
    let trace = meters.trace;
    #[cfg(not(feature = "trace"))]
    let trace = Vec::new();
    (
        ExecutionOutcome {
            result,
            usage: meters.usage,
            execution: meters.execution,
        },
        trace,
    )
}

#[test]
fn constructor_result_and_owned_vm_agree_on_success_and_refusals() {
    let mut ir = Ir::new();
    let letter = ir.set(&[('a', 'z')]);
    let root = ir.capture("letter", letter);
    let base =
        CheckedPattern::compile(&ir.finish(root, Extent::WholeText), Limits::default()).unwrap();
    let required = workspace_bytes(&base.program).unwrap();
    let exact = Limits {
        max_vm_workspace_bytes: required,
        ..Limits::default()
    };
    for limits in [
        exact,
        Limits {
            max_input_bytes: 0,
            max_vm_workspace_bytes: 0,
            ..exact
        },
        Limits {
            max_vm_workspace_bytes: required - 1,
            max_match_steps: 0,
            ..exact
        },
        Limits {
            max_decode_steps: 0,
            ..exact
        },
        Limits {
            max_live_threads: 0,
            ..exact
        },
        Limits {
            max_match_steps: 0,
            ..exact
        },
        Limits {
            max_result_bytes: 0,
            ..exact
        },
    ] {
        let pattern = base.with_limits(limits);
        for text in ["", "a", "é", "ab"] {
            for boolean in [false, true] {
                let old = anchored(&pattern, text, boolean, true);
                let actual = anchored(&pattern, text, boolean, false);
                assert_eq!(actual, old);
                let expected = actual.0;
                if boolean {
                    let got = pattern.is_match_reported(text);
                    assert_eq!(got.result.map(Answer::Boolean), expected.result);
                    assert_eq!(
                        (got.usage, got.execution),
                        (expected.usage, expected.execution)
                    );
                } else {
                    let got = pattern.find_reported(text);
                    assert_eq!(got.result.map(Answer::First), expected.result);
                    assert_eq!(
                        (got.usage, got.execution),
                        (expected.usage, expected.execution)
                    );
                }
            }
        }
    }
}

#[test]
fn a_failed_visitor_stops_the_scan_and_the_next_call_starts_clean() {
    for extent in [Extent::Search, Extent::EachLine(LineFamily::Safex)] {
        let mut ir = Ir::new();
        let root = ir.literal("a");
        let pattern = CheckedPattern::compile(&ir.finish(root, extent), Limits::default()).unwrap();
        let text = "x\na\r\na";
        let mut meters = Meters::new(&pattern.limits, true);
        let mut starts = Vec::new();
        let stopped = pattern.scan(text, &mut meters, false, Rule::Sound, &mut |found, _| {
            starts.push(found.start);
            Err(MatchError::AllocationFailed)
        });
        assert_eq!(stopped, Err(MatchError::AllocationFailed));
        assert_eq!(starts, [2]);
        assert_eq!(
            meters.execution.backend(),
            Some(ExecutionBackend::Reference)
        );
        let matches = pattern.find_all(text).unwrap();
        assert_eq!(
            matches.iter().map(|m| m.span.clone()).collect::<Vec<_>>(),
            [2..3, 5..6]
        );
    }
}
