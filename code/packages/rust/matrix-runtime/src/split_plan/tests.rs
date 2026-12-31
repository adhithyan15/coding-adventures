use super::*;
use compute_ir::Residency;
use executor_protocol::BackendProfile;
use matrix_ir::{GraphBuilder, Shape};
use std::collections::BTreeMap;

const GPU: ExecutorId = ExecutorId(1);

#[derive(Debug, PartialEq, Eq)]
struct Metrics {
    serial_ns: u64,
    peaks: BTreeMap<ExecutorId, u64>,
    copies: usize,
    payload_bytes: u64,
}

fn audit(graph: &Graph, plan: &ComputeGraph) -> Metrics {
    let mut live: BTreeMap<(ExecutorId, u64), u64> = BTreeMap::new();
    let mut bindings = HashMap::new();
    let mut peaks: BTreeMap<ExecutorId, u64> = BTreeMap::new();
    let mut compute = graph.ops.iter();
    let mut serial_ns = 0u128;
    let mut payload_bytes = 0u128;
    let mut copies = 0;
    let key = |r: Residency| (r.executor, r.buffer.0);
    let rescan = |live: &BTreeMap<(ExecutorId, u64), u64>,
                  peaks: &mut BTreeMap<ExecutorId, u64>| {
        for id in [CPU_EXECUTOR, GPU] {
            let active: Vec<u64> = live
                .iter()
                .filter(|((device, _), _)| *device == id)
                .map(|(_, &bytes)| bytes)
                .collect();
            if !active.is_empty() {
                let sum: u64 = active.into_iter().sum();
                let peak = peaks.entry(id).or_default();
                *peak = (*peak).max(sum);
            }
        }
    };
    for (original, placed) in graph.inputs.iter().zip(&plan.inputs) {
        assert_eq!(original.id, placed.id);
        assert_eq!(original.shape, placed.shape);
        assert_eq!(original.dtype, placed.dtype);
        let bytes = original.shape.byte_size(original.dtype).unwrap();
        assert_eq!(placed.residency.executor, CPU_EXECUTOR);
        assert!(live.insert(key(placed.residency), bytes).is_none());
        bindings.insert(placed.id, placed.residency);
    }
    assert!(plan.constants.is_empty());
    rescan(&live, &mut peaks);
    for event in &plan.ops {
        match event {
            PlacedOp::Alloc { residency, bytes } => {
                assert!(live.insert(key(*residency), *bytes).is_none());
            }
            PlacedOp::Free { residency } => {
                assert!(live.remove(&key(*residency)).is_some());
                bindings.retain(|_, located| located != residency);
            }
            PlacedOp::Transfer {
                tensor,
                src,
                dst,
                bytes,
                timing,
            } => {
                assert_eq!(bindings[tensor], *src);
                assert_ne!(src.executor, dst.executor);
                assert_eq!(live[&key(*src)], *bytes);
                assert_eq!(live[&key(*dst)], *bytes);
                bindings.insert(*tensor, *dst);
                copies += 1;
                payload_bytes += u128::from(*bytes);
                serial_ns += u128::from(timing.estimated_ns);
            }
            PlacedOp::Compute {
                op,
                executor,
                timing,
            } => {
                assert_eq!(Some(op), compute.next());
                for input in op.inputs() {
                    let at = bindings[&input];
                    assert_eq!(at.executor, *executor);
                    assert!(live.contains_key(&key(at)));
                }
                let at = plan.tensors[op.output().0 as usize].residency;
                assert_eq!(at.executor, *executor);
                assert!(live.contains_key(&key(at)));
                bindings.insert(op.output(), at);
                serial_ns += u128::from(timing.estimated_ns);
            }
        }
        rescan(&live, &mut peaks);
    }
    assert!(compute.next().is_none());
    assert_eq!(plan.outputs.len(), graph.outputs.len());
    for (output, &id) in plan.outputs.iter().zip(&graph.outputs) {
        let original = graph.tensor(id).unwrap();
        assert_eq!(
            (output.id, output.dtype, &output.shape),
            (id, original.dtype, &original.shape)
        );
        assert_eq!(output.residency, bindings[&id]);
        assert_eq!(
            live[&key(output.residency)],
            original.shape.byte_size(original.dtype).unwrap()
        );
    }
    Metrics {
        serial_ns: serial_ns.try_into().unwrap(),
        peaks,
        copies,
        payload_bytes: payload_bytes.try_into().unwrap(),
    }
}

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
        max_dim: 65535,
    }
}

fn registry(launch: u32, bandwidth: u32) -> Registry {
    let (mut registry, _) = Registry::with_cpu(profile("cpu", 40, 0, bandwidth));
    let id = registry.register(
        "fake accelerator".into(),
        profile("fake accelerator", 5000, launch, bandwidth),
    );
    assert_eq!(id, GPU);
    registry
}

fn fork_join(width: u32) -> Graph {
    let mut g = GraphBuilder::new();
    let shape = Shape::from(&[width, width]);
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

fn generated_graph(seed: u64) -> Graph {
    let mut state = seed * 17 + 1;
    let mut sample = move |limit: usize| {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((state >> 32) as usize) % limit
    };
    let mut g = GraphBuilder::new();
    let width = (1 + sample(4) as u32) * 16;
    let shape = Shape::from(&[width, width]);
    let mut values: Vec<_> = (0..3).map(|_| g.input(DType::F32, shape.clone())).collect();
    for _ in 0..3 + sample(4) {
        let x = sample(values.len());
        let y = sample(values.len());
        let value = match sample(5) {
            0 | 1 | 2 => g.matmul(&values[x], &values[y]),
            3 => g.neg(&values[x]),
            _ => g.add(&values[x], &values[y]),
        };
        values.push(value);
    }
    g.output(values.last().unwrap());
    g.output(&values[values.len() - 2]);
    g.build().unwrap()
}

fn visit_assignments(
    prefix: &mut Vec<ExecutorId>,
    count: usize,
    f: &mut impl FnMut(&[ExecutorId]),
) {
    if prefix.len() == count {
        f(prefix);
        return;
    }
    for id in [CPU_EXECUTOR, GPU] {
        prefix.push(id);
        visit_assignments(prefix, count, f);
        prefix.pop();
    }
}

fn label_sequence(placed: &ComputeGraph) -> Vec<ExecutorId> {
    placed
        .ops
        .iter()
        .filter_map(|op| match op {
            PlacedOp::Compute { executor, .. } => Some(*executor),
            _ => None,
        })
        .collect()
}

fn check_score(graph: &Graph, candidate: &ComputeGraph, metrics: &Metrics) {
    let score = check_candidate(graph, candidate).unwrap();
    assert_eq!(score.serial_estimated_ns, Some(metrics.serial_ns));
    assert_eq!(score.transfers.count, metrics.copies);
    assert_eq!(score.transfers.bytes, metrics.payload_bytes);
    assert_eq!(score.executors.len(), metrics.peaks.len());
    for (&executor, &peak) in &metrics.peaks {
        assert_eq!(score.executors[&executor].peak_live_bytes, peak);
    }
}

#[test]
fn shaped_search_matches_independent_recursive_oracle() {
    let mut candidate_count = 0;
    let mut first_improvement = None;
    let mut admitted = 0;
    let mut refusals = 0;
    for seed in 0..128u64 {
        let graph = generated_graph(seed);
        let registry = registry(25 + (seed as u32 * 13) % 1500, 2 + (seed as u32 * 7) % 45);
        let ordinary = plan(&graph, &registry).unwrap();
        let ordinary_metrics = audit(&graph, &ordinary);
        let caps = if seed % 3 == 0 {
            HashMap::from([
                (CPU_EXECUTOR, 24_576 + (seed * 4_093) % 155_648),
                (GPU, 4_096 + (seed * 4_069) % 57_344),
            ])
        } else {
            HashMap::new()
        };
        let admissible = |metrics: &Metrics| {
            for (&id, &peak) in &metrics.peaks {
                if caps.get(&id).is_some_and(|&cap| peak > cap) {
                    return false;
                }
            }
            true
        };
        let mut optimum = admissible(&ordinary_metrics).then_some(ordinary_metrics.serial_ns);
        visit_assignments(&mut Vec::new(), graph.ops.len(), &mut |assignment| {
            candidate_count += 1;
            let placed = emit_fixed_placement(&graph, &registry, assignment).unwrap();
            assert_eq!(label_sequence(&placed), assignment);
            let checked = audit(&graph, &placed);
            check_score(&graph, &placed, &checked);
            if admissible(&checked) {
                optimum =
                    Some(optimum.map_or(checked.serial_ns, |prior| prior.min(checked.serial_ns)));
            }
        });
        match (optimum, plan_split(&graph, &registry, GPU, &caps)) {
            (None, Err(SplitPlanError::NoPlacementFits { .. })) => refusals += 1,
            (Some(optimum), Ok(best)) => {
                admitted += 1;
                let checked = audit(&graph, best.plan());
                check_score(&graph, best.plan(), &checked);
                assert_eq!(best.score().serial_estimated_ns, Some(optimum));
                assert!(admissible(&checked));
                if admissible(&ordinary_metrics) {
                    if optimum == ordinary_metrics.serial_ns {
                        assert!(best.uses_ordinary_plan());
                        assert_eq!(best.plan(), &ordinary);
                    } else {
                        first_improvement.get_or_insert((
                            seed,
                            ordinary_metrics.serial_ns,
                            optimum,
                        ));
                    }
                }
            }
            (optimum, unexpected) => {
                panic!("seed {seed}, oracle {optimum:?}, search {unexpected:?}")
            }
        }
    }
    assert_eq!((candidate_count, admitted, refusals), (3856, 121, 7));
    assert_eq!(first_improvement, Some((5, 1285, 1003)));
}

#[test]
fn alternating_fanout_recopies_latest_binding_and_results_use_final_recipient() {
    let graph = fork_join(8);
    let inventory = registry(15, 17);
    let fork = graph.ops[0].output();
    let candidate = emit_fixed_placement(
        &graph,
        &inventory,
        &[CPU_EXECUTOR, GPU, CPU_EXECUTOR, CPU_EXECUTOR, GPU],
    )
    .unwrap();
    let copies: Vec<_> = candidate
        .ops
        .iter()
        .filter_map(|op| match op {
            PlacedOp::Transfer {
                tensor,
                src,
                dst,
                bytes,
                ..
            } if *tensor == fork => Some((src.executor, dst.executor, *bytes)),
            _ => None,
        })
        .collect();
    assert_eq!(copies, [(CPU_EXECUTOR, GPU, 256), (GPU, CPU_EXECUTOR, 256)]);
    let metrics = audit(&graph, &candidate);
    assert_eq!(metrics.copies, 4);
    check_score(&graph, &candidate, &metrics);

    let mut moved = emit_fixed_placement(
        &graph,
        &inventory,
        &[CPU_EXECUTOR, GPU, CPU_EXECUTOR, GPU, CPU_EXECUTOR],
    )
    .unwrap();
    let retained = graph.ops[1].output();
    assert_eq!(moved.outputs[2].id, retained);
    assert_eq!(moved.outputs[2].residency.executor, CPU_EXECUTOR);
    check_score(&graph, &moved, &audit(&graph, &moved));
    moved.outputs[2].residency = moved.tensors[retained.0 as usize].residency;
    assert!(matches!(
        check_candidate(&graph, &moved),
        Err(SplitPlanError::LayoutMismatch | SplitPlanError::InvalidPlan(_))
    ));
}

#[test]
fn rejects_mismatched_operation_and_output_layout() {
    let graph = fork_join(8);
    let inventory = registry(15, 17);
    let good = plan_split(&graph, &inventory, GPU, &HashMap::new())
        .unwrap()
        .into_plan();

    let mut wrong = good.clone();
    wrong.outputs.swap(0, 2);
    assert!(matches!(
        check_candidate(&graph, &wrong),
        Err(SplitPlanError::LayoutMismatch)
    ));

    let mut wrong = good;
    let join = wrong
        .ops
        .iter_mut()
        .rev()
        .find_map(|event| match event {
            PlacedOp::Compute {
                op: Op::Add { lhs, rhs, .. },
                ..
            } => Some((lhs, rhs)),
            _ => None,
        })
        .unwrap();
    std::mem::swap(join.0, join.1);
    assert!(matches!(
        check_candidate(&graph, &wrong),
        Err(SplitPlanError::LayoutMismatch)
    ));
}
