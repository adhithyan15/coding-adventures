use compute_ir::{
    BufferId, ComputeGraph, ExecutorId, OpTiming, PlacedConstant, PlacedOp, PlacedTensor,
    Residency, WIRE_FORMAT_VERSION,
};
use matrix_ir::{DType, Op, Shape, TensorId};
use matrix_runtime::{placed_buffer_usage, BufferPeakPoint, MemoryPlanError, PlacedBufferUsage};
use std::collections::BTreeMap;

const CPU: ExecutorId = ExecutorId(0);
const GPU: ExecutorId = ExecutorId(7);
const NO_COST: OpTiming = OpTiming { estimated_ns: 0 };

fn residence(executor: ExecutorId, buffer: u64) -> Residency {
    Residency {
        executor,
        buffer: BufferId(buffer),
    }
}

fn tensor(id: u32, dtype: DType, dims: &[u32], residency: Residency) -> PlacedTensor {
    PlacedTensor {
        id: TensorId(id),
        dtype,
        shape: Shape::from(dims),
        residency,
    }
}

fn alloc(residency: Residency, bytes: u64) -> PlacedOp {
    PlacedOp::Alloc { residency, bytes }
}

fn free(residency: Residency) -> PlacedOp {
    PlacedOp::Free { residency }
}

fn schedule(inputs: Vec<PlacedTensor>, ops: Vec<PlacedOp>) -> ComputeGraph {
    ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        tensors: inputs.clone(),
        inputs,
        outputs: vec![],
        constants: vec![],
        ops,
    }
}

fn usage(
    ingress_bytes: u64,
    peak_bytes: u64,
    peak_at: BufferPeakPoint,
    final_live_bytes: u64,
) -> PlacedBufferUsage {
    PlacedBufferUsage {
        ingress_bytes,
        peak_bytes,
        peak_at,
        final_live_bytes,
    }
}

#[test]
fn source_and_destination_coexist_and_a_later_tie_keeps_the_first_placed_index() {
    let source = residence(CPU, 7);
    let literal = residence(CPU, 9);
    let destination = residence(GPU, 7);
    let output = residence(GPU, 8);
    let extra = residence(GPU, 9);
    let x = tensor(0, DType::F32, &[2], source);
    let y = tensor(2, DType::F32, &[2], output);
    let graph = ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: vec![x.clone()],
        outputs: vec![y.clone()],
        constants: vec![PlacedConstant {
            tensor: TensorId(1),
            bytes: vec![1, 2, 3],
            residency: literal,
        }],
        tensors: vec![x, tensor(1, DType::U8, &[3], literal), y],
        ops: vec![
            alloc(destination, 8),
            PlacedOp::Transfer {
                tensor: TensorId(0),
                src: source,
                dst: destination,
                bytes: 8,
                timing: NO_COST,
            },
            alloc(output, 8),
            PlacedOp::Compute {
                op: Op::Neg {
                    input: TensorId(0),
                    output: TensorId(2),
                },
                executor: GPU,
                timing: NO_COST,
            },
            free(destination),
            alloc(extra, 8),
            free(extra),
            free(source),
        ],
    };
    graph.validate().unwrap();
    assert_eq!(
        placed_buffer_usage(&graph).unwrap(),
        BTreeMap::from([
            (CPU, usage(11, 11, BufferPeakPoint::Ingress, 3)),
            (GPU, usage(0, 16, BufferPeakPoint::PlacedOp(2), 8)),
        ])
    );
}

#[test]
fn empty_zero_and_ingress_tie_have_defined_earliest_boundaries() {
    assert_eq!(
        placed_buffer_usage(&schedule(vec![], vec![])).unwrap(),
        BTreeMap::new()
    );
    let input = tensor(0, DType::U8, &[3], residence(CPU, 0));
    let ingress_only = schedule(vec![input.clone()], vec![]);
    assert_eq!(
        placed_buffer_usage(&ingress_only).unwrap(),
        BTreeMap::from([(CPU, usage(3, 3, BufferPeakPoint::Ingress, 3)),])
    );
    let zero = residence(GPU, 5);
    let later = residence(CPU, 2);
    let tied = schedule(
        vec![input],
        vec![
            alloc(zero, 0),
            free(zero),
            free(residence(CPU, 0)),
            alloc(later, 3),
        ],
    );
    assert_eq!(
        placed_buffer_usage(&tied).unwrap(),
        BTreeMap::from([
            (CPU, usage(3, 3, BufferPeakPoint::Ingress, 3)),
            (GPU, usage(0, 0, BufferPeakPoint::Ingress, 0)),
        ])
    );
}

#[test]
fn preserves_checked_ledger_failures_and_maximum_u64_success() {
    let head = residence(CPU, 0);
    let tail = residence(CPU, 1);
    let huge = tensor(0, DType::F32, &[u32::MAX, u32::MAX], head);
    assert!(matches!(
        placed_buffer_usage(&schedule(vec![huge], vec![])),
        Err(MemoryPlanError::TensorBytesOverflow {
            tensor: TensorId(0)
        })
    ));
    let exact = schedule(
        vec![],
        vec![alloc(head, u64::MAX), alloc(tail, 0), free(head)],
    );
    assert_eq!(
        placed_buffer_usage(&exact).unwrap()[&CPU],
        usage(0, u64::MAX, BufferPeakPoint::PlacedOp(0), 0)
    );
    let overflow = schedule(vec![], vec![alloc(head, u64::MAX), alloc(tail, 1)]);
    assert!(matches!(
        placed_buffer_usage(&overflow),
        Err(MemoryPlanError::LiveBytesOverflow { executor: CPU })
    ));
    let duplicate = schedule(vec![], vec![alloc(head, u64::MAX), alloc(head, 1)]);
    assert!(matches!(placed_buffer_usage(&duplicate),
        Err(MemoryPlanError::DuplicateAllocation { residency }) if residency == head));
    let bad_free = schedule(vec![], vec![alloc(head, 0), free(head), free(head)]);
    assert!(matches!(placed_buffer_usage(&bad_free),
        Err(MemoryPlanError::UnallocatedFree { residency }) if residency == head));

    let mut duplicate_ingress = schedule(vec![tensor(0, DType::U8, &[1], head)], vec![]);
    duplicate_ingress.constants.push(PlacedConstant {
        tensor: TensorId(1),
        bytes: vec![0],
        residency: head,
    });
    assert!(matches!(placed_buffer_usage(&duplicate_ingress),
        Err(MemoryPlanError::DuplicateAllocation { residency }) if residency == head));
}

fn interval_oracle(graph: &ComputeGraph) -> BTreeMap<ExecutorId, PlacedBufferUsage> {
    use std::collections::BTreeSet;
    let mut live: Vec<_> = graph
        .inputs
        .iter()
        .map(|entry| (entry.residency, u64::from(entry.shape.dims[0])))
        .collect();
    let mut executor_ids: BTreeSet<_> = live.iter().map(|(key, _)| key.executor).collect();
    executor_ids.extend(graph.ops.iter().filter_map(|op| match op {
        PlacedOp::Alloc { residency, .. } => Some(residency.executor),
        _ => None,
    }));
    // Sum the whole live set at every boundary, independently of the
    // implementation's running counters and high-water update path.
    let sum_at = |owner| {
        live.iter()
            .filter(|(key, _)| key.executor == owner)
            .map(|(_, bytes)| *bytes)
            .sum()
    };
    let mut rows: BTreeMap<_, _> = executor_ids
        .into_iter()
        .map(|owner| {
            let ingress = sum_at(owner);
            (
                owner,
                usage(ingress, ingress, BufferPeakPoint::Ingress, ingress),
            )
        })
        .collect();
    for (index, op) in graph.ops.iter().enumerate() {
        match *op {
            PlacedOp::Alloc { residency, bytes } => live.push((residency, bytes)),
            PlacedOp::Free { residency } => live.retain(|(key, _)| *key != residency),
            _ => {}
        }
        for (&owner, row) in &mut rows {
            let current = live
                .iter()
                .filter(|(key, _)| key.executor == owner)
                .map(|(_, bytes)| *bytes)
                .sum();
            row.final_live_bytes = current;
            if current > row.peak_bytes {
                row.peak_bytes = current;
                row.peak_at = BufferPeakPoint::PlacedOp(index);
            }
        }
    }
    rows
}

#[test]
fn generated_lifetimes_match_independently_summed_cuts() {
    let mut random = 64417u64;
    for _ in 0..128 {
        let inputs = vec![
            tensor(0, DType::U8, &[3], residence(CPU, 0)),
            tensor(1, DType::U8, &[0], residence(GPU, 0)),
        ];
        let mut live = [0b01_u16, 0, 0b01];
        let allocators = [CPU, ExecutorId(4), GPU];
        let mut ops = Vec::new();
        for _ in 0..48 {
            random = random
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            let executor = ((random >> 39) % 3) as usize;
            let slot = ((random >> 53) % 8) as u16;
            let key = residence(allocators[executor], u64::from(slot));
            if live[executor] & (1 << slot) == 0 {
                ops.push(alloc(key, (random >> 19) % 97));
            } else {
                ops.push(free(key));
            }
            live[executor] ^= 1 << slot;
        }
        let graph = schedule(inputs, ops);
        assert_eq!(
            placed_buffer_usage(&graph).unwrap(),
            interval_oracle(&graph)
        );
    }
}
