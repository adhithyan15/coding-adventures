//! Backend selection is a checked proposal, not permission to execute code.
//!
//! These tests use the public API as a host would. Faults are local providers:
//! no matcher, global registry, process environment, or imported module is
//! replaced. A failed proposal must leave both configuration and matching intact.

use safex_vm::{
    BackendSelector, BackendSupport, CheckedPattern, ExecutionBackend, ExecutionFailure,
    ExecutionMode, ExecutionReason, Extent, Ir, Limits,
};
use std::cell::Cell;

struct Proposal {
    backend: Option<ExecutionBackend>,
    calls: Cell<usize>,
}

impl BackendSelector for Proposal {
    fn select(
        &self,
        _requested: ExecutionMode,
        supported: BackendSupport,
    ) -> Option<ExecutionBackend> {
        assert!(supported.supports(ExecutionBackend::Reference));
        assert!(!supported.supports(ExecutionBackend::Bulk));
        assert!(!supported.supports(ExecutionBackend::Native));
        self.calls.set(self.calls.get() + 1);
        self.backend
    }
}

fn captured(limits: Limits) -> CheckedPattern {
    let mut ir = Ir::new();
    let letter = ir.set(&[('a', 'b'), ('é', 'é')]);
    let letters = ir.repeat(letter, 1, Some(4));
    let word = ir.capture("word", letters);
    let stop = ir.literal("!");
    let root = ir.seq(&[word, stop]);
    CheckedPattern::compile(&ir.finish(root, Extent::Search), limits).unwrap()
}

#[test]
fn default_and_explicit_reference_report_their_actual_selection() {
    let mut pattern = captured(Limits::default());
    let info = pattern.execution_info();
    assert_eq!(info.requested(), ExecutionMode::Auto);
    assert_eq!(info.backend(), ExecutionBackend::Reference);
    assert_eq!(info.reason(), ExecutionReason::NoAcceleratedBackend);

    let expected = pattern.find_all_with_usage("aé! bb!").unwrap();
    assert_eq!(expected.0.len(), 2);
    assert_eq!(expected.0[0].span, 0..4);
    assert_eq!(expected.0[0].captures, [Some(0..3)]);
    assert_eq!(expected.0[1].span, 5..8);
    assert_eq!(expected.0[1].captures, [Some(5..7)]);

    pattern
        .set_execution_mode(ExecutionMode::Reference)
        .unwrap();
    assert_eq!(
        pattern.execution_info().requested(),
        ExecutionMode::Reference
    );
    assert_eq!(
        pattern.execution_info().backend(),
        ExecutionBackend::Reference
    );
    assert_eq!(
        pattern.execution_info().reason(),
        ExecutionReason::ExplicitReference
    );
    assert_eq!(pattern.find_all_with_usage("aé! bb!").unwrap(), expected);

    pattern.set_execution_mode(ExecutionMode::Auto).unwrap();
    assert_eq!(pattern.execution_info(), info);
}

#[test]
fn required_backends_never_succeed_by_silent_fallback() {
    let mut pattern = captured(Limits::default());
    pattern
        .set_execution_mode(ExecutionMode::Reference)
        .unwrap();
    let prior = pattern.execution_info();
    for mode in [ExecutionMode::BulkRequired, ExecutionMode::NativeRequired] {
        let error = pattern.set_execution_mode(mode).unwrap_err();
        assert_eq!(error.requested(), mode);
        assert_eq!(error.failure(), ExecutionFailure::BackendUnavailable);
        assert_eq!(error.code(), "SFX-EXEC-001");
        assert_eq!(
            error.to_string(),
            "SFX-EXEC-001: the proposed execution backend is unavailable"
        );
        assert_eq!(pattern.execution_info(), prior);
    }
}

#[test]
fn every_injected_proposal_is_checked_before_configuration_changes() {
    let mut pattern = captured(Limits::default());
    let expected = pattern.find_all_with_usage("aé! bb!");
    for requested in [
        ExecutionMode::Auto,
        ExecutionMode::Reference,
        ExecutionMode::BulkRequired,
        ExecutionMode::NativeRequired,
    ] {
        for proposed in [
            None,
            Some(ExecutionBackend::Reference),
            Some(ExecutionBackend::Bulk),
            Some(ExecutionBackend::Native),
        ] {
            pattern
                .set_execution_mode(ExecutionMode::Reference)
                .unwrap();
            let previous = pattern.execution_info();
            let selector = Proposal {
                backend: proposed,
                calls: Cell::new(0),
            };
            let result = pattern.set_execution_mode_with(requested, &selector);
            assert_eq!(selector.calls.get(), 1);
            match (requested, proposed) {
                (
                    ExecutionMode::Auto | ExecutionMode::Reference,
                    Some(ExecutionBackend::Reference),
                ) => {
                    result.unwrap();
                    assert_eq!(pattern.execution_info().requested(), requested);
                }
                (_, None) => {
                    let error = result.unwrap_err();
                    assert_eq!(error.failure(), ExecutionFailure::SelectorDeclined);
                    assert_eq!(error.code(), "SFX-EXEC-003");
                    assert_eq!(error.requested(), requested);
                    assert_eq!(
                        error.to_string(),
                        "SFX-EXEC-003: the backend selector declined the request"
                    );
                    assert_eq!(error.proposed(), None);
                    assert_eq!(pattern.execution_info(), previous);
                }
                (_, Some(ExecutionBackend::Bulk | ExecutionBackend::Native)) => {
                    let error = result.unwrap_err();
                    assert_eq!(error.failure(), ExecutionFailure::BackendUnavailable);
                    assert_eq!(error.proposed(), proposed);
                    assert_eq!(pattern.execution_info(), previous);
                }
                (_, Some(ExecutionBackend::Reference)) => {
                    let error = result.unwrap_err();
                    assert_eq!(error.failure(), ExecutionFailure::RequirementNotMet);
                    assert_eq!(error.code(), "SFX-EXEC-002");
                    assert_eq!(
                        error.to_string(),
                        "SFX-EXEC-002: the proposal does not meet the requested mode"
                    );
                    assert_eq!(pattern.execution_info(), previous);
                }
            }
            assert_eq!(pattern.find_all_with_usage("aé! bb!"), expected);
            assert_eq!(
                selector.calls.get(),
                1,
                "selection must not run while matching"
            );
        }
    }
}

#[test]
fn selection_preserves_results_usage_and_typed_budget_failures() {
    let text = "aé! bb!";
    let baseline = captured(Limits::default());
    let (_, first) = baseline.find_with_usage(text).unwrap();
    let (_, all) = baseline.find_all_with_usage(text).unwrap();
    let mut cases = 0;
    for limit in 0..=first.steps {
        let limits = Limits {
            max_match_steps: limit,
            ..Limits::default()
        };
        let mut pattern = captured(limits);
        let expected = pattern.find_with_usage(text);
        pattern
            .set_execution_mode(ExecutionMode::Reference)
            .unwrap();
        assert_eq!(pattern.find_with_usage(text), expected);
        cases += 1;
    }
    for limit in 0..=all.steps {
        let limits = Limits {
            max_iteration_steps: limit,
            ..Limits::default()
        };
        let mut pattern = captured(limits);
        let expected = pattern.find_all_with_usage(text);
        pattern
            .set_execution_mode(ExecutionMode::Reference)
            .unwrap();
        assert_eq!(pattern.find_all_with_usage(text), expected);
        cases += 1;
    }
    for limit in 0..=all.decode_steps {
        let limits = Limits {
            max_decode_steps: limit,
            ..Limits::default()
        };
        let mut pattern = captured(limits);
        let expected = pattern.find_all_with_usage(text);
        pattern
            .set_execution_mode(ExecutionMode::Reference)
            .unwrap();
        assert_eq!(pattern.find_all_with_usage(text), expected);
        cases += 1;
    }
    assert!(cases > 20);
}
