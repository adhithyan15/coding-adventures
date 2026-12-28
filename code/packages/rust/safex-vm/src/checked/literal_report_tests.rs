//! Only bulk helper metadata is optional; Reference receipts stay conservative.
//! Every false/true pair uses the same checked owner, limits, input and visitor.
use super::*;
use crate::{ExecutionBackend, ExecutionMode, ExecutionReport, Ir, PlanLimits};

#[derive(Clone, Copy)]
enum Choice {
    Sound,
    OmitRequired,
    KeepUnrequested,
}

fn pattern(literal: &str, mode: ExecutionMode) -> CheckedPattern {
    let mut ir = Ir::new();
    let root = ir.literal(literal);
    let mut p =
        CheckedPattern::compile(&ir.finish(root, Extent::WholeText), Limits::default()).unwrap();
    p.prepare_bulk_plan(PlanLimits::default()).unwrap();
    p.set_execution_mode(mode).unwrap();
    p
}

type Observation = (Result<Option<Match>, MatchError>, Usage, ExecutionReport);

fn observe<const REPORT: bool>(p: &CheckedPattern, text: &str, choice: Choice) -> Observation {
    let record = match choice {
        Choice::Sound => REPORT,
        Choice::OmitRequired => false,
        Choice::KeepUnrequested => true,
    };
    let reporting = if record {
        LiteralReporting::Record
    } else {
        LiteralReporting::Omit
    };
    let mut meters = Meters::new(&p.limits, false);
    let mut found = None;
    let mut total = 0;
    let result = p
        .admit(Operation::Find, text)
        .and_then(|()| {
            let mut visit = |one: Found, _: &mut Meters| {
                found = Some(p.to_match(&one, &mut total)?);
                Ok(ControlFlow::Break(()))
            };
            p.scan(text, &mut meters, false, Rule::Off, reporting, &mut visit)
        })
        .map(|()| found);
    (result, meters.usage, meters.execution)
}

#[test]
fn bulk_reports_are_optional_and_reference_receipts_stay_enabled() {
    for mode in [ExecutionMode::Reference, ExecutionMode::BulkRequired] {
        let p = pattern("ab", mode);
        for text in ["", "ab", "a", "abc", "xb", "aé"] {
            let enabled = observe::<true>(&p, text, Choice::Sound);
            let omitted = observe::<false>(&p, text, Choice::Sound);
            assert_eq!((&enabled.0, enabled.1), (&omitted.0, omitted.1));
            assert_eq!(
                omitted.2,
                if p.execution_info().backend() == ExecutionBackend::Reference {
                    enabled.2
                } else {
                    ExecutionReport::default()
                }
            );
            let public = p.find_reported(text);
            assert_eq!(enabled, (public.result, public.usage, public.execution));
        }
    }
}

#[test]
fn owned_wrong_report_choices_are_detected_without_changing_outcomes_or_usage() {
    let p = pattern("ab", ExecutionMode::BulkRequired);
    let required = observe::<true>(&p, "ab", Choice::Sound);
    let dropped = observe::<true>(&p, "ab", Choice::OmitRequired);
    assert_eq!((&required.0, required.1), (&dropped.0, dropped.1));
    assert_ne!(
        required.2, dropped.2,
        "missing required entry/comparison data"
    );
    let omitted = observe::<false>(&p, "ab", Choice::Sound);
    let retained = observe::<false>(&p, "ab", Choice::KeepUnrequested);
    assert_eq!((&omitted.0, omitted.1), (&retained.0, retained.1));
    assert_ne!(
        omitted.2, retained.2,
        "unrequested bookkeeping was retained"
    );
}

#[test]
fn all_resource_prefixes_and_narrower_internal_limits_are_preserved() {
    for literal in ["a", "ab", "aabababababababab"] {
        let reference = pattern(literal, ExecutionMode::Reference);
        let bulk = pattern(literal, ExecutionMode::BulkRequired);
        let full = reference.find_reported(literal);
        let work = full.usage.steps;
        let decode = full.usage.decode_steps;
        let workspace = full.usage.workspace_bytes;
        let output = std::mem::size_of::<Match>();
        let mut limits = vec![Limits::default()];
        for bound in [0, 1, work - 1, work, work + 1] {
            limits.push(Limits {
                max_match_steps: bound,
                ..Limits::default()
            });
        }
        for bound in [0, decode - 1, decode, decode + 1] {
            limits.push(Limits {
                max_decode_steps: bound,
                ..Limits::default()
            });
        }
        for bound in [0, workspace - 1, workspace, workspace + 1] {
            limits.push(Limits {
                max_vm_workspace_bytes: bound,
                ..Limits::default()
            });
        }
        for bound in [0, output - 1, output, output + 1] {
            limits.push(Limits {
                max_result_bytes: bound,
                ..Limits::default()
            });
        }
        limits.push(Limits {
            max_input_bytes: 0,
            ..Limits::default()
        });
        limits.push(Limits {
            max_live_threads: 0,
            ..Limits::default()
        });
        // A simultaneous refusal must still prefer decode over consuming work.
        limits.push(Limits {
            max_match_steps: 1,
            max_decode_steps: 0,
            ..Limits::default()
        });
        for cap in limits {
            for p in [reference.with_limits(cap), bulk.with_limits(cap)] {
                for text in ["", literal, "a", "abab", "é", "a🙂"] {
                    let enabled = observe::<true>(&p, text, Choice::Sound);
                    let omitted = observe::<false>(&p, text, Choice::Sound);
                    assert_eq!(
                        (&enabled.0, enabled.1),
                        (&omitted.0, omitted.1),
                        "{literal:?}/{text:?} {cap:?}"
                    );
                    assert_eq!(
                        omitted.2,
                        if p.execution_info().backend() == ExecutionBackend::Reference {
                            enabled.2
                        } else {
                            ExecutionReport::default()
                        }
                    );
                    let detailed = p.find_reported(text);
                    assert_eq!(
                        enabled,
                        (detailed.result.clone(), detailed.usage, detailed.execution)
                    );
                    assert_eq!(p.find(text), detailed.result);
                    assert_eq!(
                        p.find_with_usage(text),
                        detailed.result.map(|m| (m, detailed.usage))
                    );
                    let boolean = p.is_match_reported(text);
                    assert_eq!(p.is_match(text), boolean.result);
                    assert_eq!(
                        p.is_match_with_usage(text),
                        boolean.result.map(|v| (v, boolean.usage))
                    );
                    for steps in [0, 1, work - 1, work, work + 1] {
                        let narrowed = p.with_limits(Limits {
                            max_match_steps: cap.max_match_steps.min(steps),
                            ..cap
                        });
                        assert_eq!(p.find_within(text, steps), narrowed.find_with_usage(text));
                        assert_eq!(
                            p.is_match_within(text, steps),
                            narrowed.is_match_with_usage(text)
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn other_scan_routes_retain_enabled_reports() {
    let p = pattern("ab", ExecutionMode::BulkRequired);
    let mut meters = Meters::new(&p.limits, true);
    p.each_match("ab", &mut meters, Rule::Off, &mut |_, _| Ok(()))
        .unwrap();
    assert_eq!(meters.execution.backend(), Some(ExecutionBackend::Bulk));
    assert_eq!(meters.execution.bulk_scalar_tests(), 2);
}

#[cfg(feature = "trace")]
#[test]
fn trace_diagnostics_keep_truthful_reference_fallback() {
    let p = pattern("ab", ExecutionMode::BulkRequired);
    for reporting in [LiteralReporting::Record, LiteralReporting::Omit] {
        let mut meters = Meters::new(&p.limits, false);
        meters.trace = vec![0; p.program.insts.len()];
        p.scan(
            "ab",
            &mut meters,
            false,
            Rule::Off,
            reporting,
            &mut |_, _| Ok(ControlFlow::Break(())),
        )
        .unwrap();
        assert_eq!(
            meters.execution.backend(),
            Some(ExecutionBackend::Reference)
        );
        assert_eq!(meters.execution.bulk_scalar_tests(), 0);
        assert!(meters.trace.iter().any(|&bits| bits != 0));
        assert_eq!(p.execution_info().backend(), ExecutionBackend::Bulk);
    }
}
