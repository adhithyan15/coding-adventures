//! Compare the reference scan with an owned VM up to the first match. The
//! oracle moves the success out of the constructor result, just as the
//! original scan did. It never calls the scan under test.

use super::*;
use crate::ir::{Ir, LineFamily};

#[derive(Debug, PartialEq, Eq)]
enum Answer {
    Boolean(bool),
    First(Option<Match>),
}

/// The original scan's window walk, up to its first match, on an owned VM.
///
/// - `WholeText`: one anchored window over all of `text`.
/// - `Search`: one unanchored window, with the start skip installed.
/// - `EachLine`: one anchored window per line, charging the line reads.
fn owned_first<'a>(
    pattern: &'a CheckedPattern,
    vm: &mut Vm<'a>,
    meters: &mut Meters,
    text: &str,
    boolean: bool,
) -> Result<Option<Found>, MatchError> {
    let mut window = Window {
        from: 0,
        to: text.len(),
        unanchored: false,
        first_is_enough: boolean,
    };
    match pattern.extent() {
        Extent::WholeText => vm.search(meters, &window),
        Extent::Search => {
            assert!(!pattern.start_anchored);
            if let Some(skip) = pattern.start_skip.as_ref() {
                vm.skip_starts(skip, pattern.skip);
                if let Some((scanner, trusted)) = pattern.scanner {
                    vm.use_start_scan(scanner, trusted);
                }
            }
            vm.remember_dead_states(Rule::Off, &pattern.limits);
            window.unanchored = true;
            vm.search(meters, &window)
        }
        Extent::EachLine(_) => {
            window.first_is_enough = false;
            loop {
                window.to = text.len();
                let mut following = None;
                for (i, c) in text[window.from..].char_indices() {
                    meters.decode()?;
                    if c == '\r' || c == '\n' {
                        window.to = window.from + i;
                        let crlf = text[window.to..].starts_with("\r\n");
                        following = Some(window.to + if crlf { 2 } else { 1 });
                        break;
                    }
                }
                let found = vm.search(meters, &window)?;
                match following {
                    Some(next) if found.is_none() => window.from = next,
                    _ => return Ok(found),
                }
            }
        }
        Extent::AtStart => unreachable!("no AtStart case is compared here"),
    }
}

fn first_match(
    pattern: &CheckedPattern,
    text: &str,
    boolean: bool,
    owned: bool,
) -> (ExecutionOutcome<Answer>, Vec<u8>) {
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
            return convert(owned_first(pattern, &mut vm, &mut meters, text, boolean)?);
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
    let each_line = Extent::EachLine(LineFamily::Safex);
    for extent in [Extent::WholeText, Extent::Search, each_line] {
        compare_with_owned(extent);
    }
}

fn compare_with_owned(extent: Extent) {
    let mut ir = Ir::new();
    let letter = ir.set(&[('a', 'z')]);
    let root = ir.capture("letter", letter);
    let base = CheckedPattern::compile(&ir.finish(root, extent), Limits::default()).unwrap();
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
        for text in ["", "a", "é", "ab", "1a", "1\r\na\nb"] {
            for boolean in [false, true] {
                let old = first_match(&pattern, text, boolean, true);
                let actual = first_match(&pattern, text, boolean, false);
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

/// A refused setup returns before any window is searched, so the visitor of a
/// scan that would otherwise visit several matches is never called.
#[test]
fn a_refused_workspace_never_reaches_the_visitor() {
    let each_line = Extent::EachLine(LineFamily::Safex);
    for extent in [Extent::Search, each_line] {
        let mut ir = Ir::new();
        let root = ir.literal("a");
        let base = CheckedPattern::compile(&ir.finish(root, extent), Limits::default()).unwrap();
        let required = workspace_bytes(&base.program).unwrap();
        let text = "a\na\r\na";
        for budget in [required, required - 1, 0] {
            let pattern = base.with_limits(Limits {
                max_vm_workspace_bytes: budget,
                ..Limits::default()
            });
            let mut meters = Meters::new(&pattern.limits, true);
            let mut visits = 0;
            let result = pattern.scan(text, &mut meters, false, Rule::Sound, &mut |_, _| {
                visits += 1;
                Ok(ControlFlow::Continue(()))
            });
            assert_eq!(
                meters.execution.backend(),
                Some(ExecutionBackend::Reference)
            );
            // The exact budget is the control: the same scan does visit.
            if budget == required {
                assert_eq!((result, visits), (Ok(()), 3), "{extent:?}");
                continue;
            }
            let refused = MatchError::LimitExceeded {
                resource: MatchResource::WorkspaceBytes,
                limit: budget,
            };
            assert_eq!((result, visits), (Err(refused), 0), "{extent:?}");
            assert_eq!(meters.usage, Usage::default(), "{extent:?}");
        }
    }
}
