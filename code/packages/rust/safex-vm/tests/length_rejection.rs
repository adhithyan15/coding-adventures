//! Outcome-only observations identify the work of their own query.
use safex_vm::{
    CheckedPattern, CpuBulkOptions, ExecutionBackend, ExecutionMode, Extent, Ir, Limits, PlanLimits,
};

fn prepared(limits: Limits, blocks: bool) -> CheckedPattern {
    let mut ir = Ir::new();
    let root = ir.literal(&"a".repeat(32));
    let mut p = CheckedPattern::compile(&ir.finish(root, Extent::WholeText), limits).unwrap();
    p.prepare_bulk_plan(PlanLimits::default()).unwrap();
    p.set_cpu_bulk_options(CpuBulkOptions {
        allow_blocks: blocks,
    });
    p.set_execution_mode(ExecutionMode::BulkRequired).unwrap();
    p
}

#[test]
fn a_length_rejection_has_no_fabricated_kernel_or_scalar_receipt() {
    for blocks in [false, true] {
        let p = prepared(Limits::default(), blocks);
        for text in [
            "a".repeat(31),
            "a".repeat(33),
            format!("{}🙂", "a".repeat(16)),
        ] {
            let observed = p.find_observed(&text);
            let reported = p.find_reported(&text);
            assert_eq!(observed.result, reported.result);
            assert_eq!(observed.result.unwrap(), None);
            assert_eq!(observed.execution.backend(), Some(ExecutionBackend::Bulk));
            assert!(observed.execution.bulk_length_rejected());
            assert_eq!(observed.execution.cpu_block_calls(), 0);
            assert_eq!(observed.execution.cpu_block_kernel_id(), None);
            assert_eq!(observed.execution.bulk_scalar_tests(), 0);
            assert!(!reported.execution.bulk_length_rejected());
            assert!(reported.usage.decode_steps > 0);
            assert_eq!(p.find(&text), reported.result);
            assert_eq!(p.is_match(&text), p.is_match_reported(&text).result);
            let boolean = p.is_match_observed(&text);
            assert_eq!(boolean.result, Ok(false));
            assert!(boolean.execution.bulk_length_rejected());
        }
        // Equal byte length is necessary, not sufficient. This input has one
        // fewer scalar; it must keep the existing metered mismatch path.
        let text = format!("{}é{}", "a".repeat(14), "a".repeat(16));
        assert_eq!(text.len(), 32);
        let got = p.find_observed(&text);
        assert_eq!(got.result, p.find_reported(&text).result);
        assert!(!got.execution.bulk_length_rejected());
    }
}

#[test]
fn missing_upper_bound_proofs_preserve_the_existing_first_failure() {
    let text = "a".repeat(33);
    for (limits, reject) in [
        (
            Limits {
                max_match_steps: 0,
                ..Limits::default()
            },
            false,
        ),
        (
            Limits {
                max_match_steps: 33,
                ..Limits::default()
            },
            false,
        ),
        (
            Limits {
                max_match_steps: 34,
                ..Limits::default()
            },
            false,
        ),
        (
            Limits {
                max_match_steps: 35,
                ..Limits::default()
            },
            true,
        ),
        (
            Limits {
                max_decode_steps: 31,
                ..Limits::default()
            },
            false,
        ),
        (
            Limits {
                max_decode_steps: 32,
                ..Limits::default()
            },
            true,
        ),
        (
            Limits {
                max_live_threads: 0,
                ..Limits::default()
            },
            false,
        ),
        (
            Limits {
                max_input_bytes: 32,
                ..Limits::default()
            },
            false,
        ),
        (
            Limits {
                max_result_bytes: 0,
                ..Limits::default()
            },
            true,
        ),
    ] {
        let p = prepared(limits, true);
        let got = p.find_observed(&text);
        assert_eq!(got.result, p.find_reported(&text).result, "{limits:?}");
        assert_eq!(got.execution.bulk_length_rejected(), reject, "{limits:?}");
        assert_eq!(p.find(&text), got.result);
        assert_eq!(p.is_match(&text), p.is_match_reported(&text).result);
        if limits.max_input_bytes < text.len() {
            assert_eq!(got.execution.backend(), None);
        }
    }
}

#[test]
fn explicit_reference_and_preparation_alone_keep_reference_execution() {
    let text = "a".repeat(33);
    let mut ir = Ir::new();
    let root = ir.literal(&"a".repeat(32));
    let mut p =
        CheckedPattern::compile(&ir.finish(root, Extent::WholeText), Limits::default()).unwrap();
    for prepared in [false, true] {
        if prepared {
            p.prepare_bulk_plan(PlanLimits::default()).unwrap();
        }
        let got = p.find_observed(&text);
        assert_eq!(got.result, p.find_reported(&text).result);
        assert_eq!(got.execution.backend(), Some(ExecutionBackend::Reference));
        assert!(!got.execution.bulk_length_rejected());
    }
    p.set_execution_mode(ExecutionMode::Auto).unwrap();
    assert!(p.find_observed(&text).execution.bulk_length_rejected());
    p.set_execution_mode(ExecutionMode::Reference).unwrap();
    let got = p.find_observed(&text);
    assert_eq!(got.execution.backend(), Some(ExecutionBackend::Reference));
    assert!(!got.execution.bulk_length_rejected());
}
