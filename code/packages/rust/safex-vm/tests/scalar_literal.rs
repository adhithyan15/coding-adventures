//! Actual executor entry and outcomes, including failures, rather than labels.
use safex_vm::{CheckedPattern, ExecutionBackend, ExecutionMode, Extent, Ir, Limits, PlanLimits};

fn pattern(limits: Limits, mode: ExecutionMode) -> CheckedPattern {
    let mut ir = Ir::new();
    let root = ir.literal("abc");
    let mut pattern = CheckedPattern::compile(&ir.finish(root, Extent::WholeText), limits).unwrap();
    pattern.prepare_bulk_plan(PlanLimits::default()).unwrap();
    pattern.set_execution_mode(mode).unwrap();
    pattern
}

#[test]
fn explicit_bulk_and_reference_agree_while_reporting_actual_entry() {
    let bulk = pattern(Limits::default(), ExecutionMode::BulkRequired);
    let reference = pattern(Limits::default(), ExecutionMode::Reference);
    for text in ["", "a", "ab", "abc", "abcd", "xbc", "abé", "a🙂", "abc🙂"] {
        let got = bulk.find_reported(text);
        let expected = reference.find_reported(text);
        assert_eq!((&got.result, got.usage), (&expected.result, expected.usage));
        assert_eq!(got.execution.backend(), Some(ExecutionBackend::Bulk));
        assert_eq!(
            expected.execution.backend(),
            Some(ExecutionBackend::Reference)
        );
        assert_eq!(expected.execution.bulk_scalar_tests(), 0);
        assert!(got.execution.bulk_scalar_tests() <= 3);
        assert_eq!(got.execution.bulk_scalar_tests(), got.usage.decode_steps);
        let yes = bulk.is_match_reported(text);
        let expected_yes = reference.is_match_reported(text);
        assert_eq!(
            (&yes.result, yes.usage),
            (&expected_yes.result, expected_yes.usage)
        );
        assert_eq!(
            bulk.find_with_usage(text),
            got.result.map(|found| (found, got.usage))
        );
    }
    let hit = bulk.find_reported("abc");
    assert_eq!(hit.result.unwrap().unwrap().span, 0..3);
    assert_eq!((hit.usage.steps, hit.usage.decode_steps), (6, 3));
    assert_eq!(hit.execution.bulk_scalar_tests(), 3);
    let long = bulk.find_reported("abcd");
    assert_eq!((long.usage.steps, long.usage.decode_steps), (5, 3));
}

#[test]
fn prepared_support_still_rejects_faulty_backend_proposals() {
    struct Proposal(Option<ExecutionBackend>);
    impl safex_vm::BackendSelector for Proposal {
        fn select(
            &self,
            _: ExecutionMode,
            support: safex_vm::BackendSupport,
        ) -> Option<ExecutionBackend> {
            assert!(support.supports(ExecutionBackend::Bulk));
            assert!(!support.supports(ExecutionBackend::Native));
            self.0
        }
    }
    for mode in [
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
            let mut checked = pattern(Limits::default(), ExecutionMode::Reference);
            let old = checked.execution_info();
            let result = checked.set_execution_mode_with(mode, &Proposal(proposed));
            let accepted = matches!(
                (mode, proposed),
                (
                    ExecutionMode::Auto | ExecutionMode::Reference,
                    Some(ExecutionBackend::Reference)
                ) | (
                    ExecutionMode::Auto | ExecutionMode::BulkRequired,
                    Some(ExecutionBackend::Bulk)
                )
            );
            assert_eq!(result.is_ok(), accepted);
            if accepted {
                assert_eq!(checked.find_reported("abc").execution.backend(), proposed);
            } else {
                assert_eq!(checked.execution_info(), old);
            }
        }
    }
}

#[cfg(feature = "trace")]
#[test]
fn reference_instruction_diagnostics_are_separate_from_bulk_execution() {
    let bulk = pattern(Limits::default(), ExecutionMode::BulkRequired);
    let reference = pattern(Limits::default(), ExecutionMode::Reference);
    assert_eq!(bulk.visited("abc"), reference.visited("abc"));
    assert_eq!(
        bulk.find_reported("abc").execution.backend(),
        Some(ExecutionBackend::Bulk)
    );
}

#[test]
fn preparation_does_not_enable_execution_and_auto_is_explicit() {
    let mut pattern = pattern(Limits::default(), ExecutionMode::Reference);
    assert_eq!(
        pattern.find_reported("abc").execution.backend(),
        Some(ExecutionBackend::Reference)
    );
    pattern.set_execution_mode(ExecutionMode::Auto).unwrap();
    assert_eq!(
        pattern.find_reported("abc").execution.backend(),
        Some(ExecutionBackend::Bulk)
    );
    assert!(pattern
        .set_execution_mode(ExecutionMode::NativeRequired)
        .is_err());
    assert_eq!(
        pattern.find_reported("abc").execution.backend(),
        Some(ExecutionBackend::Bulk)
    );
}

#[test]
fn receipts_distinguish_admission_failure_from_entered_executor_failure() {
    let limits = Limits {
        max_input_bytes: 1,
        ..Limits::default()
    };
    let early = pattern(limits, ExecutionMode::BulkRequired).find_reported("abc");
    assert!(early.result.is_err());
    assert_eq!(early.execution.backend(), None);
    assert_eq!(early.usage.steps, 0);
    let limits = Limits {
        max_match_steps: 0,
        ..Limits::default()
    };
    let late = pattern(limits, ExecutionMode::BulkRequired).find_reported("abc");
    assert!(late.result.is_err());
    assert_eq!(late.execution.backend(), Some(ExecutionBackend::Bulk));
    assert_eq!(late.usage.steps, 0);
    assert!(late.usage.workspace_bytes > 0);
    let limits = Limits {
        max_result_bytes: 0,
        ..Limits::default()
    };
    let bulk = pattern(limits, ExecutionMode::BulkRequired);
    assert!(bulk.find_reported("abc").result.is_err());
    assert!(bulk.is_match_reported("abc").result.unwrap());
}
