use compute_ir::{ComputeGraph, ExecutorId, PlacedOp};
use matrix_ir::{DType, Graph, GraphBuilder, Shape};
use matrix_runtime::{BackendProfile, MemoryPlanError, Runtime, CPU_EXECUTOR};
use std::collections::HashMap;

fn profile(kind: &str, compute_rate: u32) -> BackendProfile {
    BackendProfile {
        kind: kind.into(),
        supported_ops: u32::MAX,
        supported_dtypes: 0x0f,
        gflops_f32: compute_rate,
        gflops_f64: compute_rate,
        gflops_u8: compute_rate,
        gflops_i32: compute_rate,
        host_to_device_bw: 10_000,
        device_to_host_bw: 10_000,
        device_internal_bw: 10_000,
        launch_overhead_ns: 0,
        transport_latency_ns: 0,
        on_device_mib: 4_096,
        max_tensor_rank: 16,
        max_dim: u32::MAX,
    }
}

fn neg_chain(words: u32, steps: usize) -> Graph {
    let mut builder = GraphBuilder::new();
    let mut signal = builder.input(DType::F32, Shape::from(&[words]));
    for _ in 0..steps {
        signal = builder.neg(&signal);
    }
    builder.output(&signal);
    builder.build().unwrap()
}

fn compute_executors(plan: &ComputeGraph) -> Vec<ExecutorId> {
    plan.ops
        .iter()
        .filter_map(|op| match op {
            PlacedOp::Compute { executor, .. } => Some(*executor),
            _ => None,
        })
        .collect()
}

// Recompute a device's total from all live allocation records at each step.
// The small fixtures deliberately permit this simple non-incremental oracle.
fn peak_bytes(plan: &ComputeGraph, device: ExecutorId) -> u64 {
    let mut sizes = HashMap::new();
    for input in plan
        .inputs
        .iter()
        .filter(|input| input.residency.executor == device)
    {
        sizes.insert(input.residency, input.shape.byte_size(input.dtype).unwrap());
    }
    for literal in plan
        .constants
        .iter()
        .filter(|literal| literal.residency.executor == device)
    {
        sizes.insert(literal.residency, literal.bytes.len() as u64);
    }
    let mut peak: u64 = sizes.values().sum();
    for op in &plan.ops {
        match op {
            PlacedOp::Alloc { residency, bytes } if residency.executor == device => {
                assert!(sizes.insert(*residency, *bytes).is_none());
            }
            PlacedOp::Free { residency } if residency.executor == device => {
                assert!(sizes.remove(residency).is_some());
            }
            _ => {}
        }
        peak = peak.max(sizes.values().sum());
    }
    peak
}

#[test]
fn normal_cost_order_is_preserved_when_hot_graph_fits() {
    let graph = neg_chain(16, 4);
    let mut runtime = Runtime::new(profile("cpu", 1));
    let gpu = runtime.register("accelerator", profile("accelerator", 1_000));
    let normal = runtime.plan(&graph).unwrap();
    assert_eq!(compute_executors(&normal), [gpu; 4]);
    assert_eq!(peak_bytes(&normal, gpu), 128);
    assert_eq!(peak_bytes(&normal, CPU_EXECUTOR), 64);

    let equal = HashMap::from([(gpu, 128), (CPU_EXECUTOR, 64)]);
    assert_eq!(
        runtime.plan_with_memory_budget(&graph, &equal).unwrap(),
        normal
    );
    assert_eq!(
        matrix_runtime::plan_with_memory_budget(&graph, runtime.registry(), &equal).unwrap(),
        normal
    );
    assert_eq!(
        runtime
            .plan_with_memory_budget(&graph, &HashMap::new())
            .unwrap(),
        normal
    );
}

#[test]
fn failed_limits_fall_back_to_cpu_without_changing_registry() {
    let graph = neg_chain(16, 4);
    let mut runtime = Runtime::new(profile("cpu", 1));
    let gpu = runtime.register("accelerator", profile("accelerator", 1_000));
    let chosen = runtime
        .plan_with_memory_budget(&graph, &HashMap::from([(gpu, 127), (CPU_EXECUTOR, 128)]))
        .unwrap();
    assert_eq!(compute_executors(&chosen), [CPU_EXECUTOR; 4]);
    assert!(chosen.ops.iter().all(|op| !op.is_transfer()));
    assert_eq!(peak_bytes(&chosen, CPU_EXECUTOR), 128);
    chosen.validate().unwrap();
    assert!(runtime.executors().iter().all(|e| e.healthy));

    let error = runtime
        .plan_with_memory_budget(&graph, &HashMap::from([(gpu, 127), (CPU_EXECUTOR, 127)]))
        .unwrap_err();
    assert!(matches!(error, MemoryPlanError::BudgetExceeded {
        executor, required_peak_bytes: 128, available_bytes: 127
    } if executor == gpu));
    assert_eq!(compute_executors(&runtime.plan(&graph).unwrap()), [gpu; 4]);

    runtime.set_healthy(gpu, false);
    let unavailable = runtime
        .plan_with_memory_budget(
            &graph,
            &HashMap::from([(gpu, u64::MAX), (CPU_EXECUTOR, 128)]),
        )
        .unwrap();
    assert_eq!(unavailable, chosen);
}

#[test]
fn replan_considers_other_healthy_accelerators_and_preserves_cpu_ingress() {
    let graph = neg_chain(16, 2);
    let mut runtime = Runtime::new(profile("cpu", 1));
    let preferred = runtime.register("heddle", profile("heddle", 1_000));
    let mut alternate_profile = profile("alternate", 1_000);
    alternate_profile.launch_overhead_ns = 1;
    let alternate = runtime.register("alternate", alternate_profile);
    assert_eq!(
        compute_executors(&runtime.plan(&graph).unwrap()),
        [preferred; 2]
    );
    let chosen = runtime
        .plan_with_memory_budget(&graph, &HashMap::from([(preferred, 0), (alternate, 128)]))
        .unwrap();
    assert_eq!(compute_executors(&chosen), [alternate; 2]);
    assert_eq!(chosen.outputs[0].residency.executor, alternate);

    let error = runtime
        .plan_with_memory_budget(&graph, &HashMap::from([(CPU_EXECUTOR, 63)]))
        .unwrap_err();
    assert!(matches!(
        error,
        MemoryPlanError::BudgetExceeded {
            executor: CPU_EXECUTOR,
            required_peak_bytes: 64,
            available_bytes: 63
        }
    ));
}

#[test]
fn cpu_can_serve_ingress_with_no_room_for_cpu_compute() {
    let graph = neg_chain(16, 3);
    let mut runtime = Runtime::new(profile("cpu", 1_000));
    let mut costly = profile("accelerator", 1);
    costly.launch_overhead_ns = 100;
    let gpu = runtime.register("accelerator", costly);
    assert_eq!(
        compute_executors(&runtime.plan(&graph).unwrap()),
        [CPU_EXECUTOR; 3]
    );
    let chosen = runtime
        .plan_with_memory_budget(&graph, &HashMap::from([(CPU_EXECUTOR, 64), (gpu, 128)]))
        .unwrap();
    assert_eq!(chosen.inputs[0].residency.executor, CPU_EXECUTOR);
    assert_eq!(compute_executors(&chosen), [gpu; 3]);
    assert_eq!(peak_bytes(&chosen, CPU_EXECUTOR), 64);
}

#[test]
fn cpu_fallback_recovers_when_transferred_birth_buffer_remains_live() {
    let mut builder = GraphBuilder::new();
    let x = builder.input(DType::F32, Shape::from(&[16]));
    let a = builder.neg(&x);
    let b = builder.tanh(&a);
    let c = builder.tanh(&b);
    builder.output(&c);
    let graph = builder.build().unwrap();

    let mut runtime = Runtime::new(profile("cpu", 1));
    let mut device = profile("accelerator", 1_000);
    device.supported_ops = 1 << graph.ops[0].wire_tag();
    let gpu = runtime.register("accelerator", device);
    let mixed = runtime.plan(&graph).unwrap();
    assert_eq!(compute_executors(&mixed), [gpu, CPU_EXECUTOR, CPU_EXECUTOR]);
    assert_eq!(peak_bytes(&mixed, CPU_EXECUTOR), 192);
    let exact = HashMap::from([(CPU_EXECUTOR, 192), (gpu, 128)]);
    assert_eq!(
        runtime.plan_with_memory_budget(&graph, &exact).unwrap(),
        mixed
    );

    // An incorrect ledger dropping the input's CPU birth buffer at Transfer
    // would admit the mixed plan with 128. Current emission keeps it live.
    let budget = HashMap::from([(CPU_EXECUTOR, 128), (gpu, 128)]);
    let chosen = runtime.plan_with_memory_budget(&graph, &budget).unwrap();
    assert_eq!(compute_executors(&chosen), [CPU_EXECUTOR; 3]);
    assert_eq!(peak_bytes(&chosen, CPU_EXECUTOR), 128);
}

#[test]
fn zero_extents_fit_zero_but_a_literal_and_output_still_overlap() {
    let runtime = Runtime::new(profile("cpu", 1));
    let zero = neg_chain(0, 3);
    let no_bytes = HashMap::from([(CPU_EXECUTOR, 0)]);
    assert_eq!(
        runtime.plan_with_memory_budget(&zero, &no_bytes).unwrap(),
        runtime.plan(&zero).unwrap()
    );

    let mut builder = GraphBuilder::new();
    let literal = builder.constant(DType::F32, Shape::from(&[1]), 7.0f32.to_le_bytes().to_vec());
    builder.output(&literal);
    let graph = builder.build().unwrap();
    let selected = runtime
        .plan_with_memory_budget(&graph, &HashMap::from([(CPU_EXECUTOR, 8)]))
        .unwrap();
    assert_eq!(peak_bytes(&selected, CPU_EXECUTOR), 8);
    assert!(matches!(
        runtime.plan_with_memory_budget(&graph, &HashMap::from([(CPU_EXECUTOR, 7)])),
        Err(MemoryPlanError::BudgetExceeded {
            executor: CPU_EXECUTOR,
            required_peak_bytes: 8,
            available_bytes: 7
        })
    ));
}

#[test]
fn tensor_byte_and_live_sum_overflow_are_typed() {
    let runtime = Runtime::new(profile("cpu", 1));
    let unconstrained_number = HashMap::from([(CPU_EXECUTOR, u64::MAX)]);
    let mut builder = GraphBuilder::new();
    let scalar = builder.input(DType::F32, Shape::from(&[1, 1]));
    let enormous = builder.broadcast(&scalar, Shape::from(&[u32::MAX, u32::MAX]));
    builder.output(&enormous);
    let graph = builder.build().unwrap();
    assert!(matches!(
        runtime.plan_with_memory_budget(&graph, &unconstrained_number),
        Err(MemoryPlanError::TensorBytesOverflow { tensor }) if tensor == enormous.id
    ));

    let mut builder = GraphBuilder::new();
    let left = builder.input(DType::U8, Shape::from(&[u32::MAX, u32::MAX]));
    let right = builder.input(DType::U8, Shape::from(&[3, u32::MAX]));
    builder.output(&left);
    builder.output(&right);
    let graph = builder.build().unwrap();
    assert!(matches!(
        runtime.plan_with_memory_budget(&graph, &unconstrained_number),
        Err(MemoryPlanError::LiveBytesOverflow {
            executor: CPU_EXECUTOR
        })
    ));
}

#[test]
fn mismatched_ingress_metadata_cannot_describe_a_smaller_allocation() {
    let runtime = Runtime::new(profile("cpu", 1));
    let mut graph = neg_chain(16, 1);
    graph.inputs[0].shape = Shape::from(&[0]);
    graph.validate().unwrap();
    assert!(matches!(
        runtime.plan_with_memory_budget(&graph, &HashMap::from([(CPU_EXECUTOR, 64)])),
        Err(MemoryPlanError::IngressMetadataMismatch { tensor }) if tensor == graph.inputs[0].id
    ));

    let mut builder = GraphBuilder::new();
    let constant = builder.constant(DType::F32, Shape::from(&[1]), 7.0f32.to_le_bytes().to_vec());
    builder.output(&constant);
    let mut graph = builder.build().unwrap();
    graph.constants[0].tensor.id = matrix_ir::TensorId(u32::MAX);
    assert!(matches!(
        runtime.plan_with_memory_budget(&graph, &HashMap::from([(CPU_EXECUTOR, 8)])),
        Err(MemoryPlanError::IngressMetadataMismatch { tensor }) if tensor.0 == u32::MAX
    ));
}

#[test]
fn deterministic_generated_chains_verify_live_peak_and_inclusive_limit() {
    let mut runtime = Runtime::new(profile("cpu", 1));
    let gpu = runtime.register("accelerator", profile("accelerator", 1_000));
    for words in 1..=16 {
        for depth in 1..=16 {
            let graph = neg_chain(words, depth);
            let ordinary = runtime.plan(&graph).unwrap();
            let peak = peak_bytes(&ordinary, gpu);
            assert_eq!(peak, u64::from(words) * 8);
            assert_eq!(
                runtime
                    .plan_with_memory_budget(&graph, &HashMap::from([(gpu, peak)]))
                    .unwrap(),
                ordinary
            );
            let selected = runtime
                .plan_with_memory_budget(&graph, &HashMap::from([(gpu, peak - 1)]))
                .unwrap();
            assert_eq!(compute_executors(&selected), vec![CPU_EXECUTOR; depth]);
            selected.validate().unwrap();
        }
    }
}
