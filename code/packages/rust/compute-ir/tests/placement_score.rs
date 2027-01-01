use compute_ir::{
    BufferId, ComputeGraph, ExecutorId, OpTiming, PlacedConstant, PlacedOp, PlacedTensor,
    PlacementScoreError, Residency, CPU_EXECUTOR, WIRE_FORMAT_VERSION,
};
use matrix_ir::{DType, Op, Shape, TensorId};

const GPU: ExecutorId = ExecutorId(1);
const WIDTH: u32 = 8;
const BYTES: u64 = 32;

fn r(executor: ExecutorId, buffer: u64) -> Residency {
    Residency {
        executor,
        buffer: BufferId(buffer),
    }
}

fn tensor(id: u32, residency: Residency) -> PlacedTensor {
    PlacedTensor {
        id: TensorId(id),
        dtype: DType::F32,
        shape: Shape::from(&[WIDTH]),
        residency,
    }
}

fn alloc(residency: Residency) -> PlacedOp {
    PlacedOp::Alloc {
        residency,
        bytes: BYTES,
    }
}

fn neg(input: u32, output: u32) -> Op {
    Op::Neg {
        input: TensorId(input),
        output: TensorId(output),
    }
}

fn add(a: u32, b: u32, output: u32) -> Op {
    Op::Add {
        lhs: TensorId(a),
        rhs: TensorId(b),
        output: TensorId(output),
    }
}

fn compute(op: Op, executor: ExecutorId, estimated_ns: u64) -> PlacedOp {
    PlacedOp::Compute {
        op,
        executor,
        timing: OpTiming { estimated_ns },
    }
}

fn transfer(tensor: u32, src: Residency, dst: Residency, estimated_ns: u64) -> PlacedOp {
    PlacedOp::Transfer {
        tensor: TensorId(tensor),
        src,
        dst,
        bytes: BYTES,
        timing: OpTiming { estimated_ns },
    }
}

fn fanout_plan() -> ComputeGraph {
    let x = r(CPU_EXECUTOR, 0);
    let y = r(CPU_EXECUTOR, 1);
    let a = r(CPU_EXECUTOR, 2);
    let copy_a = r(GPU, 0);
    let b = r(GPU, 1);
    let c = r(GPU, 2);
    let d = r(CPU_EXECUTOR, 3);
    let copy_b = r(CPU_EXECUTOR, 4);
    let e = r(CPU_EXECUTOR, 5);
    let tensors = vec![
        tensor(0, x),
        tensor(1, y),
        tensor(2, a),
        tensor(3, b),
        tensor(4, c),
        tensor(5, d),
        tensor(6, e),
    ];
    ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: tensors[..2].to_vec(),
        outputs: vec![tensors[4].clone(), tensors[6].clone()],
        constants: Vec::new(),
        ops: vec![
            alloc(a),
            compute(neg(0, 2), CPU_EXECUTOR, 7),
            PlacedOp::Free { residency: x },
            alloc(copy_a),
            transfer(2, a, copy_a, 11),
            alloc(b),
            compute(neg(2, 3), GPU, 13),
            alloc(c),
            compute(neg(2, 4), GPU, 2),
            PlacedOp::Free { residency: copy_a },
            alloc(d),
            compute(neg(1, 5), CPU_EXECUTOR, 17),
            PlacedOp::Free { residency: y },
            alloc(copy_b),
            transfer(3, b, copy_b, 5),
            alloc(e),
            compute(add(3, 5, 6), CPU_EXECUTOR, 19),
            PlacedOp::Free { residency: copy_b },
            PlacedOp::Free { residency: d },
        ],
        tensors,
    }
}

#[test]
fn mixed_score_keeps_copy_overlap_and_follows_the_copied_dependency() {
    let plan = fanout_plan();
    plan.validate().unwrap();
    let score = plan.placement_score().unwrap();
    assert_eq!(score.serial_estimated_ns, Some(74));
    assert_eq!(score.compute_estimated_ns, 58);
    assert_eq!(score.transfers.estimated_ns, 16);
    assert_eq!(score.transfers.bytes, 64);
    assert_eq!(score.transfers.count, 2);
    assert_eq!(score.routes[&(CPU_EXECUTOR, GPU)].bytes, 32);
    assert_eq!(score.routes[&(GPU, CPU_EXECUTOR)].estimated_ns, 5);
    assert_eq!(score.critical_path_estimated_ns, Some(55));
    assert_eq!(score.critical_path, [1, 4, 6, 14, 16]);
    assert_eq!(score.executors[&CPU_EXECUTOR].ingress_bytes, 64);
    assert_eq!(score.executors[&CPU_EXECUTOR].peak_live_bytes, 128);
    assert_eq!(score.executors[&CPU_EXECUTOR].peak_at_op, Some(15));
    assert_eq!(score.executors[&CPU_EXECUTOR].end_live_bytes, 64);
    assert_eq!(score.executors[&GPU].peak_live_bytes, 96);
    assert_eq!(score.executors[&GPU].peak_at_op, Some(7));
    assert_eq!(score.executors[&GPU].end_live_bytes, 64);
    assert_eq!(score.op_estimates_ns[15], None);
    assert_eq!(score.op_estimates_ns[14], Some(5));
}

#[test]
fn fanout_branch_does_not_depend_on_its_preceding_sibling() {
    for alternative_cost in 0..=64 {
        let mut plan = fanout_plan();
        let PlacedOp::Compute { timing, .. } = &mut plan.ops[8] else {
            unreachable!();
        };
        timing.estimated_ns = alternative_cost;
        let score = plan.placement_score().unwrap();
        assert_eq!(score.serial_estimated_ns, Some(72 + alternative_cost));
        assert_eq!(
            score.critical_path_estimated_ns,
            Some(55.max(18 + alternative_cost))
        );
        let expected: &[usize] = if 18 + alternative_cost < 55 {
            &[1, 4, 6, 14, 16]
        } else {
            &[1, 4, 8]
        };
        assert_eq!(score.critical_path, expected);
        assert_eq!(score.executors[&CPU_EXECUTOR].peak_live_bytes, 128);
        assert_eq!(score.op_estimates_ns[8], Some(alternative_cost));
    }
}

#[test]
fn readiness_follows_physical_aliases() {
    let shared = r(CPU_EXECUTOR, 0);
    let output = r(CPU_EXECUTOR, 1);
    let tensors = vec![tensor(0, shared), tensor(1, shared), tensor(2, output)];
    let plan = ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: tensors[..1].to_vec(),
        outputs: vec![tensors[2].clone()],
        constants: Vec::new(),
        ops: vec![
            compute(neg(0, 1), CPU_EXECUTOR, 13),
            alloc(output),
            compute(neg(0, 2), CPU_EXECUTOR, 5),
        ],
        tensors,
    };
    let score = plan.placement_score().unwrap();
    assert_eq!(score.critical_path_estimated_ns, Some(18));
    assert_eq!(score.critical_path, [0, 2]);
}

#[test]
fn aliases_and_literal_replicas_have_physical_ingress_extents() {
    let shared = r(CPU_EXECUTOR, 0);
    let second_copy = r(GPU, 0);
    let tensors = vec![tensor(0, shared), tensor(1, shared), tensor(2, second_copy)];
    let literal = |residency| PlacedConstant {
        tensor: TensorId(2),
        bytes: vec![0; BYTES as usize],
        residency,
    };
    let mut plan = ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: tensors[..2].to_vec(),
        outputs: vec![tensors[1].clone()],
        constants: vec![literal(shared), literal(second_copy)],
        ops: Vec::new(),
        tensors,
    };
    let score = plan.placement_score().unwrap();
    assert_eq!(score.executors[&CPU_EXECUTOR].ingress_bytes, 32);
    assert_eq!(score.executors[&GPU].ingress_bytes, 32);
    assert_eq!(score.executors[&CPU_EXECUTOR].peak_at_op, None);

    plan.inputs[1].shape = Shape::from(&[4]);
    plan.tensors[1].shape = Shape::from(&[4]);
    plan.outputs[0].shape = Shape::from(&[4]);
    assert!(matches!(
        plan.placement_score(),
        Err(PlacementScoreError::IngressAliasExtent { residency, first_bytes: 32, declared_bytes: 16 })
            if residency == shared
    ));
}

#[test]
fn allocation_cannot_replace_a_live_literal_replica() {
    let cpu = r(CPU_EXECUTOR, 0);
    let gpu = r(GPU, 0);
    let tensors = vec![tensor(0, gpu)];
    let plan = ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: Vec::new(),
        outputs: tensors.clone(),
        constants: [cpu, gpu]
            .map(|residency| PlacedConstant {
                tensor: TensorId(0),
                bytes: vec![0; BYTES as usize],
                residency,
            })
            .to_vec(),
        ops: vec![alloc(cpu)],
        tensors,
    };
    assert!(matches!(
        plan.placement_score(),
        Err(PlacementScoreError::AllocationState { residency, op_index: 0, expected_live: false })
            if residency == cpu
    ));
}

#[test]
fn zero_timing_is_distinct_from_absent_estimates() {
    let input = tensor(0, r(CPU_EXECUTOR, 0));
    let output = tensor(1, r(CPU_EXECUTOR, 1));
    let mut plan = ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: vec![input.clone()],
        outputs: vec![input.clone()],
        constants: Vec::new(),
        ops: vec![
            alloc(output.residency),
            PlacedOp::Free {
                residency: output.residency,
            },
        ],
        tensors: vec![input, output.clone()],
    };
    let score = plan.placement_score().unwrap();
    assert_eq!(score.op_estimates_ns, [None, None]);
    assert_eq!(score.serial_estimated_ns, None);
    assert_eq!(score.critical_path_estimated_ns, None);
    assert!(score.critical_path.is_empty());

    plan.ops[1] = compute(neg(0, 1), CPU_EXECUTOR, 0);
    plan.outputs[0] = output;
    let score = plan.placement_score().unwrap();
    assert_eq!(score.op_estimates_ns, [None, Some(0)]);
    assert_eq!(score.serial_estimated_ns, Some(0));
    assert_eq!(score.critical_path_estimated_ns, Some(0));
    assert_eq!(score.critical_path, [1]);
}

#[test]
fn typed_failures_for_wrong_extents_and_overflow() {
    let mut graph = fanout_plan();
    let PlacedOp::Transfer { bytes, .. } = &mut graph.ops[4] else {
        unreachable!();
    };
    *bytes = 8;
    assert!(matches!(
        graph.placement_score(),
        Err(PlacementScoreError::TransferExtent {
            op_index: 4,
            expected_bytes: 32,
            declared_bytes: 8
        })
    ));

    let mut graph = fanout_plan();
    let PlacedOp::Alloc { bytes, .. } = &mut graph.ops[3] else {
        unreachable!();
    };
    *bytes = 28;
    assert!(matches!(
        graph.placement_score(),
        Err(PlacementScoreError::BufferExtent {
            op_index: 4,
            required_bytes: 32,
            allocated_bytes: 28,
            ..
        })
    ));

    let mut graph = fanout_plan();
    let PlacedOp::Compute { timing, .. } = &mut graph.ops[1] else {
        unreachable!();
    };
    timing.estimated_ns = u64::MAX;
    assert!(matches!(
        graph.placement_score(),
        Err(PlacementScoreError::Overflow { .. })
    ));

    let mut graph = fanout_plan();
    graph.inputs[0].shape = Shape::from(&[1]);
    assert!(matches!(
        graph.placement_score(),
        Err(PlacementScoreError::IngressMetadata {
            tensor: TensorId(0)
        })
    ));
}

fn generated_dag(edges: &[(u32, u32, u64)]) -> ComputeGraph {
    let tensors = (0..edges.len() as u32 + 1)
        .map(|id| tensor(id, r(CPU_EXECUTOR, u64::from(id))))
        .collect::<Vec<_>>();
    let mut ops = Vec::new();
    for (i, &(a, b, cost)) in edges.iter().enumerate() {
        let out = i as u32 + 1;
        ops.push(alloc(tensors[out as usize].residency));
        ops.push(compute(add(a, b, out), CPU_EXECUTOR, cost));
    }
    ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: tensors[..1].to_vec(),
        outputs: tensors[tensors.len() - 1..].to_vec(),
        constants: Vec::new(),
        ops,
        tensors,
    }
}

// Enumerate every upstream path from the logical DAG without consulting
// the placed plan, its operation indices, or a computed readiness table.
fn enumerate_path_costs(node: u32, edges: &[(u32, u32, u64)]) -> Vec<u64> {
    if node == 0 {
        return vec![0];
    }
    let (a, b, cost) = edges[(node - 1) as usize];
    [a, b]
        .into_iter()
        .flat_map(|parent| enumerate_path_costs(parent, edges))
        .map(|prefix| prefix + cost)
        .collect()
}

#[test]
fn generated_dags_agree_with_exhaustive_path_oracle() {
    let mut rng = 0x2293_f01du32;
    let mut next = || {
        rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        rng >> 16
    };
    for number in 1..=256 {
        let n = 1 + number % 8;
        let edges = (1..=n)
            .map(|node| (next() % node, next() % node, u64::from(next() % 31)))
            .collect::<Vec<_>>();
        let score = generated_dag(&edges).placement_score().unwrap();
        let oracle = (1..=n)
            .flat_map(|node| enumerate_path_costs(node, &edges))
            .max();
        assert_eq!(score.critical_path_estimated_ns, oracle);
        let path_cost: u64 = score.critical_path.iter().map(|i| edges[i / 2].2).sum();
        assert_eq!(Some(path_cost), oracle);
        assert_eq!(
            score.serial_estimated_ns,
            Some(edges.iter().map(|edge| edge.2).sum())
        );
        assert_eq!(
            score.executors[&CPU_EXECUTOR].peak_live_bytes,
            BYTES * u64::from(n + 1)
        );
    }
}
