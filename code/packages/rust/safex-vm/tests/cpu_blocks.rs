//! Block selection is separate from evidence that a real kernel ran.
use safex_vm::{
    CheckedPattern, CpuBulkOptions, ExecutionBackend, ExecutionMode, Extent, Ir, Limits, PlanLimits,
};

fn prepared(literal: &str, limits: Limits, blocked: bool, mode: ExecutionMode) -> CheckedPattern {
    let mut ir = Ir::new();
    let root = ir.literal(literal);
    let mut pattern = CheckedPattern::compile(&ir.finish(root, Extent::WholeText), limits).unwrap();
    pattern.prepare_bulk_plan(PlanLimits::default()).unwrap();
    pattern.set_cpu_bulk_options(CpuBulkOptions {
        allow_blocks: blocked,
    });
    pattern.set_execution_mode(mode).unwrap();
    pattern
}

#[test]
fn completed_block_calls_and_scalar_tails_are_reported_at_boundaries() {
    for length in [15, 16, 17, 31, 32, 33, 64] {
        let text = "a".repeat(length);
        let blocked = prepared(&text, Limits::default(), true, ExecutionMode::BulkRequired);
        let scalar = prepared(&text, Limits::default(), false, ExecutionMode::BulkRequired);
        let reference = prepared(&text, Limits::default(), false, ExecutionMode::Reference);
        let got = blocked.find_reported(&text);
        let expected = reference.find_reported(&text);
        let plain = scalar.find_reported(&text);
        assert_eq!((&got.result, got.usage), (&expected.result, expected.usage));
        assert_eq!(
            (&plain.result, plain.usage),
            (&expected.result, expected.usage)
        );
        assert_eq!(got.execution.backend(), Some(ExecutionBackend::Bulk));
        assert_eq!(got.execution.cpu_block_calls(), (length / 16) as u64);
        assert_eq!(got.execution.bulk_scalar_tests(), (length % 16) as u64);
        assert_eq!(plain.execution.cpu_block_calls(), 0);
        assert_eq!(plain.execution.bulk_scalar_tests(), length as u64);
        assert_eq!(got.execution.cpu_block_kernel_id().is_some(), length >= 16);
    }
}

#[test]
fn every_mismatch_lane_and_unicode_boundary_preserve_results_and_charges() {
    for length in [16, 17, 31, 32, 33] {
        let literal = "a".repeat(length);
        let blocked = prepared(
            &literal,
            Limits::default(),
            true,
            ExecutionMode::BulkRequired,
        );
        let reference = prepared(&literal, Limits::default(), false, ExecutionMode::Reference);
        let mut texts = vec!["a".repeat(length - 1), format!("{literal}a")];
        for at in 0..length {
            for mismatch in ["b", "é", "🙂"] {
                texts.push(format!(
                    "{}{mismatch}{}",
                    "a".repeat(at),
                    "a".repeat(length - at - 1)
                ));
            }
        }
        for text in texts {
            let got = blocked.find_reported(&text);
            let expected = reference.find_reported(&text);
            assert_eq!(
                (&got.result, got.usage),
                (&expected.result, expected.usage),
                "{length}/{text:?}"
            );
        }
    }
}

#[test]
fn budget_refusal_does_not_invoke_the_block_kernel() {
    let literal = "a".repeat(32);
    for limits in [
        Limits {
            max_match_steps: 1,
            ..Limits::default()
        },
        Limits {
            max_decode_steps: 15,
            ..Limits::default()
        },
    ] {
        let blocked = prepared(&literal, limits, true, ExecutionMode::BulkRequired);
        let reference = prepared(&literal, limits, false, ExecutionMode::Reference);
        let got = blocked.find_reported(&literal);
        let expected = reference.find_reported(&literal);
        assert_eq!((&got.result, got.usage), (&expected.result, expected.usage));
        assert_eq!(got.execution.cpu_block_calls(), 0);
        assert_eq!(got.execution.cpu_block_kernel_id(), None);
    }
    let reference = prepared(&literal, Limits::default(), true, ExecutionMode::Reference);
    assert_eq!(
        reference
            .find_reported(&literal)
            .execution
            .cpu_block_calls(),
        0
    );
    assert!(!CpuBulkOptions::default().allow_blocks);
}
