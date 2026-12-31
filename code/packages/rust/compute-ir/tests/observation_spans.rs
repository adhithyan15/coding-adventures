use compute_ir::{
    BufferId, ComputeGraph, ComputeIrError, ExecutorId, ObservationCoverage, ObservationSpanError,
    OpTiming, PacketDisposition, PlacedConstant, PlacedObservation, PlacedOp, PlacedTensor,
    Residency, WIRE_FORMAT_VERSION,
};
use matrix_ir::{DType, Op, Shape, TensorId};

const A: ExecutorId = ExecutorId(7);
const B: ExecutorId = ExecutorId(9);
const COMPLETE: ObservationCoverage = ObservationCoverage::Complete;
const DIAGNOSTIC: ObservationCoverage = ObservationCoverage::Diagnostic;

fn residency(executor: ExecutorId, buffer: u64) -> Residency {
    Residency {
        executor,
        buffer: BufferId(buffer),
    }
}

fn tensor(id: u32, residency: Residency) -> PlacedTensor {
    PlacedTensor {
        id: TensorId(id),
        shape: Shape::from(&[1]),
        dtype: DType::F32,
        residency,
    }
}

fn plan(executors: &[ExecutorId]) -> ComputeGraph {
    let source = tensor(0, residency(A, 0));
    let input = tensor(1, residency(B, 1));
    let mut graph = ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: vec![input.clone()],
        outputs: vec![],
        constants: vec![PlacedConstant {
            tensor: source.id,
            bytes: vec![0; 4],
            residency: source.residency,
        }],
        ops: vec![],
        tensors: vec![source, input],
    };
    for (i, &executor) in executors.iter().enumerate() {
        let id = u32::try_from(i + 2).unwrap();
        let output = tensor(id, residency(executor, u64::from(id)));
        graph.ops.push(PlacedOp::Alloc {
            residency: output.residency,
            bytes: 4,
        });
        graph.ops.push(PlacedOp::Compute {
            op: Op::Neg {
                input: TensorId(u32::from(executor == B)),
                output: output.id,
            },
            executor,
            timing: OpTiming { estimated_ns: 5 },
        });
        graph.tensors.push(output);
    }
    let moved = residency(A, 999);
    graph.ops.extend([
        PlacedOp::Alloc {
            residency: moved,
            bytes: 4,
        },
        PlacedOp::Transfer {
            tensor: TensorId(0),
            src: residency(A, 0),
            dst: moved,
            bytes: 4,
            timing: OpTiming { estimated_ns: 8 },
        },
        PlacedOp::Free {
            residency: residency(A, 0),
        },
    ]);
    graph.validate().unwrap();
    graph
}

fn packet(executor: ExecutorId, op_indices: &[usize]) -> PlacedObservation<'_> {
    PlacedObservation::Packet {
        executor,
        op_indices,
        disposition: PacketDisposition::Completed,
    }
}

fn host(executor: ExecutorId, op_index: usize) -> PlacedObservation<'static> {
    PlacedObservation::HostOnly { executor, op_index }
}

fn skip(executor: ExecutorId, op_index: usize) -> PlacedObservation<'static> {
    PlacedObservation::Skipped { executor, op_index }
}

#[test]
fn complete_observations_accept_disjoint_interleaved_executors_and_declared_gaps() {
    let graph = plan(&[A, B, A, A, B, B]);
    let records = [
        packet(A, &[1, 7]),
        packet(B, &[3, 9]),
        host(A, 5),
        skip(B, 11),
    ];
    assert_eq!(
        graph.validate_observation_spans(&graph.clone(), COMPLETE, &records),
        Ok(())
    );
    assert_eq!(
        graph.validate_observation_spans(&graph, DIAGNOSTIC, &records),
        Ok(())
    );
}

#[test]
fn same_executor_packets_must_not_cross_each_other() {
    let graph = plan(&[A, B, A, A, B, A]);
    let invalid = [packet(A, &[1, 7]), packet(B, &[3, 9]), packet(A, &[5, 11])];
    assert!(matches!(
        graph.validate_observation_spans(&graph, COMPLETE, &invalid),
        Err(ObservationSpanError::InterleavedPackets { executor: A, .. })
    ));
    let valid = [packet(A, &[1, 5]), packet(B, &[3, 9]), packet(A, &[7, 11])];
    assert_eq!(
        graph.validate_observation_spans(&graph, COMPLETE, &valid),
        Ok(())
    );
}

#[test]
fn canonical_order_follows_indices_and_not_completion_arrival() {
    let graph = plan(&[A, B, A, B]);
    let late_then_early = [packet(B, &[3, 7]), packet(A, &[1, 5])];
    assert!(matches!(
        graph.validate_observation_spans(&graph, COMPLETE, &late_then_early),
        Err(ObservationSpanError::RecordOrder { .. })
    ));
    let reversed = [packet(A, &[5, 1])];
    assert!(matches!(
        graph.validate_observation_spans(&graph, DIAGNOSTIC, &reversed),
        Err(ObservationSpanError::PacketOrder { .. })
    ));
}

#[test]
fn identity_is_the_whole_plan_and_admission_precedes_record_checks() {
    let admitted = plan(&[A, B]);
    let records = [packet(A, &[1]), packet(B, &[3])];
    let mut other = admitted.clone();
    other.constants[0].bytes[0] = 1;
    other.validate().unwrap();
    assert_eq!(admitted.ops, other.ops);
    assert_eq!(
        admitted.validate_observation_spans(&other, COMPLETE, &records),
        Err(ObservationSpanError::ObservedPlanMismatch)
    );
    other = admitted.clone();
    other.format_version = 99;
    assert_eq!(
        other.validate_observation_spans(&other, DIAGNOSTIC, &[]),
        Err(ObservationSpanError::InvalidPlan(
            ComputeIrError::UnsupportedFormatVersion(99)
        ))
    );
}

#[test]
fn bad_extent_and_noncompute_slots_are_rejected_before_ownership() {
    let graph = plan(&[A, B]);
    assert!(matches!(
        graph.validate_observation_spans(&graph, DIAGNOSTIC, &[packet(A, &[])]),
        Err(ObservationSpanError::EmptyPacket { .. })
    ));
    for index in [graph.ops.len(), usize::MAX] {
        assert_eq!(
            graph.validate_observation_spans(&graph, DIAGNOSTIC, &[skip(A, index)]),
            Err(ObservationSpanError::IndexOutOfRange { op_index: index })
        );
    }
    for index in [0, 5, 6] {
        assert_eq!(
            graph.validate_observation_spans(&graph, DIAGNOSTIC, &[host(A, index)]),
            Err(ObservationSpanError::NotCompute { op_index: index })
        );
    }
}

#[test]
fn every_member_needs_the_right_executor_and_one_owner() {
    let graph = plan(&[A, B, A]);
    for record in [packet(A, &[1, 3]), host(A, 3), skip(A, 3)] {
        assert_eq!(
            graph.validate_observation_spans(&graph, DIAGNOSTIC, &[record]),
            Err(ObservationSpanError::WrongExecutor {
                op_index: 3,
                expected: B,
                actual: A
            })
        );
    }
    let duplicate = [packet(A, &[1, 5]), host(A, 5)];
    assert_eq!(
        graph.validate_observation_spans(&graph, DIAGNOSTIC, &duplicate),
        Err(ObservationSpanError::DuplicateCompute { op_index: 5 })
    );
}

#[test]
fn diagnostic_may_be_sparse_or_include_a_failed_or_discarded_packet() {
    let graph = plan(&[A, B]);
    let sparse = [host(B, 3)];
    assert_eq!(
        graph.validate_observation_spans(&graph, DIAGNOSTIC, &[]),
        Ok(())
    );
    assert_eq!(
        graph.validate_observation_spans(&graph, DIAGNOSTIC, &sparse),
        Ok(())
    );
    assert_eq!(
        graph.validate_observation_spans(&graph, COMPLETE, &sparse),
        Err(ObservationSpanError::MissingCompute { op_index: 1 })
    );
    for disposition in [PacketDisposition::Failed, PacketDisposition::Discarded] {
        let records = [
            packet(A, &[1]),
            PlacedObservation::Packet {
                executor: B,
                op_indices: &[3],
                disposition,
            },
        ];
        assert_eq!(
            graph.validate_observation_spans(&graph, DIAGNOSTIC, &records),
            Ok(())
        );
        assert_eq!(
            graph.validate_observation_spans(&graph, COMPLETE, &records),
            Err(ObservationSpanError::NonCompletedPacket {
                record_index: 1,
                disposition
            })
        );
    }
}

#[test]
fn complete_empty_coverage_is_valid_without_compute_steps() {
    let graph = plan(&[]);
    assert_eq!(
        graph.validate_observation_spans(&graph, COMPLETE, &[]),
        Ok(())
    );
}
