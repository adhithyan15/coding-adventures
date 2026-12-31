use compute_ir::{
    BufferId, ComputeGraph, ExecutorId, MemoryDomainError, MemoryDomainFootprint, MemoryDomainId,
    OpTiming, PlacedOp, PlacedTensor, PlacementScoreError, Residency, CPU_EXECUTOR,
    WIRE_FORMAT_VERSION,
};
use matrix_ir::{DType, Op, Shape, TensorId};
use std::collections::BTreeMap;

const GPU: ExecutorId = ExecutorId(1);
const OTHER: ExecutorId = ExecutorId(2);
const SHARED: MemoryDomainId = MemoryDomainId(10);
const PRIVATE: MemoryDomainId = MemoryDomainId(20);

fn residency(executor: ExecutorId, buffer: u64) -> Residency {
    Residency {
        executor,
        buffer: BufferId(buffer),
    }
}

fn tensor(id: u32, width: u32, residency: Residency) -> PlacedTensor {
    PlacedTensor {
        id: TensorId(id),
        dtype: DType::F32,
        shape: Shape::from(&[width]),
        residency,
    }
}

fn empty_graph(ops: Vec<PlacedOp>) -> ComputeGraph {
    ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: Vec::new(),
        outputs: Vec::new(),
        constants: Vec::new(),
        ops,
        tensors: Vec::new(),
    }
}

fn alloc(residency: Residency, bytes: u64) -> PlacedOp {
    PlacedOp::Alloc { residency, bytes }
}

fn negate(input: u32, output: u32, executor: ExecutorId) -> PlacedOp {
    PlacedOp::Compute {
        op: Op::Neg {
            input: TensorId(input),
            output: TensorId(output),
        },
        executor,
        timing: OpTiming { estimated_ns: 1 },
    }
}

#[test]
fn overlap_exceeds_a_shared_budget_although_each_executor_fits() {
    let host = residency(CPU_EXECUTOR, 0);
    let device = residency(GPU, 0);
    let input = tensor(0, 16, host);
    let output = tensor(0, 16, device);
    let mut graph = empty_graph(vec![
        alloc(device, 64),
        PlacedOp::Transfer {
            tensor: TensorId(0),
            src: host,
            dst: device,
            bytes: 64,
            timing: OpTiming { estimated_ns: 7 },
        },
        PlacedOp::Free { residency: host },
    ]);
    graph.inputs = vec![input.clone()];
    graph.outputs = vec![output];
    graph.tensors = vec![input];
    let separated = graph
        .placement_score_with_domains(&BTreeMap::from([(CPU_EXECUTOR, SHARED), (GPU, PRIVATE)]))
        .unwrap();
    separated
        .check_budgets(&BTreeMap::from([(SHARED, 64), (PRIVATE, 64)]))
        .unwrap();

    let shared = graph
        .placement_score_with_domains(&BTreeMap::from([(CPU_EXECUTOR, SHARED), (GPU, SHARED)]))
        .unwrap();
    assert_eq!(shared.placement, graph.placement_score().unwrap());
    assert_eq!(shared.placement.transfers.bytes, 64);
    // Distinct executors' buffer zero values remain two distinct allocations.
    assert_eq!(
        shared.domains[&SHARED],
        MemoryDomainFootprint {
            ingress_bytes: 64,
            peak_live_bytes: 128,
            peak_at_op: Some(0),
            end_live_bytes: 64,
        }
    );
    assert!(matches!(
        shared.check_budgets(&BTreeMap::from([(SHARED, 127)])),
        Err(MemoryDomainError::BudgetExceeded {
            domain: SHARED,
            required_peak_bytes: 128,
            available_bytes: 127
        })
    ));
    shared
        .check_budgets(&BTreeMap::from([(SHARED, 128)]))
        .unwrap();
}

#[test]
fn staggered_executor_peaks_fit_the_same_domain() {
    let x = tensor(0, 8, residency(CPU_EXECUTOR, 0));
    let y = tensor(1, 8, residency(GPU, 0));
    let cpu_result = tensor(2, 8, residency(CPU_EXECUTOR, 1));
    let gpu_result = tensor(3, 8, residency(GPU, 1));
    let mut graph = empty_graph(vec![
        alloc(cpu_result.residency, 32),
        negate(0, 2, CPU_EXECUTOR),
        PlacedOp::Free {
            residency: x.residency,
        },
        PlacedOp::Free {
            residency: cpu_result.residency,
        },
        alloc(gpu_result.residency, 32),
        negate(1, 3, GPU),
        PlacedOp::Free {
            residency: y.residency,
        },
    ]);
    graph.inputs = vec![x.clone(), y.clone()];
    graph.outputs = vec![gpu_result.clone()];
    graph.tensors = vec![x, y, cpu_result, gpu_result];
    let scored = graph
        .placement_score_with_domains(&BTreeMap::from([(CPU_EXECUTOR, SHARED), (GPU, SHARED)]))
        .unwrap();
    assert_eq!(
        scored
            .placement
            .executors
            .values()
            .map(|s| s.peak_live_bytes)
            .sum::<u64>(),
        128
    );
    assert_eq!(
        scored.domains[&SHARED],
        MemoryDomainFootprint {
            ingress_bytes: 64,
            peak_live_bytes: 96,
            peak_at_op: Some(0),
            end_live_bytes: 32,
        }
    );
    scored
        .check_budgets(&BTreeMap::from([(SHARED, 96)]))
        .unwrap();
}

#[test]
fn alias_ingress_unmapped_executors_and_unused_domains_are_distinct() {
    let cpu = residency(CPU_EXECUTOR, 0);
    let a = tensor(0, 8, cpu);
    let alias = tensor(1, 8, cpu);
    let untracked = residency(OTHER, 0);
    let mut graph = empty_graph(vec![
        alloc(untracked, 1_024),
        PlacedOp::Free {
            residency: untracked,
        },
    ]);
    graph.inputs = vec![a.clone(), alias.clone()];
    graph.outputs = vec![a.clone(), alias.clone()];
    graph.tensors = vec![a, alias];

    let scored = graph
        .placement_score_with_domains(&BTreeMap::from([(CPU_EXECUTOR, SHARED), (GPU, PRIVATE)]))
        .unwrap();
    assert_eq!(scored.placement.executors[&OTHER].peak_live_bytes, 1_024);
    assert_eq!(
        scored.domains[&SHARED],
        MemoryDomainFootprint {
            ingress_bytes: 32,
            peak_live_bytes: 32,
            peak_at_op: None,
            end_live_bytes: 32,
        }
    );
    assert_eq!(scored.domains[&PRIVATE], MemoryDomainFootprint::default());
    let empty = graph
        .placement_score_with_domains(&BTreeMap::new())
        .unwrap();
    assert!(empty.domains.is_empty());
    assert_eq!(empty.placement, scored.placement);

    scored
        .check_budgets(&BTreeMap::from([(PRIVATE, 0)]))
        .unwrap();
    let unknown = MemoryDomainId(99);
    assert!(matches!(
        scored.check_budgets(&BTreeMap::from([(SHARED, 0), (unknown, 0)])),
        Err(MemoryDomainError::UnknownDomain { domain }) if domain == unknown
    ));
}

#[test]
fn closed_reporting_range_rejects_combined_overflow() {
    let cpu = residency(CPU_EXECUTOR, 0);
    let gpu = residency(GPU, 0);
    let mut graph = empty_graph(vec![alloc(cpu, u64::MAX - 1), alloc(gpu, 1)]);
    let membership = BTreeMap::from([(CPU_EXECUTOR, SHARED), (GPU, SHARED)]);
    let exact = graph.placement_score_with_domains(&membership).unwrap();
    assert_eq!(exact.domains[&SHARED].peak_live_bytes, u64::MAX);
    exact
        .check_budgets(&BTreeMap::from([(SHARED, u64::MAX)]))
        .unwrap();

    graph.ops[0] = alloc(cpu, u64::MAX);
    assert!(graph.placement_score().is_ok());
    assert!(matches!(
        graph.placement_score_with_domains(&membership),
        Err(MemoryDomainError::LiveBytesOverflow {
            domain: SHARED,
            peak_at_op: Some(1)
        })
    ));

    graph.ops[1] = alloc(cpu, 1);
    assert!(matches!(
        graph.placement_score_with_domains(&membership),
        Err(MemoryDomainError::Placement(
            PlacementScoreError::InvalidGraph(_)
        ))
    ));
}

#[test]
fn generated_domain_footprints_agree_with_an_independent_live_set_rescan() {
    let devices = [CPU_EXECUTOR, GPU, OTHER];
    let mut seed = 0x9147_bfd9u32;
    let mut next = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed >> 16
    };
    for n in 0..384 {
        let membership = if n % 2 == 0 {
            BTreeMap::from([(CPU_EXECUTOR, SHARED), (GPU, SHARED), (OTHER, PRIVATE)])
        } else {
            BTreeMap::from([(CPU_EXECUTOR, SHARED), (OTHER, SHARED)])
        };
        let mut live: Vec<(Residency, u64)> = Vec::new();
        let mut ops = Vec::new();
        let mut expected: BTreeMap<MemoryDomainId, MemoryDomainFootprint> = membership
            .values()
            .map(|&domain| (domain, MemoryDomainFootprint::default()))
            .collect();
        for index in 0..32 {
            let res = residency(devices[(next() % 3) as usize], u64::from(next() % 5));
            if let Some(old) = live.iter().position(|(at, _)| *at == res) {
                live.swap_remove(old);
                ops.push(PlacedOp::Free { residency: res });
            } else {
                let bytes = u64::from(next() % 513);
                live.push((res, bytes));
                ops.push(alloc(res, bytes));
            }
            for (&domain, footprint) in &mut expected {
                let scanned = live
                    .iter()
                    .filter(|(r, _)| membership.get(&r.executor) == Some(&domain))
                    .map(|(_, bytes)| bytes)
                    .sum();
                footprint.end_live_bytes = scanned;
                if scanned > footprint.peak_live_bytes {
                    footprint.peak_live_bytes = scanned;
                    footprint.peak_at_op = Some(index);
                }
            }
        }
        let graph = empty_graph(ops);
        let scored = graph.placement_score_with_domains(&membership).unwrap();
        assert_eq!(scored.domains, expected);
        assert_eq!(scored.placement, graph.placement_score().unwrap());
        let exact = expected
            .iter()
            .map(|(&domain, record)| (domain, record.peak_live_bytes))
            .collect();
        scored.check_budgets(&exact).unwrap();
    }
}
