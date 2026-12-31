use matrix_ir::{
    Constant, DType, Graph, GraphBuilder, LogicalCut, LogicalLiveness, LogicalLivenessError,
    LogicalPeak, Op, Shape, Tensor, TensorId,
};
use std::collections::BTreeSet;

fn shape(dim: u32) -> Shape {
    Shape::from(&[dim])
}

fn tensor(id: u32, dtype: DType, dim: u32) -> Tensor {
    Tensor::new(TensorId(id), dtype, shape(dim))
}

#[test]
fn fork_and_join_holds_operands_and_a_fresh_result_and_retains_outputs() {
    let mut builder = GraphBuilder::new();
    let x = builder.input(DType::F32, shape(2));
    let y = builder.input(DType::F32, shape(2));
    let fork = builder.add(&x, &y);
    let left = builder.neg(&fork);
    let right = builder.add(&fork, &y);
    let result = builder.add(&left, &right);
    for output in [&result, &result, &y, &fork] {
        builder.output(output);
    }
    let graph = builder.build().unwrap();
    assert_eq!(
        graph.logical_liveness().unwrap(),
        LogicalLiveness {
            ingress_bytes: 16,
            peak: LogicalPeak {
                bytes: 40,
                cut: LogicalCut::DuringOp { op_index: 3 },
            },
            retained_output_bytes: 24,
            operation_bytes: vec![24, 16, 24, 24],
        }
    );
}

#[test]
fn repeated_operand_and_concat_ports_count_each_value_once() {
    let mut builder = GraphBuilder::new();
    let predicate = builder.input(DType::U8, shape(2));
    let data = builder.input(DType::F64, shape(2));
    let repeated = builder.where_(&predicate, &data, &data);
    let joined = builder.concat(&[&repeated, &repeated, &repeated], 0);
    builder.output(&joined);
    let profile = builder.build().unwrap().logical_liveness().unwrap();
    assert_eq!(profile.ingress_bytes, 18);
    assert_eq!(profile.operation_bytes, [34, 64]);
    assert_eq!(profile.retained_output_bytes, 48);
    assert_eq!(
        profile.peak,
        LogicalPeak {
            bytes: 64,
            cut: LogicalCut::DuringOp { op_index: 1 },
        }
    );
}

#[test]
fn dead_values_retire_and_first_equal_peak_wins() {
    for unused_bytes in [0, 4, 16] {
        let mut builder = GraphBuilder::new();
        let x = builder.input(DType::F32, shape(1));
        builder.input(DType::U8, shape(unused_bytes));
        builder.neg(&x);
        let result = builder.neg(&x);
        builder.output(&result);
        let profile = builder.build().unwrap().logical_liveness().unwrap();
        assert_eq!(profile.ingress_bytes, 4 + u64::from(unused_bytes));
        assert_eq!(profile.retained_output_bytes, 4);
        assert_eq!(profile.operation_bytes, [8, 8]);
        let peak = if unused_bytes >= 4 {
            LogicalPeak {
                bytes: 4 + u64::from(unused_bytes),
                cut: LogicalCut::Ingress,
            }
        } else {
            LogicalPeak {
                bytes: 8,
                cut: LogicalCut::DuringOp { op_index: 0 },
            }
        };
        assert_eq!(profile.peak, peak);
    }
}

#[test]
fn empty_graph_and_retained_zero_byte_values_keep_ingress_tie() {
    let mut builder = GraphBuilder::new();
    assert_eq!(
        GraphBuilder::new()
            .build()
            .unwrap()
            .logical_liveness()
            .unwrap(),
        LogicalLiveness {
            ingress_bytes: 0,
            peak: LogicalPeak {
                bytes: 0,
                cut: LogicalCut::Ingress,
            },
            retained_output_bytes: 0,
            operation_bytes: vec![],
        }
    );
    let x = builder.input(DType::F64, shape(0));
    let result = builder.neg(&x);
    for output in [&result, &x, &x] {
        builder.output(output);
    }
    let profile = builder.build().unwrap().logical_liveness().unwrap();
    assert_eq!(profile.peak.cut, LogicalCut::Ingress);
    assert_eq!(profile.peak.bytes, 0);
    assert_eq!(profile.retained_output_bytes, 0);
    assert_eq!(profile.operation_bytes, [0]);
}

#[test]
fn late_and_permuted_inputs_and_nonincreasing_fresh_results_are_preserved() {
    let mut tensors: Vec<_> = (0..6).map(|id| tensor(id, DType::F32, 2)).collect();
    // This table entry never defines a value. Its extent does not enter
    // the analysis even though the descriptor cannot fit in u64 bytes.
    tensors[3].shape = Shape::from(&[u32::MAX, u32::MAX]);
    let graph = Graph {
        inputs: vec![tensors[4].clone(), tensors[0].clone()],
        outputs: vec![TensorId(2), TensorId(4), TensorId(2)],
        ops: vec![
            Op::Neg {
                input: TensorId(4),
                output: TensorId(5),
            },
            Op::Add {
                lhs: TensorId(5),
                rhs: TensorId(0),
                output: TensorId(2),
            },
        ],
        tensors,
        constants: vec![],
    };
    let wire = graph.to_bytes();
    let profile = graph.logical_liveness().unwrap();
    assert_eq!(profile.ingress_bytes, 16);
    assert_eq!(profile.operation_bytes, [16, 24]);
    assert_eq!(profile.retained_output_bytes, 16);
    assert_eq!(
        profile.peak,
        LogicalPeak {
            bytes: 32,
            cut: LogicalCut::DuringOp { op_index: 1 },
        }
    );
    assert_eq!(graph.to_bytes(), wire);
    assert_eq!(
        Graph::from_bytes(&wire)
            .unwrap()
            .logical_liveness()
            .unwrap(),
        profile
    );
}

#[test]
fn malformed_literal_table_and_const_op_are_refused_before_validation() {
    let mut graph = GraphBuilder::new().build().unwrap();
    graph.constants.push(Constant {
        tensor: tensor(12, DType::F64, 1),
        bytes: vec![0; 8],
    });
    assert_eq!(
        graph.logical_liveness(),
        Err(LogicalLivenessError::EmbeddedLiterals)
    );
    graph.constants.clear();
    graph.ops.push(Op::Const {
        constant: u32::MAX,
        output: TensorId(u32::MAX),
    });
    assert_eq!(
        graph.logical_liveness(),
        Err(LogicalLivenessError::EmbeddedLiterals)
    );
}

#[test]
fn rejects_bad_ingress_and_definitions_without_changing_validator() {
    let mut builder = GraphBuilder::new();
    let x = builder.input(DType::F32, shape(2));
    let intermediate = builder.neg(&x);
    let result = builder.neg(&intermediate);
    builder.output(&result);
    let graph = builder.build().unwrap();

    let mut duplicate = graph.clone();
    duplicate.inputs.push(x.clone());
    assert_eq!(
        duplicate.logical_liveness(),
        Err(LogicalLivenessError::DuplicateInput { tensor: x.id })
    );
    let mut bad_descriptor = graph.clone();
    bad_descriptor.inputs[0].shape = shape(4);
    assert_eq!(
        bad_descriptor.logical_liveness(),
        Err(LogicalLivenessError::InputMetadataMismatch { tensor: x.id })
    );
    for id in [x.id, intermediate.id] {
        let mut reused = graph.clone();
        reused.ops[1] = Op::Neg {
            input: intermediate.id,
            output: id,
        };
        reused.outputs = vec![id];
        assert!(reused.validate().is_ok());
        assert_eq!(
            reused.logical_liveness(),
            Err(LogicalLivenessError::ReusedDefinition {
                op_index: 1,
                tensor: id,
            })
        );
    }
    let mut undefined = graph;
    undefined.ops.swap(0, 1);
    assert!(matches!(
        undefined.logical_liveness(),
        Err(LogicalLivenessError::InvalidGraph(_))
    ));
}

#[test]
fn tensor_size_and_both_byte_totals_are_checked() {
    let huge = Shape::from(&[u32::MAX, u32::MAX]);
    let mut builder = GraphBuilder::new();
    let wide = builder.input(DType::F32, huge.clone());
    let graph = builder.build().unwrap();
    assert_eq!(
        graph.logical_liveness(),
        Err(LogicalLivenessError::TensorExtentOverflow { tensor: wide.id })
    );

    let mut builder = GraphBuilder::new();
    builder.input(DType::U8, huge.clone());
    builder.input(DType::U8, huge.clone());
    assert_eq!(
        builder.build().unwrap().logical_liveness(),
        Err(LogicalLivenessError::ByteTotalOverflow {
            cut: LogicalCut::Ingress
        })
    );
    let mut builder = GraphBuilder::new();
    let input = builder.input(DType::U8, huge);
    builder.neg(&input);
    assert_eq!(
        builder.build().unwrap().logical_liveness(),
        Err(LogicalLivenessError::ByteTotalOverflow {
            cut: LogicalCut::DuringOp { op_index: 0 },
        })
    );
}

fn interval_oracle(graph: &Graph) -> LogicalLiveness {
    let outputs: BTreeSet<_> = graph.outputs.iter().copied().collect();
    let extent = |id| {
        let tensor = graph.tensor(id).unwrap();
        tensor.shape.byte_size(tensor.dtype).unwrap()
    };
    let ingress_bytes = graph.inputs.iter().map(|input| extent(input.id)).sum();
    let mut peak = LogicalPeak {
        bytes: ingress_bytes,
        cut: LogicalCut::Ingress,
    };
    let mut seen: Vec<_> = graph.inputs.iter().map(|input| input.id).collect();
    let mut operation_bytes = Vec::new();
    for (index, operation) in graph.ops.iter().enumerate() {
        let mut values: BTreeSet<_> = operation.inputs().into_iter().collect();
        values.insert(operation.output());
        operation_bytes.push(values.into_iter().map(extent).sum());
        let cut = seen
            .iter()
            .filter(|id| {
                outputs.contains(id) || graph.ops[index..].iter().any(|op| op.inputs().contains(id))
            })
            .map(|&id| extent(id))
            .sum::<u64>()
            + extent(operation.output());
        if cut > peak.bytes {
            peak = LogicalPeak {
                bytes: cut,
                cut: LogicalCut::DuringOp { op_index: index },
            };
        }
        seen.push(operation.output());
    }
    LogicalLiveness {
        ingress_bytes,
        peak,
        retained_output_bytes: outputs.into_iter().map(extent).sum(),
        operation_bytes,
    }
}

#[test]
fn seeded_graphs_match_independent_live_value_sets() {
    let mut state = 0x03a7_af32_91a7_c39du64;
    let mut pick = |limit: usize| {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (state >> 32) as usize % limit
    };
    for _ in 0..512 {
        let mut builder = GraphBuilder::new();
        let dtype = [DType::U8, DType::I32, DType::F32, DType::F64][pick(4)];
        let dim = pick(7) as u32;
        let mut values: Vec<_> = (0..1 + pick(4))
            .map(|_| builder.input(dtype, shape(dim)))
            .collect();
        for _ in 0..pick(19) {
            let a = &values[pick(values.len())];
            let b = &values[pick(values.len())];
            let next = if pick(3) == 0 {
                builder.neg(a)
            } else {
                builder.add(a, b)
            };
            values.push(next);
        }
        for _ in 0..pick(8) {
            builder.output(&values[pick(values.len())]);
        }
        let mut graph = builder.build().unwrap();
        if pick(2) == 0 {
            graph.inputs.reverse();
        }
        assert_eq!(graph.logical_liveness().unwrap(), interval_oracle(&graph));
    }
}
