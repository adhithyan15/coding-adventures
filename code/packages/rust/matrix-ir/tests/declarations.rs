use matrix_ir::{Constant, DType, Graph, GraphBuilder, IrError, Shape, Tensor, TensorId};

fn graph_with_literal() -> Graph {
    let mut builder = GraphBuilder::new();
    let input = builder.input(DType::F32, Shape::from(&[2]));
    let literal = builder.constant(DType::F32, Shape::from(&[2]), vec![0; 8]);
    let sum = builder.add(&input, &literal);
    builder.output(&sum);
    builder.output(&sum);
    builder.build().unwrap()
}

#[test]
fn canonical_declarations_and_aliased_outputs_round_trip() {
    let graph = graph_with_literal();
    let decoded = Graph::from_bytes(&graph.to_bytes()).unwrap();
    assert_eq!(decoded, graph);
    assert!(decoded.validate().is_ok());
    assert_eq!(graph.outputs[0], graph.outputs[1]);
}

#[test]
fn conflicting_input_metadata_is_refused_before_ops() {
    let mut graph = graph_with_literal();
    graph.inputs[0].shape = Shape::from(&[1, 2]);
    assert_eq!(
        graph.validate(),
        Err(IrError::InputMetadataMismatch {
            tensor: TensorId(0)
        })
    );

    let mut graph = graph_with_literal();
    graph.inputs[0].dtype = DType::I32;
    assert_eq!(
        graph.validate(),
        Err(IrError::InputMetadataMismatch {
            tensor: TensorId(0)
        })
    );

    graph.inputs[0].id = TensorId(u32::MAX);
    assert_eq!(
        graph.validate(),
        Err(IrError::InputOutOfRange {
            tensor: TensorId(u32::MAX)
        })
    );
}

#[test]
fn conflicting_literal_metadata_is_refused_without_a_const_op() {
    let mut graph = graph_with_literal();
    graph.ops.clear();
    graph.outputs.clear();
    let literal = graph.constants[0].tensor.id;
    let expected = Err(IrError::ConstantMetadataMismatch {
        constant_index: 0,
        tensor: literal,
    });
    graph.constants[0].tensor.dtype = DType::I32;
    assert_eq!(graph.validate(), expected);

    graph.constants[0].tensor.dtype = DType::F32;
    graph.constants[0].tensor.shape = Shape::from(&[1, 2]);
    assert_eq!(graph.validate(), expected);
}

#[test]
fn out_of_range_literal_id_is_rejected_after_wire_decode() {
    let mut graph = graph_with_literal();
    let tensor = TensorId(graph.tensors.len() as u32);
    graph.constants[0].tensor.id = tensor;
    let decoded = Graph::from_bytes(&graph.to_bytes()).unwrap();
    assert_eq!(
        decoded.validate(),
        Err(IrError::ConstantOutOfRange {
            constant_index: 0,
            tensor,
        })
    );
}

#[test]
fn descriptor_mutations_match_an_independent_metadata_oracle() {
    let table = Tensor::new(TensorId(0), DType::F32, Shape::from(&[2]));
    for kind in [DType::F32, DType::F64, DType::I32, DType::U8] {
        for dims in [vec![], vec![0], vec![1], vec![2], vec![1, 2], vec![2, 1]] {
            for id in [0, 1, u32::MAX] {
                let declaration = Tensor::new(TensorId(id), kind, Shape::from(&dims));
                let expected = id == 0 && kind == DType::F32 && dims == [2];
                for use_literal in [false, true] {
                    let mut graph = Graph {
                        inputs: vec![],
                        outputs: vec![],
                        ops: vec![],
                        tensors: vec![table.clone()],
                        constants: vec![],
                    };
                    if use_literal {
                        let bytes = dims.iter().map(|&dim| dim as usize).product::<usize>()
                            * kind.size_bytes();
                        graph.constants.push(Constant {
                            tensor: declaration.clone(),
                            bytes: vec![0; bytes],
                        });
                    } else {
                        graph.inputs.push(declaration.clone());
                    }

                    let decoded = Graph::from_bytes(&graph.to_bytes()).unwrap();
                    assert_eq!(
                        decoded.validate().is_ok(),
                        expected,
                        "literal={use_literal}, id={id}, kind={kind:?}, dims={dims:?}"
                    );
                }
            }
        }
    }
}

// Keep each decoded graph small while letting a mutator explore all declaration
// ids and vary role, dtype, dimensions, and available payload independently.
fn check_wire_declaration(bytes: &[u8]) {
    let mut input = [0; 10];
    for (dst, src) in input.iter_mut().zip(bytes) {
        *dst = *src;
    }
    let dtypes = [DType::F32, DType::F64, DType::I32, DType::U8];
    let id = if input[0] & 1 == 0 {
        0
    } else {
        u32::from_le_bytes([input[1], input[2], input[3], input[4]])
    };
    let shape = [u32::from(input[5] % 4), u32::from(input[6] % 4)];
    let dtype = dtypes[usize::from(input[7] % 4)];
    let declared_shape = [u32::from(input[8] % 4), shape[1]];
    let literal = input[9] & 1 != 0;
    let mut graph = Graph {
        inputs: vec![],
        outputs: vec![],
        ops: vec![],
        tensors: vec![Tensor::new(TensorId(0), dtype, Shape::from(&shape))],
        constants: vec![],
    };
    let declared_type = dtypes[usize::from((input[7] ^ (input[9] >> 1)) % 4)];
    let declaration = Tensor::new(TensorId(id), declared_type, Shape::from(&declared_shape));
    let expected_bytes = usize::try_from(declared_shape[0] * declared_shape[1]).unwrap()
        * declared_type.size_bytes();
    let actual_bytes = if input[9] & 8 == 0 {
        expected_bytes
    } else {
        expected_bytes + 1
    };
    if literal {
        graph.constants.push(Constant {
            tensor: declaration,
            bytes: vec![0; actual_bytes],
        });
    } else {
        graph.inputs.push(declaration);
    }
    let expected = id == 0
        && declared_shape == shape
        && declared_type == dtype
        && (!literal || actual_bytes == expected_bytes);
    let decoded = Graph::from_bytes(&graph.to_bytes()).unwrap();
    assert_eq!(decoded.validate().is_ok(), expected, "seed {input:?}");
}

#[test]
fn fuzz_wire_declarations_preserve_table_consistency() {
    check_wire_declaration(&[0; 10]);
    check_wire_declaration(&[255; 10]);
    let mut state = 0x9e37_79b9u32;
    for _ in 0..4096 {
        let mut bytes = [0; 10];
        for byte in &mut bytes {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            *byte = state as u8;
        }
        check_wire_declaration(&bytes);
    }
}
