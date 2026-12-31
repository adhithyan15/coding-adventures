use compute_ir::{
    BufferId, ComputeGraph, ContentionForecastError, ContentionInputs, ExecutorId, FloorComponent,
    OpTiming, PlacedConstant, PlacedOp, PlacedTensor, Residency, TransferCalibration,
    TransferGroupId, TransferRoute, CPU_EXECUTOR, WIRE_FORMAT_VERSION,
};
use matrix_ir::{DType, Op, Shape, TensorId};
use std::collections::BTreeMap;

const PEER: ExecutorId = ExecutorId(1);
const GPU: ExecutorId = ExecutorId(2);
const A: TransferGroupId = TransferGroupId(10);
const B: TransferGroupId = TransferGroupId(20);
const OUT0: TransferRoute = (CPU_EXECUTOR, GPU);
const OUT1: TransferRoute = (PEER, GPU);

fn r(executor: ExecutorId, buffer: u64) -> Residency {
    Residency {
        executor,
        buffer: BufferId(buffer),
    }
}

fn t(id: u32, words: u32, residency: Residency) -> PlacedTensor {
    PlacedTensor {
        id: TensorId(id),
        dtype: DType::F32,
        shape: Shape::from(&[words]),
        residency,
    }
}

fn reserve(residency: Residency, bytes: u64) -> PlacedOp {
    PlacedOp::Alloc { residency, bytes }
}

fn copy(id: u32, src: Residency, dst: Residency, bytes: u64) -> PlacedOp {
    PlacedOp::Transfer {
        tensor: TensorId(id),
        src,
        dst,
        bytes,
        timing: OpTiming { estimated_ns: 1 },
    }
}

fn compute(op: Op, executor: ExecutorId) -> PlacedOp {
    PlacedOp::Compute {
        op,
        executor,
        timing: OpTiming { estimated_ns: 1 },
    }
}

fn neg(input: u32, output: u32, executor: ExecutorId) -> PlacedOp {
    compute(
        Op::Neg {
            input: TensorId(input),
            output: TensorId(output),
        },
        executor,
    )
}

fn calibration(bytes_per_second: u64, launch_ns: u64) -> TransferCalibration {
    TransferCalibration {
        bytes_per_second,
        launch_ns,
    }
}

fn independent(words: u32) -> ComputeGraph {
    let x = t(0, words, r(CPU_EXECUTOR, 0));
    let y = t(1, words, r(PEER, 0));
    let out_x = t(2, words, r(GPU, 2));
    let out_y = t(3, words, r(GPU, 3));
    let x_at_gpu = r(GPU, 0);
    let y_at_gpu = r(GPU, 1);
    let bytes = u64::from(words) * 4;
    ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: vec![x.clone(), y.clone()],
        outputs: vec![out_x.clone(), out_y.clone()],
        constants: Vec::new(),
        ops: vec![
            reserve(x_at_gpu, bytes),
            copy(0, x.residency, x_at_gpu, bytes),
            reserve(out_x.residency, bytes),
            neg(0, 2, GPU),
            reserve(y_at_gpu, bytes),
            copy(1, y.residency, y_at_gpu, bytes),
            reserve(out_y.residency, bytes),
            neg(1, 3, GPU),
        ],
        tensors: vec![x, y, out_x, out_y],
    }
}

#[test]
fn grouped_unrelated_routes_change_the_floor_without_creating_data_edges() {
    let graph = independent(16);
    let measured = BTreeMap::from([(3, Some(3)), (7, Some(2))]);
    let shared = graph
        .contention_forecast(&ContentionInputs {
            observed_plan: &graph,
            compute_ns: &measured,
            transfer_routes: &BTreeMap::from([(OUT0, A), (OUT1, A)]),
            transfer_groups: &BTreeMap::from([(A, calibration(64_000_000_000, 9))]),
        })
        .unwrap();
    assert_eq!(shared.critical_path_estimated_ns, Some(13));
    assert_eq!(shared.critical_path, [1, 3]);
    assert_eq!(shared.compute_lanes_ns[&GPU], 5);
    assert_eq!(shared.transfer_groups[&A].copies, 2);
    assert_eq!(shared.transfer_groups[&A].payload_bytes, 128);
    assert_eq!(shared.transfer_groups[&A].estimated_ns, 20);
    assert_eq!(shared.floor_estimated_ns, Some(20));
    assert_eq!(shared.dominant, [FloorComponent::TransferGroup(A)]);

    let split = graph
        .contention_forecast(&ContentionInputs {
            observed_plan: &graph,
            compute_ns: &measured,
            transfer_routes: &BTreeMap::from([(OUT0, A), (OUT1, B)]),
            transfer_groups: &BTreeMap::from([
                (A, calibration(64_000_000_000, 9)),
                (B, calibration(64_000_000_000, 9)),
            ]),
        })
        .unwrap();
    assert_eq!(split.critical_path_estimated_ns, Some(13));
    assert_eq!(split.critical_path, [1, 3]);
    assert_eq!(split.transfer_groups[&A].estimated_ns, 10);
    assert_eq!(split.transfer_groups[&B].estimated_ns, 10);
    assert_eq!(split.floor_estimated_ns, Some(13));
    assert_eq!(split.dominant, [FloorComponent::DependencyPath]);
    assert_eq!(
        graph.placement_score().unwrap().critical_path_estimated_ns,
        Some(2)
    );
}

#[test]
fn distinct_directions_materialized_constants_and_zero_copies_are_timed() {
    let literal = t(0, 0, r(CPU_EXECUTOR, 0));
    let materialized = t(1, 0, r(CPU_EXECUTOR, 1));
    let outbound = r(GPU, 0);
    let inbound = r(CPU_EXECUTOR, 2);
    let mut returned = materialized.clone();
    returned.residency = inbound;
    let graph = ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: Vec::new(),
        outputs: vec![returned],
        constants: vec![PlacedConstant {
            tensor: TensorId(0),
            bytes: Vec::new(),
            residency: literal.residency,
        }],
        ops: vec![
            reserve(materialized.residency, 0),
            compute(
                Op::Const {
                    constant: 0,
                    output: TensorId(1),
                },
                CPU_EXECUTOR,
            ),
            reserve(outbound, 0),
            copy(1, materialized.residency, outbound, 0),
            PlacedOp::Free {
                residency: materialized.residency,
            },
            reserve(inbound, 0),
            copy(1, outbound, inbound, 0),
        ],
        tensors: vec![literal, materialized],
    };
    let routes = BTreeMap::from([(OUT0, A), ((GPU, CPU_EXECUTOR), A)]);
    let compute_ns = BTreeMap::from([(1, Some(0))]);
    for launch in [5, 0] {
        let outcome = graph
            .contention_forecast(&ContentionInputs {
                observed_plan: &graph,
                compute_ns: &compute_ns,
                transfer_routes: &routes,
                transfer_groups: &BTreeMap::from([(A, calibration(1, launch))]),
            })
            .unwrap();
        let mut dominant = vec![FloorComponent::DependencyPath];
        if launch == 0 {
            dominant.push(FloorComponent::ComputeLane(CPU_EXECUTOR));
        }
        dominant.push(FloorComponent::TransferGroup(A));
        assert_eq!(outcome.dominant, dominant);
        assert_eq!(outcome.floor_estimated_ns, Some(2 * launch));
        assert_eq!(outcome.transfer_groups[&A].payload_bytes, 0);
        assert_eq!(outcome.transfer_groups[&A].copies, 2);
        if launch != 0 {
            assert_eq!(outcome.critical_path, [1, 3, 6]);
        }
    }
    let mut empty = independent(1);
    empty.ops.clear();
    empty.outputs = empty.inputs.clone();
    let none = empty
        .contention_forecast(&ContentionInputs {
            observed_plan: &empty,
            compute_ns: &BTreeMap::new(),
            transfer_routes: &BTreeMap::new(),
            transfer_groups: &BTreeMap::new(),
        })
        .unwrap();
    assert_eq!(none.floor_estimated_ns, None);
    assert!(none.dominant.is_empty());
}

#[test]
fn misaligned_incomplete_and_invalid_observations_have_typed_errors() {
    let graph = independent(16);
    let routes = BTreeMap::from([(OUT0, A), (OUT1, A)]);
    let groups = BTreeMap::from([(A, calibration(64_000_000_000, 9))]);
    let compute_ns = BTreeMap::from([(3, Some(3)), (7, Some(2))]);
    let input = ContentionInputs {
        observed_plan: &graph,
        compute_ns: &compute_ns,
        transfer_routes: &routes,
        transfer_groups: &groups,
    };
    let mut altered = graph.clone();
    let PlacedOp::Transfer { timing, .. } = &mut altered.ops[1] else {
        unreachable!()
    };
    timing.estimated_ns += 1;
    assert!(matches!(
        graph.contention_forecast(&ContentionInputs {
            observed_plan: &altered,
            ..input
        }),
        Err(ContentionForecastError::ObservedPlanMismatch)
    ));
    assert!(matches!(
        graph.contention_forecast(&ContentionInputs {
            compute_ns: &BTreeMap::from([(3, Some(1))]),
            ..input
        }),
        Err(ContentionForecastError::MissingCompute { op_index: 7 })
    ));
    assert!(matches!(
        graph.contention_forecast(&ContentionInputs {
            compute_ns: &BTreeMap::from([(3, None), (7, Some(0))]),
            ..input
        }),
        Err(ContentionForecastError::UnmeasuredCompute { op_index: 3 })
    ));
    assert!(matches!(
        graph.contention_forecast(&ContentionInputs {
            compute_ns: &BTreeMap::from([(1, Some(1))]),
            ..input
        }),
        Err(ContentionForecastError::UnexpectedCompute { op_index: 1 })
    ));
    assert!(matches!(
        graph.contention_forecast(&ContentionInputs {
            transfer_routes: &BTreeMap::from([(OUT0, A)]),
            ..input
        }),
        Err(ContentionForecastError::MissingRoute { route: OUT1 })
    ));
    assert!(matches!(
        graph.contention_forecast(&ContentionInputs {
            transfer_groups: &BTreeMap::new(),
            ..input
        }),
        Err(ContentionForecastError::MissingGroup { group: A })
    ));
    assert!(matches!(
        graph.contention_forecast(&ContentionInputs {
            transfer_groups: &BTreeMap::from([(A, calibration(0, 1))]),
            ..input
        }),
        Err(ContentionForecastError::ZeroBandwidth { group: A })
    ));
    assert!(matches!(
        graph.contention_forecast(&ContentionInputs {
            transfer_groups: &BTreeMap::from([(A, calibration(1, u64::MAX))]),
            ..input
        }),
        Err(ContentionForecastError::Overflow { .. })
    ));
}

#[test]
fn generated_forecasts_match_separate_rounding_and_resource_oracle() {
    for words in 0..=9 {
        for rate in 1..=7u64 {
            for cost in 0..=5u64 {
                let graph = independent(words);
                let rounded_copy = u64::from(words * 4).div_ceil(rate) + 2;
                let measured = BTreeMap::from([(3, Some(cost)), (7, Some(2 * cost))]);
                let shared = graph
                    .contention_forecast(&ContentionInputs {
                        observed_plan: &graph,
                        compute_ns: &measured,
                        transfer_routes: &BTreeMap::from([(OUT0, A), (OUT1, A)]),
                        transfer_groups: &BTreeMap::from([(
                            A,
                            calibration(rate * 1_000_000_000, 2),
                        )]),
                    })
                    .unwrap();
                let terms = [
                    (FloorComponent::DependencyPath, rounded_copy + 2 * cost),
                    (FloorComponent::ComputeLane(GPU), 3 * cost),
                    (FloorComponent::TransferGroup(A), 2 * rounded_copy),
                ];
                let floor = terms.iter().map(|term| term.1).max().unwrap();
                let dominant = terms
                    .iter()
                    .filter(|term| term.1 == floor)
                    .map(|term| term.0)
                    .collect::<Vec<_>>();
                assert_eq!(shared.dominant, dominant);
                assert_eq!(shared.floor_estimated_ns, Some(floor));
                assert_eq!(
                    shared.critical_path_estimated_ns,
                    Some(rounded_copy + 2 * cost)
                );
            }
        }
    }
}

#[test]
fn a_copy_observes_the_latest_writer_at_its_physical_source() {
    let host = r(CPU_EXECUTOR, 0);
    let device = r(GPU, 0);
    let a = t(0, 1, host);
    let alias = t(1, 1, host);
    let graph = ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: vec![a.clone()],
        outputs: vec![t(0, 1, device)],
        constants: Vec::new(),
        ops: vec![
            neg(0, 1, CPU_EXECUTOR),
            reserve(device, 4),
            copy(0, host, device, 4),
            PlacedOp::Free { residency: host },
        ],
        tensors: vec![a, alias],
    };
    let score = graph
        .contention_forecast(&ContentionInputs {
            observed_plan: &graph,
            compute_ns: &BTreeMap::from([(0, Some(7))]),
            transfer_routes: &BTreeMap::from([(OUT0, A)]),
            transfer_groups: &BTreeMap::from([(A, calibration(4_000_000_000, 1))]),
        })
        .unwrap();
    assert_eq!(score.critical_path, [0, 2]);
    assert_eq!(score.floor_estimated_ns, Some(9));
}
