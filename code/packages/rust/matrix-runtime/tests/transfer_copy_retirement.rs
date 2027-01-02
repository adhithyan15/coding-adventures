use compute_ir::{ExecutorId, PlacedOp};
use matrix_ir::{DType, Graph, GraphBuilder, Shape};
use matrix_runtime::{BackendProfile, MemoryPlanError, Runtime, CPU_EXECUTOR};
use std::collections::HashMap;

fn profile(kind: &str, ops: u32, gflops: u32) -> BackendProfile {
    BackendProfile {
        kind: kind.to_owned(),
        supported_ops: ops,
        supported_dtypes: 0x0f,
        gflops_f32: gflops,
        gflops_f64: gflops,
        gflops_u8: 0,
        gflops_i32: 0,
        host_to_device_bw: 10,
        device_to_host_bw: 10,
        device_internal_bw: 10,
        launch_overhead_ns: 0,
        transport_latency_ns: 0,
        on_device_mib: 8,
        max_tensor_rank: 4,
        max_dim: u32::MAX,
    }
}

fn split_runtime() -> (Runtime, ExecutorId) {
    split_runtime_with_limit(u32::MAX)
}

fn split_runtime_with_limit(max_dim: u32) -> (Runtime, ExecutorId) {
    let mut runtime = Runtime::new(profile("cpu", 1 << 7, 40));
    let mut gpu = profile("gpu", (1 << 0) | (1 << 1), 40);
    gpu.max_dim = max_dim;
    let accelerator = runtime.register("gpu", gpu);
    (runtime, accelerator)
}

fn alternating_graph(dtype: DType, width: u32, export_input: bool) -> Graph {
    alternating_shape(dtype, Shape::from(&[width]), export_input)
}

fn alternating_shape(dtype: DType, shape: Shape, export_input: bool) -> Graph {
    let mut builder = GraphBuilder::new();
    let input = builder.input(dtype, shape);
    let negative = builder.neg(&input);
    let doubled = builder.add(&input, &input);
    let absolute = builder.abs(&input);
    builder.output(&negative);
    builder.output(&doubled);
    builder.output(&absolute);
    if export_input {
        builder.output(&input);
        builder.output(&input);
    }
    builder.build().unwrap()
}

#[test]
fn a_same_placement_retry_fits_after_each_copy_has_completed() {
    let (runtime, accelerator) = split_runtime();
    for width in [1, 9, 1024, 262_144] {
        let graph = alternating_graph(DType::F32, width, false);
        let bytes = u64::from(width) * 4;
        let caps = HashMap::from([(CPU_EXECUTOR, 2 * bytes), (accelerator, 3 * bytes)]);
        let ordinary = runtime.plan(&graph).unwrap();
        assert!(matches!(
            runtime.plan_with_memory_budget(&graph, &caps),
            Err(MemoryPlanError::BudgetExceeded { .. })
        ));
        let retired = runtime
            .plan_with_memory_budget_and_copy_retirement(&graph, &caps)
            .unwrap();
        let score = retired.placement_score().unwrap();
        assert_eq!(score.executors[&CPU_EXECUTOR].peak_live_bytes, 2 * bytes);
        assert_eq!(score.executors[&accelerator].peak_live_bytes, 3 * bytes);
        assert_eq!(retired.outputs, ordinary.outputs);
        let mut expected = Vec::new();
        for op in ordinary.ops {
            expected.push(op.clone());
            if let PlacedOp::Transfer { src, .. } = op {
                expected.push(PlacedOp::Free { residency: src });
            }
        }
        assert_eq!(retired.ops, expected);

        let insufficient = HashMap::from([(CPU_EXECUTOR, 2 * bytes), (accelerator, 3 * bytes - 1)]);
        let original_error = runtime
            .plan_with_memory_budget(&graph, &insufficient)
            .unwrap_err();
        let retained_error = runtime
            .plan_with_memory_budget_and_copy_retirement(&graph, &insufficient)
            .unwrap_err();
        assert_eq!(format!("{original_error:?}"), format!("{retained_error:?}"));
    }
}

#[test]
fn an_admitted_legacy_fallback_takes_precedence() {
    let mut runtime = Runtime::new(profile("cpu", u32::MAX, 1));
    let accelerator = runtime.register("gpu", profile("gpu", u32::MAX, 1000));
    let graph = alternating_graph(DType::F32, 16, false);
    let ordinary = runtime.plan(&graph).unwrap();
    assert!(ordinary.ops.iter().any(PlacedOp::is_transfer));
    let caps = HashMap::from([(CPU_EXECUTOR, 256), (accelerator, 127)]);
    let legacy = runtime.plan_with_memory_budget(&graph, &caps).unwrap();
    assert!(legacy.ops.iter().all(|op| !op.is_transfer()));
    assert_eq!(
        runtime
            .plan_with_memory_budget_and_copy_retirement(&graph, &caps)
            .unwrap(),
        legacy
    );
    assert_eq!(
        runtime
            .plan_with_memory_budget_and_copy_retirement(&graph, &HashMap::new())
            .unwrap(),
        ordinary
    );
}

#[test]
fn exported_inputs_and_other_storage_profiles_keep_the_original_refusal() {
    let (runtime, accelerator) = split_runtime();
    for (dtype, export_input, bytes) in [(DType::F32, true, 64), (DType::F64, false, 128)] {
        let graph = alternating_graph(dtype, 16, export_input);
        let caps = HashMap::from([(CPU_EXECUTOR, 2 * bytes), (accelerator, 3 * bytes)]);
        let original_error = runtime.plan_with_memory_budget(&graph, &caps).unwrap_err();
        let trial = runtime
            .plan_with_memory_budget_and_copy_retirement(&graph, &caps)
            .unwrap_err();
        assert_eq!(format!("{original_error:?}"), format!("{trial:?}"));
    }
}

#[test]
fn generated_extents_keep_the_same_placement_at_inclusive_caps() {
    let (runtime, accelerator) = split_runtime();
    let mut generator = 0x5296_8d31_u32;
    for _ in 0..96 {
        generator ^= generator << 13;
        generator ^= generator >> 17;
        generator ^= generator << 5;
        let width = 1 + generator % 1_048_576;
        let bytes = u64::from(width) * 4;
        let graph = alternating_graph(DType::F32, width, false);
        let fits = HashMap::from([(CPU_EXECUTOR, 2 * bytes), (accelerator, 3 * bytes)]);
        let candidate = runtime
            .plan_with_memory_budget_and_copy_retirement(&graph, &fits)
            .unwrap();
        let ordinary = runtime.plan(&graph).unwrap();
        let score = candidate.placement_score().unwrap();
        assert_eq!(candidate.outputs, ordinary.outputs);
        assert_eq!(
            score.transfers,
            ordinary.placement_score().unwrap().transfers
        );

        for (executor, limit) in fits {
            let mut below = HashMap::from([(CPU_EXECUTOR, 2 * bytes), (accelerator, 3 * bytes)]);
            below.insert(executor, limit - 1);
            assert!(matches!(
                runtime.plan_with_memory_budget_and_copy_retirement(&graph, &below),
                Err(MemoryPlanError::BudgetExceeded { .. })
            ));
        }
    }
}

#[test]
fn equal_byte_shapes_respect_the_metal_axis_limit_on_retry() {
    let (runtime, accelerator) = split_runtime_with_limit(65_535);
    let bytes = 1 << 20;
    let caps = HashMap::from([(CPU_EXECUTOR, 2 * bytes), (accelerator, 3 * bytes)]);
    let oversized = alternating_graph(DType::F32, 262_144, false);
    let original = runtime
        .plan_with_memory_budget(&oversized, &caps)
        .unwrap_err();
    let retired = runtime
        .plan_with_memory_budget_and_copy_retirement(&oversized, &caps)
        .unwrap_err();
    assert_eq!(format!("{original:?}"), format!("{retired:?}"));

    let tiled = alternating_shape(DType::F32, Shape::from(&[512, 512]), false);
    let accepted = runtime
        .plan_with_memory_budget_and_copy_retirement(&tiled, &caps)
        .unwrap();
    let score = accepted.placement_score().unwrap();
    assert_eq!(score.executors[&CPU_EXECUTOR].peak_live_bytes, 2 * bytes);
    assert_eq!(score.executors[&accelerator].peak_live_bytes, 3 * bytes);
}

#[test]
fn retry_checks_compute_results_even_when_transfer_shapes_fit() {
    let mut runtime = Runtime::new(profile("cpu", 1 << 7, 40));
    let mut gpu = profile("gpu", (1 << 0) | (1 << 0x11), 40);
    gpu.max_tensor_rank = 1;
    let accelerator = runtime.register("gpu", gpu);

    let mut builder = GraphBuilder::new();
    let input = builder.input(DType::F32, Shape::from(&[4]));
    let negative = builder.neg(&input);
    let doubled = builder.add(&input, &input);
    let reshaped = builder.reshape(&input, Shape::from(&[2, 2]));
    builder.output(&negative);
    builder.output(&doubled);
    builder.output(&reshaped);
    let graph = builder.build().unwrap();

    let caps = HashMap::from([(CPU_EXECUTOR, 32), (accelerator, 48)]);
    let original = runtime.plan_with_memory_budget(&graph, &caps).unwrap_err();
    let retired = runtime
        .plan_with_memory_budget_and_copy_retirement(&graph, &caps)
        .unwrap_err();
    assert_eq!(format!("{original:?}"), format!("{retired:?}"));
}
