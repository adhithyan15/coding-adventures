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
    assert!(graph.validate().is_err());

    let mut graph = graph_with_literal();
    graph.inputs[0].dtype = DType::I32;
    assert!(graph.validate().is_err());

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
    graph.constants[0].tensor.dtype = DType::I32;
    assert!(graph.validate().is_err());

    graph.constants[0].tensor.dtype = DType::F32;
    graph.constants[0].tensor.shape = Shape::from(&[1, 2]);
    assert!(graph.validate().is_err());
}

#[test]
fn out_of_range_literal_id_is_rejected_after_wire_decode() {
    let mut graph = graph_with_literal();
    graph.constants[0].tensor.id = TensorId(graph.tensors.len() as u32);
    let decoded = Graph::from_bytes(&graph.to_bytes()).unwrap();
    assert!(decoded.validate().is_err());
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
