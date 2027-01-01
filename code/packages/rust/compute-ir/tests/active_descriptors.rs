use compute_ir::{
    BufferId, ComputeGraph, ComputeIrError, ExecutorId, OpTiming, PlacedConstant, PlacedOp,
    PlacedTensor, Residency, WIRE_FORMAT_VERSION,
};
use matrix_ir::{DType, Op, Shape, TensorId};

fn cell(executor: u32, buffer: u64) -> Residency {
    Residency {
        executor: ExecutorId(executor),
        buffer: BufferId(buffer),
    }
}

fn graph(count: u32) -> ComputeGraph {
    ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: vec![],
        outputs: vec![],
        constants: vec![],
        ops: vec![],
        tensors: (0..count)
            .map(|id| PlacedTensor {
                id: TensorId(id),
                dtype: DType::F32,
                shape: Shape::from(&[1]),
                residency: cell(0, u64::from(id)),
            })
            .collect(),
    }
}

const TIMING: OpTiming = OpTiming { estimated_ns: 19 };

fn placed(op: Op, executor: u32) -> PlacedOp {
    PlacedOp::Compute {
        op,
        executor: ExecutorId(executor),
        timing: TIMING,
    }
}

fn literal(tensor: u32, residency: Residency, value: f32) -> PlacedConstant {
    PlacedConstant {
        tensor: TensorId(tensor),
        residency,
        bytes: value.to_le_bytes().to_vec(),
    }
}

fn assert_projection(source: &ComputeGraph, occurrences: &[u32]) {
    let mut original_ids = occurrences.to_vec();
    original_ids.sort_unstable();
    original_ids.dedup();
    let projection = source.project_active_descriptors().unwrap();
    assert_eq!(projection.tensors.len(), original_ids.len());
    assert_eq!(projection.old_to_new.len(), source.tensors.len());
    for (new, &old) in original_ids.iter().enumerate() {
        let original = &source.tensors[old as usize];
        let row = &projection.tensors[new];
        assert_eq!(row.id, TensorId(new as u32));
        assert_eq!(row.dtype, original.dtype);
        assert_eq!(row.shape, original.shape);
        assert_eq!(row.residency, original.residency);
    }
    for (old, id) in projection.old_to_new.iter().enumerate() {
        let expected = original_ids.iter().position(|&id| id as usize == old);
        assert_eq!(*id, expected.map(|id| TensorId(id as u32)));
    }
    let rebound: Vec<_> = occurrences
        .iter()
        .map(|&id| projection.old_to_new[id as usize].unwrap())
        .collect();
    assert_eq!(
        rebound
            .iter()
            .map(|id| original_ids[id.0 as usize])
            .collect::<Vec<_>>(),
        occurrences
    );
}

#[test]
fn descriptor_roles_are_structural_including_unused_ingress_and_dead_compute() {
    let mut source = graph(16);
    source.inputs = [8, 1, 8].map(|id| source.tensors[id].clone()).to_vec();
    source.outputs = [10, 4, 10].map(|id| source.tensors[id].clone()).to_vec();
    source.tensors[10].shape = Shape::from(&[u32::MAX, u32::MAX, 2]);
    source.tensors[10].dtype = DType::F64;
    source.tensors[12].shape = Shape::from(&[u32::MAX, u32::MAX, 2]);
    source.constants = vec![literal(15, cell(7, 4), -0.0), literal(15, cell(8, 4), -0.0)];
    source.ops = vec![
        placed(
            Op::Concat {
                inputs: [6, 2, 6].into_iter().map(TensorId).collect(),
                axis: 0,
                output: TensorId(11),
            },
            0,
        ),
        PlacedOp::Transfer {
            tensor: TensorId(14),
            src: cell(0, 14),
            dst: cell(2, 14),
            bytes: 4,
            timing: TIMING,
        },
    ];
    let unchanged = source.clone();
    assert!(source.validate().is_err()); // The projection is a narrower table operation.
    assert_projection(&source, &[8, 1, 8, 10, 4, 10, 15, 15, 6, 2, 6, 11, 14]);
    let projected = source.project_active_descriptors().unwrap();
    assert!(
        projected.tensors[projected.old_to_new[10].unwrap().0 as usize]
            .shape
            .byte_size(DType::F64)
            .is_none()
    );
    assert_eq!(projected.old_to_new[12], None);
    assert_eq!(source, unchanged);
}

#[test]
fn valid_transfer_rebind_preserves_ports_and_literal_ordinals() {
    let mut source = graph(16);
    let original_input = cell(0, 2);
    let moved_output = cell(1, 2);
    let allocated_only = cell(0, 5);
    source.tensors[13].residency = cell(1, 13);
    source.inputs = [7, 2, 7].map(|id| source.tensors[id].clone()).to_vec();
    source.outputs = [2, 13, 2, 9, 7]
        .map(|id| source.tensors[id].clone())
        .to_vec();
    source.outputs[0].residency = moved_output;
    source.outputs[2].residency = moved_output;
    source.constants = vec![
        literal(1, cell(0, 1), -0.0),
        literal(15, cell(0, 15), 0.75),
        literal(15, cell(1, 15), 0.75),
    ];
    source.ops = vec![
        PlacedOp::Alloc {
            residency: allocated_only,
            bytes: 123,
        },
        PlacedOp::Free {
            residency: allocated_only,
        },
        PlacedOp::Alloc {
            residency: cell(0, 9),
            bytes: 4,
        },
        placed(
            Op::Const {
                constant: 1,
                output: TensorId(9),
            },
            0,
        ),
        PlacedOp::Alloc {
            residency: moved_output,
            bytes: 4,
        },
        PlacedOp::Transfer {
            tensor: TensorId(2),
            src: original_input,
            dst: moved_output,
            bytes: 4,
            timing: TIMING,
        },
        PlacedOp::Alloc {
            residency: cell(1, 13),
            bytes: 4,
        },
        placed(
            Op::Add {
                lhs: TensorId(2),
                rhs: TensorId(2),
                output: TensorId(13),
            },
            1,
        ),
    ];
    source.validate().unwrap();
    assert_projection(
        &source,
        &[7, 2, 7, 2, 13, 2, 9, 7, 1, 15, 15, 9, 2, 2, 2, 13],
    );

    // Exercise a caller's exact occurrence rebinding without relying on a
    // MatrixIR remapper or teaching this API how to interpret operation fields.
    let projection = source.project_active_descriptors().unwrap();
    let mut packet = source.clone();
    let bind = |id: TensorId| projection.old_to_new[id.0 as usize].unwrap();
    for port in packet.inputs.iter_mut().chain(&mut packet.outputs) {
        port.id = bind(port.id);
    }
    for literal in &mut packet.constants {
        literal.tensor = bind(literal.tensor);
    }
    packet.ops[3] = placed(
        Op::Const {
            constant: 1,
            output: TensorId(3),
        },
        0,
    );
    packet.ops[5] = PlacedOp::Transfer {
        tensor: TensorId(1),
        src: original_input,
        dst: moved_output,
        bytes: 4,
        timing: TIMING,
    };
    packet.ops[7] = placed(
        Op::Add {
            lhs: TensorId(1),
            rhs: TensorId(1),
            output: TensorId(4),
        },
        1,
    );
    packet.tensors = projection.tensors;
    packet.validate().unwrap();
    assert_eq!(
        packet
            .outputs
            .iter()
            .map(|row| row.id.0)
            .collect::<Vec<_>>(),
        [1, 4, 1, 3, 2]
    );
    assert_eq!(packet.inputs[1].residency, original_input);
    assert_eq!(packet.tensors[1].residency, original_input);
    assert_eq!(packet.outputs[0].residency, moved_output);
    assert_eq!(&packet.ops[..3], &source.ops[..3]);
    let identity = packet.project_active_descriptors().unwrap();
    assert_eq!(identity.tensors, packet.tensors);
    assert_eq!(
        identity.old_to_new,
        (0..6).map(|n| Some(TensorId(n))).collect::<Vec<_>>()
    );
}

#[test]
fn validates_format_whole_table_and_each_reference_class() {
    let invalid = TensorId(u32::MAX);
    let expected = Err(ComputeIrError::InputOutOfRange { tensor: invalid });
    let mut source = graph(2);
    source.format_version = 0;
    source.tensors[1].id = invalid;
    assert_eq!(
        source.project_active_descriptors(),
        Err(ComputeIrError::UnsupportedFormatVersion(0))
    );
    source.format_version = WIRE_FORMAT_VERSION;
    assert_eq!(
        source.project_active_descriptors(),
        Err(ComputeIrError::TensorIdMismatch {
            position: 1,
            declared: invalid
        })
    );
    source.tensors[1].id = TensorId(1);

    let mut port = source.tensors[0].clone();
    port.id = invalid;
    source.inputs = vec![port.clone()];
    assert_eq!(source.project_active_descriptors(), expected);
    source.inputs.clear();
    source.outputs = vec![port];
    assert_eq!(source.project_active_descriptors(), expected);
    source.outputs.clear();
    source.constants = vec![literal(invalid.0, cell(0, 0), 0.0)];
    assert_eq!(source.project_active_descriptors(), expected);
    source.constants.clear();

    source.ops = vec![PlacedOp::Alloc {
        residency: cell(7, 0),
        bytes: 4,
    }];
    let missing = Err(ComputeIrError::UndefinedTensor {
        op_index: 1,
        tensor: invalid,
    });
    source.ops.push(placed(
        Op::Neg {
            input: invalid,
            output: TensorId(1),
        },
        0,
    ));
    assert_eq!(source.project_active_descriptors(), missing);
    source.ops[1] = placed(
        Op::Neg {
            input: TensorId(0),
            output: invalid,
        },
        0,
    );
    assert_eq!(source.project_active_descriptors(), missing);
    source.ops[1] = PlacedOp::Transfer {
        tensor: invalid,
        src: cell(0, 0),
        dst: cell(7, 0),
        bytes: 4,
        timing: TIMING,
    };
    assert_eq!(source.project_active_descriptors(), missing);
}

#[test]
fn allocation_only_packet_retains_no_descriptors() {
    let mut source = graph(3);
    source.ops = vec![
        PlacedOp::Alloc {
            residency: cell(0, 1),
            bytes: 4,
        },
        PlacedOp::Free {
            residency: cell(0, 1),
        },
    ];
    let original = source.clone();
    source.validate().unwrap();
    assert_projection(&source, &[]);
    assert_eq!(source, original);
}

#[test]
fn all_ordered_occurrences_round_trip_for_generated_descriptor_sets() {
    let mut state = 0x719b_62f3_u32;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    for _ in 0..4096 {
        let count = 1 + next() % 31;
        let mut source = graph(count);
        let mut many = || (0..next() % 6).map(|_| next() % count).collect::<Vec<_>>();
        let input = many();
        let output = many();
        let literal_ids = many();
        let operands = many();
        let transfers = many();
        let result = next() % count;
        source.inputs = input
            .iter()
            .map(|&i| source.tensors[i as usize].clone())
            .collect();
        source.outputs = output
            .iter()
            .map(|&i| source.tensors[i as usize].clone())
            .collect();
        source.constants = literal_ids
            .iter()
            .map(|&i| literal(i, cell(0, u64::from(i)), 1.0))
            .collect();
        source.ops = vec![placed(
            Op::Concat {
                inputs: operands.iter().map(|&id| TensorId(id)).collect(),
                axis: 0,
                output: TensorId(result),
            },
            0,
        )];
        source
            .ops
            .extend(transfers.iter().map(|&id| PlacedOp::Transfer {
                tensor: TensorId(id),
                src: cell(0, u64::from(id)),
                dst: cell(2, u64::from(id)),
                bytes: 4,
                timing: TIMING,
            }));
        let all = [
            input,
            output,
            literal_ids,
            operands,
            vec![result],
            transfers,
        ]
        .concat();
        assert_projection(&source, &all);
    }
}
