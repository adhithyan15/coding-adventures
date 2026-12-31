use compute_ir::{ComputeGraph, ExecutorId, PlacedOp};
use matrix_ir::{DType, Graph, GraphBuilder, Shape};
use matrix_runtime::{
    choose_observed_placement, BackendProfile, ObservedCandidate, ObservedOp,
    ObservedPlacementError, PlacementCandidate, PlacementCandidateError, Runtime, CPU_EXECUTOR,
};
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
        on_device_mib: 1024,
        max_tensor_rank: 4,
        max_dim: 65_535,
    }
}

fn registry() -> (Runtime, ExecutorId) {
    let mut runtime = Runtime::new(profile("cpu", 1));
    let gpu = runtime.register("gpu", profile("gpu", 1_000));
    (runtime, gpu)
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

fn timed_steps(plan: &ComputeGraph, ns: u64) -> Vec<ObservedOp> {
    plan.ops
        .iter()
        .enumerate()
        .filter(|(_, op)| op.is_compute() || op.is_transfer())
        .map(|(op_index, _)| ObservedOp {
            op_index,
            measured_ns: Some(ns),
        })
        .collect()
}

fn observed<'a>(
    candidate: &'a PlacementCandidate<'a>,
    timings: &'a [ObservedOp],
) -> ObservedCandidate<'a> {
    ObservedCandidate {
        candidate,
        observed_plan: candidate.plan(),
        timings,
    }
}

fn compute_devices(plan: &ComputeGraph) -> Vec<ExecutorId> {
    plan.ops
        .iter()
        .filter_map(|op| match op {
            PlacedOp::Compute { executor, .. } => Some(*executor),
            _ => None,
        })
        .collect()
}

#[test]
fn measured_choice_tests_exact_limits_and_keeps_the_plain_planner() {
    let (runtime, gpu_id) = registry();
    let graph = neg_chain(16, 4);
    let ordinary = runtime.plan(&graph).unwrap();
    let gpu = runtime
        .placement_candidate(&graph, &[CPU_EXECUTOR])
        .unwrap();
    let cpu = runtime.placement_candidate(&graph, &[gpu_id]).unwrap();
    let default = runtime.placement_candidate(&graph, &[]).unwrap();
    assert_eq!(default.plan(), &ordinary);
    assert_eq!(compute_devices(gpu.plan()), [gpu_id; 4]);
    assert_eq!(compute_devices(cpu.plan()), [CPU_EXECUTOR; 4]);

    let mut gpu_times = timed_steps(gpu.plan(), 2);
    gpu_times.reverse();
    let cpu_times = timed_steps(cpu.plan(), 9);
    let candidates = [observed(&gpu, &gpu_times), observed(&cpu, &cpu_times)];
    assert_eq!(gpu_times.len(), 5);
    let fits = HashMap::from([(gpu_id, 128), (CPU_EXECUTOR, 128)]);
    let choice = choose_observed_placement(&candidates, &fits).unwrap();
    assert_eq!((choice.candidate_index, choice.observed_serial_ns), (0, 10));
    assert_eq!(choice.score, gpu.plan().placement_score().unwrap());
    assert_eq!(choice.score.transfers.bytes, 64);

    let low_gpu = HashMap::from([(gpu_id, 127), (CPU_EXECUTOR, 128)]);
    let choice = choose_observed_placement(&candidates, &low_gpu).unwrap();
    assert_eq!((choice.candidate_index, choice.observed_serial_ns), (1, 36));
    assert_eq!(choice.score.executors[&CPU_EXECUTOR].peak_live_bytes, 128);
    assert!(matches!(
        choose_observed_placement(&candidates, &HashMap::from([(gpu_id, 127), (CPU_EXECUTOR, 127)])),
        Err(ObservedPlacementError::NoPlacementFits {
            candidate_index: 0, executor, required_peak_bytes: 128, available_bytes: 127
        }) if executor == gpu_id
    ));
    assert_eq!(runtime.plan(&graph).unwrap(), ordinary);
    assert!(runtime.executors().iter().all(|device| device.healthy));
    assert!(matches!(
        choose_observed_placement(
            &candidates,
            &HashMap::from([(ExecutorId(13), 0), (ExecutorId(7), 0)])
        ),
        Err(ObservedPlacementError::UnknownBudgetExecutor {
            executor: ExecutorId(7)
        })
    ));
}

#[test]
fn first_tie_and_measured_zero_have_precise_meaning() {
    let (runtime, gpu_id) = registry();
    let graph = neg_chain(16, 1);
    let gpu = runtime
        .placement_candidate(&graph, &[CPU_EXECUTOR])
        .unwrap();
    let cpu = runtime.placement_candidate(&graph, &[gpu_id]).unwrap();
    let gpu_times = timed_steps(gpu.plan(), 0);
    let cpu_times = timed_steps(cpu.plan(), 0);
    for candidates in [
        [observed(&cpu, &cpu_times), observed(&gpu, &gpu_times)],
        [observed(&gpu, &gpu_times), observed(&cpu, &cpu_times)],
    ] {
        let choice = choose_observed_placement(&candidates, &HashMap::new()).unwrap();
        assert_eq!((choice.candidate_index, choice.observed_serial_ns), (0, 0));
        assert_eq!(
            choice.score,
            candidates[0].candidate.plan().placement_score().unwrap()
        );
    }

    let passthrough = neg_chain(1, 0);
    let forwarding = runtime.placement_candidate(&passthrough, &[]).unwrap();
    let choice = choose_observed_placement(&[observed(&forwarding, &[])], &HashMap::new()).unwrap();
    assert_eq!(choice.observed_serial_ns, 0);
    assert_eq!(choice.score.serial_estimated_ns, None);
    assert!(matches!(
        choose_observed_placement(&[], &HashMap::new()),
        Err(ObservedPlacementError::EmptyCandidates)
    ));
}

#[test]
fn observation_rejects_stale_wrong_missing_duplicate_and_unmeasured_events() {
    let (runtime, _) = registry();
    let graph = neg_chain(16, 2);
    let candidate = runtime.placement_candidate(&graph, &[]).unwrap();
    let full = timed_steps(candidate.plan(), 3);
    let choose =
        |timings| choose_observed_placement(&[observed(&candidate, timings)], &HashMap::new());

    let mut stale = candidate.plan().clone();
    let PlacedOp::Compute { timing, .. } = stale.ops.iter_mut().find(|op| op.is_compute()).unwrap()
    else {
        unreachable!()
    };
    timing.estimated_ns += 1;
    assert!(matches!(
        choose_observed_placement(
            &[ObservedCandidate {
                candidate: &candidate,
                observed_plan: &stale,
                timings: &full
            }],
            &HashMap::new()
        ),
        Err(ObservedPlacementError::ObservedPlanMismatch { candidate_index: 0 })
    ));
    assert!(matches!(
        choose(&full[1..]),
        Err(ObservedPlacementError::MissingObservation { candidate_index: 0, op_index })
            if op_index == full[0].op_index
    ));
    let mut duplicate = full.clone();
    duplicate.push(full[0]);
    assert!(matches!(
        choose(&duplicate),
        Err(ObservedPlacementError::DuplicateObservation { candidate_index: 0, op_index })
            if op_index == full[0].op_index
    ));
    let mut unmeasured = full.clone();
    unmeasured[0].measured_ns = None;
    assert!(matches!(
        choose(&unmeasured),
        Err(ObservedPlacementError::UnmeasuredObservation { candidate_index: 0, op_index })
            if op_index == full[0].op_index
    ));
    let free = candidate
        .plan()
        .ops
        .iter()
        .position(|op| matches!(op, PlacedOp::Free { .. }))
        .unwrap();
    for index in [0, free, usize::MAX] {
        let invalid = [ObservedOp {
            op_index: index,
            measured_ns: Some(0),
        }];
        assert!(matches!(
            choose_observed_placement(&[observed(&candidate, &invalid)], &HashMap::new()),
            Err(ObservedPlacementError::UnexpectedObservation { candidate_index: 0, op_index })
                if op_index == index
        ));
    }
    let mut overflowing = full.clone();
    overflowing[0].measured_ns = Some(u64::MAX);
    assert!(matches!(
        choose(&overflowing),
        Err(ObservedPlacementError::ObservationOverflow { candidate_index: 0 })
    ));

    // A rejected budget cannot hide an incomplete comparison record.
    assert!(matches!(
        choose_observed_placement(
            &[observed(&candidate, &[])],
            &HashMap::from([(CPU_EXECUTOR, 0)])
        ),
        Err(ObservedPlacementError::MissingObservation {
            candidate_index: 0,
            ..
        })
    ));
}

fn literal_graph(value: f32) -> Graph {
    let mut builder = GraphBuilder::new();
    let x = builder.input(DType::F32, Shape::from(&[1]));
    let bias = builder.constant(DType::F32, Shape::from(&[1]), value.to_le_bytes().to_vec());
    let sum = builder.add(&x, &bias);
    builder.output(&sum);
    builder.output(&x);
    builder.build().unwrap()
}

#[test]
fn exact_workload_and_shared_inventory_are_required() {
    let (runtime, gpu_id) = registry();
    let (different_inventory, _) = registry();
    let workload = literal_graph(-0.0);
    let equal_copy = workload.clone();
    let wrong_literal = literal_graph(0.0);
    let mut wrong_order = workload.clone();
    wrong_order.outputs.reverse();
    let reference = runtime.placement_candidate(&workload, &[]).unwrap();
    let reference_times = timed_steps(reference.plan(), 3);
    let first = observed(&reference, &reference_times);
    let equal = runtime.placement_candidate(&equal_copy, &[gpu_id]).unwrap();
    let equal_times = timed_steps(equal.plan(), 0);
    let choice =
        choose_observed_placement(&[first, observed(&equal, &equal_times)], &HashMap::new())
            .unwrap();
    assert_eq!(choice.candidate_index, 1);

    for wrong in [&wrong_literal, &wrong_order] {
        let different = runtime.placement_candidate(wrong, &[]).unwrap();
        let times = timed_steps(different.plan(), 0);
        assert!(matches!(
            choose_observed_placement(&[first, observed(&different, &times)], &HashMap::new()),
            Err(ObservedPlacementError::WorkloadMismatch { candidate_index: 1 })
        ));
    }
    let foreign = different_inventory
        .placement_candidate(&workload, &[])
        .unwrap();
    assert_eq!(foreign.plan(), reference.plan());
    assert!(matches!(
        choose_observed_placement(
            &[first, observed(&foreign, &reference_times)],
            &HashMap::new()
        ),
        Err(ObservedPlacementError::InventoryMismatch { candidate_index: 1 })
    ));
}

#[test]
fn candidate_preflight_preserves_inventory_health_and_rejects_bad_definitions() {
    let (mut runtime, gpu_id) = registry();
    let graph = neg_chain(16, 1);
    let unknown = ExecutorId(34);
    assert!(matches!(
        runtime.placement_candidate(&graph, &[unknown]),
        Err(PlacementCandidateError::UnknownExecutor { executor }) if executor == unknown
    ));
    runtime.set_healthy(gpu_id, false);
    assert!(runtime
        .placement_candidate(&graph, &[CPU_EXECUTOR])
        .is_err());
    let cpu = runtime.placement_candidate(&graph, &[]).unwrap();
    assert_eq!(compute_devices(cpu.plan()), [CPU_EXECUTOR]);

    let mut malformed = literal_graph(1.0);
    malformed.constants[0].tensor.id = matrix_ir::TensorId(u32::MAX);
    assert!(matches!(
        runtime.placement_candidate(&malformed, &[]),
        Err(PlacementCandidateError::InvalidTensorDefinition { tensor }) if tensor.0 == u32::MAX
    ));
    let mut malformed = graph.clone();
    malformed.ops.push(malformed.ops[0].clone());
    assert!(matches!(
        runtime.placement_candidate(&malformed, &[]),
        Err(PlacementCandidateError::InvalidTensorDefinition { .. })
    ));
}

#[test]
fn generated_choices_match_a_separate_closed_form_budget_and_sum_oracle() {
    let (runtime, gpu_id) = registry();
    for words in 1..=12u32 {
        for depth in 1..=6usize {
            let graph = neg_chain(words, depth);
            let gpu = runtime
                .placement_candidate(&graph, &[CPU_EXECUTOR])
                .unwrap();
            let cpu = runtime.placement_candidate(&graph, &[gpu_id]).unwrap();
            let extent = u64::from(words) * 4;
            for variation in 0..16u64 {
                let gpu_ns = (variation * 3 + u64::from(words)) % 7;
                let cpu_ns = (variation * 5 + depth as u64) % 7;
                let gpu_times = timed_steps(gpu.plan(), gpu_ns);
                let cpu_times = timed_steps(cpu.plan(), cpu_ns);
                let gpu_limit = extent * 2 - (variation & 1);
                let cpu_limit = extent * 2 - ((variation >> 1) & 1);
                let (candidate_order, expected_scores) = if variation & 4 == 0 {
                    (
                        [observed(&gpu, &gpu_times), observed(&cpu, &cpu_times)],
                        [
                            (
                                gpu_limit >= 2 * extent && cpu_limit >= extent,
                                gpu_ns * (depth as u64 + 1),
                            ),
                            (cpu_limit >= 2 * extent, cpu_ns * depth as u64),
                        ],
                    )
                } else {
                    (
                        [observed(&cpu, &cpu_times), observed(&gpu, &gpu_times)],
                        [
                            (cpu_limit >= 2 * extent, cpu_ns * depth as u64),
                            (
                                gpu_limit >= 2 * extent && cpu_limit >= extent,
                                gpu_ns * (depth as u64 + 1),
                            ),
                        ],
                    )
                };
                let expected = expected_scores
                    .iter()
                    .enumerate()
                    .filter(|(_, (feasible, _))| *feasible)
                    .map(|(index, (_, ns))| (*ns, index))
                    .min();
                let budgets = HashMap::from([(CPU_EXECUTOR, cpu_limit), (gpu_id, gpu_limit)]);
                let result = choose_observed_placement(&candidate_order, &budgets);
                match expected {
                    Some((ns, index)) => {
                        let actual = result.unwrap();
                        assert_eq!(
                            (actual.observed_serial_ns, actual.candidate_index),
                            (ns, index)
                        );
                    }
                    None => assert!(matches!(
                        result,
                        Err(ObservedPlacementError::NoPlacementFits { .. })
                    )),
                }
            }
        }
    }
}
