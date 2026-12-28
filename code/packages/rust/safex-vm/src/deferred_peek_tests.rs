//! The post-match read is needed for only one continuation case. Compare the
//! old eager path through an owned choice, including meters on failed calls;
//! count calls rather than asking a wall clock whether a read disappeared.
use super::*;
use crate::ir::{Ir, LineFamily, NodeId};
use crate::ExecutionReport;

fn checked(extent: Extent, build: impl FnOnce(&mut Ir) -> NodeId) -> CheckedPattern {
    let mut ir = Ir::new();
    let root = build(&mut ir);
    let mut pattern = ir.finish(root, extent);
    pattern.policies.ambiguity = AmbiguityPolicy::Report;
    CheckedPattern::compile(&pattern, Limits::default()).expect("bounded checked fixture")
}

fn mode(checked: &CheckedPattern, mode: PeekMode) -> CheckedPattern {
    let mut copy = checked.with_limits(checked.limits());
    copy.peek_mode = mode;
    copy
}

#[derive(Debug, PartialEq, Eq)]
struct Observed {
    result: Result<String, MatchError>,
    usage: Usage,
    execution: ExecutionReport,
    trace: Vec<u8>,
}

fn observe(checked: &CheckedPattern, call: Call, text: &str) -> (Observed, usize) {
    let iteration = !matches!(call, Call::IsMatch | Call::Find);
    let mut meters = Meters::new(&checked.limits, iteration);
    #[cfg(feature = "trace")]
    {
        meters.trace = vec![0; checked.program.insts.len()];
    }
    let result = checked.probe_into(call, text, &mut meters);
    let trace = {
        #[cfg(feature = "trace")]
        {
            meters.trace.clone()
        }
        #[cfg(not(feature = "trace"))]
        {
            Vec::new()
        }
    };
    (
        Observed {
            result,
            usage: meters.usage,
            execution: meters.execution,
            trace,
        },
        meters.scalar_peeks,
    )
}

fn public_parity(deferred: &CheckedPattern, eager: &CheckedPattern, text: &str) {
    assert_eq!(deferred.is_match(text), eager.is_match(text));
    assert_eq!(
        deferred.is_match_with_usage(text),
        eager.is_match_with_usage(text)
    );
    assert_eq!(deferred.find(text), eager.find(text));
    assert_eq!(deferred.find_with_usage(text), eager.find_with_usage(text));
    let (a, b) = (
        deferred.is_match_reported(text),
        eager.is_match_reported(text),
    );
    assert_eq!(
        (a.result, a.usage, a.execution),
        (b.result, b.usage, b.execution)
    );
    let (a, b) = (deferred.find_reported(text), eager.find_reported(text));
    assert_eq!(
        (a.result, a.usage, a.execution),
        (b.result, b.usage, b.execution)
    );
    assert_eq!(
        deferred.find_all_with_usage(text),
        eager.find_all_with_usage(text)
    );
    assert_eq!(deferred.split(text), eager.split(text));
    let template = [TemplatePart::Literal("<>".into())];
    assert_eq!(
        deferred.replace(text, &template),
        eager.replace(text, &template)
    );
}

fn parity(checked: &CheckedPattern, text: &str) {
    let eager = mode(checked, PeekMode::Eager);
    public_parity(checked, &eager, text);
    for call in [
        Call::IsMatch,
        Call::Find,
        Call::FindAll,
        Call::Split,
        Call::Replace,
    ] {
        let (got, _) = observe(checked, call, text);
        let (old, _) = observe(&eager, call, text);
        assert_eq!(got, old, "{call:?}, {text:?}, {:?}", checked.limits());
    }
}

#[test]
fn deferred_peek_first_result_and_nonempty_continuation_read_no_scalar() {
    for extent in [Extent::AtStart, Extent::WholeText, Extent::Search] {
        for needle in ["", "a"] {
            let checked = checked(extent, |ir| {
                if needle.is_empty() {
                    ir.seq(&[])
                } else {
                    ir.literal(needle)
                }
            });
            for text in ["aé", "a€", "a😀", "a", ""] {
                for call in [Call::IsMatch, Call::Find] {
                    let (_, peeks) = observe(&checked, call, text);
                    assert_eq!(
                        peeks, 0,
                        "stopping visitor never advances: {extent:?}/{needle:?}/{text:?}"
                    );
                }
            }
        }
    }
    let checked = checked(Extent::Search, |ir| ir.literal("a"));
    let (_, peeks) = observe(&checked, Call::FindAll, "aéa😀a");
    assert_eq!(peeks, 0, "nonempty continuation advances directly to end");
    let (_, old_peeks) = observe(&mode(&checked, PeekMode::Eager), Call::FindAll, "aéa😀a");
    assert_eq!(
        old_peeks, 3,
        "owned old path actually reads after each match"
    );
}

#[test]
fn deferred_peek_empty_iteration_advances_by_unicode_scalar_and_stops_at_eof() {
    let checked = checked(Extent::Search, |ir| ir.seq(&[]));
    let text = "aé€😀";
    let found = checked.find_all(text).expect("empty matches");
    assert_eq!(
        found.iter().map(|m| m.span.clone()).collect::<Vec<_>>(),
        [0..0, 1..1, 3..3, 6..6, 10..10]
    );
    let (_, peeks) = observe(&checked, Call::FindAll, text);
    assert_eq!(peeks, 5, "four scalar widths and one EOF request");
    parity(&checked, text);
    parity(&checked, "");
    let (_, eof) = observe(&checked, Call::FindAll, "");
    assert_eq!(eof, 1);
}

#[test]
fn deferred_peek_broken_advancement_controls_have_finite_witnesses() {
    let checked = checked(Extent::Search, |ir| ir.seq(&[]));
    let text = "é😀x";
    let expected = checked.find_all(text).expect("correct");
    assert_eq!(
        expected.iter().map(|m| m.span.clone()).collect::<Vec<_>>(),
        [0..0, 2..2, 6..6, 7..7]
    );
    for fault in [PeekMode::SkipNextScalar, PeekMode::StopEarly] {
        let broken = mode(&checked, fault)
            .find_all(text)
            .expect("finite bad result");
        assert_ne!(broken, expected, "owned control must be caught: {fault:?}");
        assert!(broken
            .iter()
            .all(|m| text.is_char_boundary(m.span.start) && text.is_char_boundary(m.span.end)));
    }
}

#[test]
fn deferred_peek_duplicate_empty_suppression_is_unchanged() {
    let checked = checked(Extent::Search, |ir| {
        let a = ir.literal("a");
        ir.repeat(a, 0, None)
    });
    let found = checked.find_all("baaacé").expect("nullable repetition");
    assert_eq!(
        found.iter().map(|m| m.span.clone()).collect::<Vec<_>>(),
        [0..0, 1..4, 5..5, 7..7]
    );
    parity(&checked, "baaacé");
}

#[test]
fn deferred_peek_all_scopes_captures_and_utf8_api_results_match_eager() {
    for extent in [
        Extent::AtStart,
        Extent::WholeText,
        Extent::Search,
        Extent::EachLine(LineFamily::Safex),
    ] {
        for shape in 0..4 {
            let checked = checked(extent, |ir| match shape {
                0 => ir.seq(&[]),
                1 => ir.literal("a"),
                2 => {
                    let a = ir.literal("a");
                    ir.capture("letter", a)
                }
                _ => {
                    let a = ir.literal("a");
                    ir.repeat(a, 0, None)
                }
            });
            for text in [
                "",
                "a",
                "ab",
                "aé",
                "a€",
                "a😀",
                "éa😀a",
                "aaé",
                "\r\na\r\n",
                "a\0é",
            ] {
                parity(&checked, text);
            }
        }
    }
}

#[test]
fn deferred_peek_visitor_failure_keeps_error_usage_receipt_and_trace() {
    let checked = checked(Extent::Search, |ir| ir.literal("a"));
    let run = |checked: &CheckedPattern| {
        let mut meters = Meters::new(&checked.limits, true);
        #[cfg(feature = "trace")]
        {
            meters.trace = vec![0; checked.program.insts.len()];
        }
        let mut visits = 0;
        let result = checked.scan("a😀", &mut meters, false, Rule::Off, &mut |_, _| {
            visits += 1;
            Err(MatchError::Invariant)
        });
        assert_eq!(visits, 1);
        assert_eq!(result, Err(MatchError::Invariant));
        let trace = {
            #[cfg(feature = "trace")]
            {
                meters.trace.clone()
            }
            #[cfg(not(feature = "trace"))]
            {
                Vec::new()
            }
        };
        (
            (result, meters.usage, meters.execution, trace),
            meters.scalar_peeks,
        )
    };
    let (new, peeks) = run(&checked);
    let (old, old_peeks) = run(&mode(&checked, PeekMode::Eager));
    assert_eq!(new, old);
    assert_eq!((peeks, old_peeks), (0, 1));
}

#[test]
fn deferred_peek_tight_resource_edges_preserve_exact_first_failure() {
    for nullable in [false, true] {
        let checked = checked(Extent::Search, |ir| {
            let a = ir.literal("a");
            let child = if nullable { ir.repeat(a, 0, None) } else { a };
            ir.capture("letter", child)
        });
        for text in ["aéa", "é😀", ""] {
            // Small bounded fixtures permit every prefix of the logical work
            // and decode budgets, with independent workspace/output edges.
            let largest = [Call::Find, Call::FindAll]
                .into_iter()
                .map(|c| observe(&checked, c, text).0.usage.steps)
                .max()
                .unwrap();
            assert!(largest < 256, "fixture remains a small unit test");
            for limit in 0..=largest + 1 {
                let limits = Limits {
                    max_match_steps: limit,
                    max_iteration_steps: limit,
                    ..checked.limits()
                };
                parity(&checked.with_limits(limits), text);
            }
            let decode = observe(&checked, Call::FindAll, text).0.usage.decode_steps;
            for limit in 0..=decode + 1 {
                parity(
                    &checked.with_limits(Limits {
                        max_decode_steps: limit,
                        ..checked.limits()
                    }),
                    text,
                );
            }
            let workspace = observe(&checked, Call::Find, text).0.usage.workspace_bytes;
            for limit in [0, workspace.saturating_sub(1), workspace, workspace + 1] {
                parity(
                    &checked.with_limits(Limits {
                        max_vm_workspace_bytes: limit,
                        ..checked.limits()
                    }),
                    text,
                );
            }
            for limit in 0..=3 {
                for limits in [
                    Limits {
                        max_input_bytes: limit,
                        ..checked.limits()
                    },
                    Limits {
                        max_live_threads: limit,
                        ..checked.limits()
                    },
                    Limits {
                        max_matches: limit,
                        ..checked.limits()
                    },
                    Limits {
                        max_output_bytes: limit,
                        ..checked.limits()
                    },
                    Limits {
                        max_result_bytes: limit,
                        ..checked.limits()
                    },
                    Limits {
                        max_template_parts: limit,
                        ..checked.limits()
                    },
                ] {
                    parity(&checked.with_limits(limits), text);
                }
            }
        }
    }
}

#[test]
fn deferred_peek_each_line_uses_its_existing_separate_path() {
    let checked = checked(Extent::EachLine(LineFamily::Safex), |ir| ir.seq(&[]));
    for text in ["", "\r\n", "é\r\n\r😀\n"] {
        parity(&checked, text);
        let (_, peeks) = observe(&checked, Call::FindAll, text);
        assert_eq!(peeks, 0);
    }
}

#[test]
fn deferred_peek_admission_and_workspace_errors_remain_before_no_match() {
    let base = checked(Extent::AtStart, |ir| ir.literal("a"));
    let limited = base.with_limits(Limits {
        max_input_bytes: 0,
        max_vm_workspace_bytes: 0,
        max_match_steps: 0,
        ..base.limits()
    });
    assert_eq!(
        limited.find_all("z"),
        Err(MatchError::OperationNotAllowed {
            operation: Operation::FindAll
        })
    );
    let rejected = limited.find_reported("z");
    assert_eq!(
        rejected.result,
        Err(MatchError::LimitExceeded {
            resource: MatchResource::InputBytes,
            limit: 0
        })
    );
    assert_eq!(rejected.usage, Usage::default());
    assert_eq!(rejected.execution.backend(), None);
    let workspace = base.with_limits(Limits {
        max_vm_workspace_bytes: 0,
        max_match_steps: 0,
        ..base.limits()
    });
    let rejected = workspace.find_reported("z");
    assert_eq!(
        rejected.result,
        Err(MatchError::LimitExceeded {
            resource: MatchResource::WorkspaceBytes,
            limit: 0
        })
    );
    assert_eq!(rejected.usage, Usage::default());
    assert_eq!(
        rejected.execution.backend(),
        Some(ExecutionBackend::Reference)
    );
    parity(&limited, "z");
    parity(&workspace, "z");
}
