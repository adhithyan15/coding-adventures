use compute_ir::{ExecutorId, PlacedOp};
use matrix_ir::{DType, Graph, GraphBuilder, Shape};
use matrix_runtime::{BackendProfile, Runtime, SplitPlanError, CPU_EXECUTOR};
use std::collections::HashMap;

const GPU: ExecutorId = ExecutorId(1);

fn profile(kind: &str, throughput: u32, launch: u32, bandwidth: u32) -> BackendProfile {
    BackendProfile {
        kind: kind.into(),
        supported_ops: u32::MAX,
        supported_dtypes: 1 << DType::F32.wire_tag(),
        gflops_f32: throughput,
        gflops_f64: 0,
        gflops_u8: 0,
        gflops_i32: 0,
        host_to_device_bw: bandwidth,
        device_to_host_bw: bandwidth,
        device_internal_bw: bandwidth,
        launch_overhead_ns: launch,
        transport_latency_ns: 0,
        on_device_mib: 0,
        max_tensor_rank: 4,
        max_dim: 65_535,
    }
}

fn runtime(launch: u32, bandwidth: u32) -> Runtime {
    let mut rt = Runtime::new(profile("cpu", 40, 0, bandwidth));
    assert_eq!(
        rt.register("gpu", profile("gpu", 5000, launch, bandwidth)),
        GPU
    );
    rt
}

fn fork_join() -> Graph {
    let mut g = GraphBuilder::new();
    let shape = Shape::from(&[64, 64]);
    let x = g.input(DType::F32, shape.clone());
    let y = g.input(DType::F32, shape.clone());
    let independent = g.input(DType::F32, shape);
    let fork = g.neg(&x);
    let left = g.matmul(&fork, &y);
    let side = g.neg(&independent);
    let right = g.matmul(&fork, &fork);
    let join = g.add(&left, &right);
    for value in [&join, &side, &left, &x] {
        g.output(value);
    }
    g.build().unwrap()
}

#[test]
fn noncontiguous_split_keeps_exact_ordinary_plan_on_tie() {
    let rt = runtime(700, 20);
    let graph = fork_join();
    let ordinary = rt.plan(&graph).unwrap();
    let selected = rt.plan_split(&graph, GPU, &HashMap::new()).unwrap();
    assert_eq!(selected.plan(), &ordinary);
    assert!(selected.uses_ordinary_plan());
    assert_eq!(selected.score(), &ordinary.placement_score().unwrap());
    assert_eq!(selected.score().serial_estimated_ns, Some(4_150));
    assert_eq!(selected.score().transfers.count, 2);
    assert_eq!(selected.score().transfers.bytes, 32_768);
    let executors: Vec<_> = selected
        .plan()
        .ops
        .iter()
        .filter_map(|event| match event {
            PlacedOp::Compute { executor, .. } => Some(*executor),
            _ => None,
        })
        .collect();
    assert_eq!(executors, [CPU_EXECUTOR, GPU, CPU_EXECUTOR, GPU, GPU]);
    let outputs: Vec<_> = selected
        .plan()
        .outputs
        .iter()
        .map(|out| (out.id, out.residency.executor))
        .collect();
    assert_eq!(
        outputs,
        graph
            .outputs
            .iter()
            .copied()
            .zip([GPU, CPU_EXECUTOR, GPU, CPU_EXECUTOR])
            .collect::<Vec<_>>()
    );
}

#[test]
fn inclusive_caps_and_refusal_apply_to_emitted_buffers() {
    let rt = runtime(700, 20);
    let mut g = GraphBuilder::new();
    let x = g.input(DType::F32, Shape::from(&[64, 64]));
    let y = g.input(DType::F32, Shape::from(&[64, 64]));
    let out = g.matmul(&x, &y);
    g.output(&out);
    let graph = g.build().unwrap();
    let admitted = rt
        .plan_split(&graph, GPU, &HashMap::from([(GPU, 49_152)]))
        .unwrap();
    assert_eq!(admitted.plan().outputs[0].residency.executor, GPU);
    assert_eq!(admitted.score().executors[&GPU].peak_live_bytes, 49_152);
    let cpu = rt
        .plan_split(&graph, GPU, &HashMap::from([(GPU, 49_151)]))
        .unwrap();
    assert_eq!(cpu.plan().outputs[0].residency.executor, CPU_EXECUTOR);
    assert_eq!(cpu.score().executors[&CPU_EXECUTOR].peak_live_bytes, 49_152);
    assert!(!cpu.uses_ordinary_plan());

    assert!(matches!(
        rt.plan_split(
            &graph,
            GPU,
            &HashMap::from([(GPU, 49_151), (CPU_EXECUTOR, 49_151)])
        ),
        Err(SplitPlanError::NoPlacementFits {
            available_bytes: 49_151,
            required_peak_bytes: 49_152,
            ..
        })
    ));
}

#[test]
fn rejects_a_ninth_flexible_operator() {
    let rt = runtime(700, 20);
    let mut g = GraphBuilder::new();
    let mut x = g.input(DType::F32, Shape::from(&[2]));
    for _ in 0..9 {
        x = g.neg(&x);
    }
    g.output(&x);
    let graph = g.build().unwrap();
    assert!(matches!(
        rt.plan_split(&graph, GPU, &HashMap::new()),
        Err(SplitPlanError::TooManyChoices {
            actual: 9,
            maximum: 8
        })
    ));
}
