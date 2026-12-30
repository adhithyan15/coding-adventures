use neural_graph_vm::{lower_forward_to_matrix_ir, Function, Instruction, Module, Opcode};

fn instruction(op: Opcode) -> Instruction {
    Instruction {
        op,
        dst: None,
        input_name: None,
        output_name: None,
        edge_id: None,
        value: None,
        left: None,
        right: None,
        inputs: vec![],
        input: None,
        activation: None,
        source_node: None,
        source_edge: None,
    }
}

fn interleaved() -> Module {
    // A constant and a repeated input name are interleaved with new input
    // definitions. MatrixIR still requires input TensorIds to be 0 and 1.
    let mut constant = instruction(Opcode::LoadConst);
    constant.dst = Some("bias".into());
    constant.value = Some(0.25);
    let mut x = instruction(Opcode::LoadInput);
    x.dst = Some("first-x".into());
    x.input_name = Some("x".into());
    let mut alias = x.clone();
    alias.dst = Some("second-x".into());
    let mut extra = x.clone();
    extra.dst = Some("extra".into());
    extra.input_name = Some("second-feature".into());
    let mut sum = instruction(Opcode::Add);
    sum.dst = Some("sum".into());
    sum.inputs = vec!["bias".into(), "second-x".into(), "extra".into()];
    let mut output = instruction(Opcode::StoreOutput);
    output.input = Some("sum".into());
    output.output_name = Some("prediction".into());
    let mut output_alias = output.clone();
    output_alias.output_name = Some("same-value".into());
    Module {
        magic: "CANN".into(),
        version: 0,
        nodes: vec![],
        edges: vec![],
        functions: vec![Function {
            id: "forward".into(),
            kind: "forward".into(),
            instructions: vec![constant, x, alias, extra, sum, output, output_alias],
        }],
    }
}

#[test]
fn orders_and_reuses_named_bindings_with_interleaved_inputs() {
    let lowered = lower_forward_to_matrix_ir(&interleaved(), 3).unwrap();
    assert_eq!(lowered.inputs.len(), 2);
    assert_eq!(lowered.graph.inputs.len(), 2);
    for (index, expected_name) in ["x", "second-feature"].iter().enumerate() {
        assert_eq!(lowered.inputs[index].name, *expected_name);
        assert_eq!(lowered.inputs[index].tensor.0, index as u32);
        assert_eq!(lowered.graph.inputs[index].shape.dims, [3, 1]);
        assert_eq!(lowered.graph.inputs[index].dtype.size_bytes(), 4);
    }
    assert_eq!(
        lowered
            .outputs
            .iter()
            .map(|binding| binding.name.as_str())
            .collect::<Vec<_>>(),
        ["prediction", "same-value"],
    );
    assert_eq!(lowered.outputs[0].tensor, lowered.outputs[1].tensor);
    assert_eq!(lowered.graph.outputs, [lowered.outputs[0].tensor]);
    assert_eq!(lowered.graph.constants.len(), 1);
    assert_eq!(lowered.graph.constants[0].bytes, 0.25_f32.to_le_bytes());
    assert_eq!(lowered.graph.constants[0].tensor.shape.dims, [1, 1]);
    assert!(lowered.graph.validate().is_ok());
}

#[test]
fn rejects_malformed_ops_redefinitions_and_resource_overruns() {
    for rows in [0, 16_385] {
        assert!(lower_forward_to_matrix_ir(&interleaved(), rows).is_err());
    }

    let mut module = interleaved();
    module.functions[0].instructions[0].value = Some(f64::MAX);
    assert!(lower_forward_to_matrix_ir(&module, 1).is_err());

    let mut module = interleaved();
    module.functions[0].instructions[1].right = Some("unexpected".into());
    assert!(lower_forward_to_matrix_ir(&module, 1).is_err());

    let mut module = interleaved();
    module.functions[0].instructions.swap(3, 4);
    assert!(lower_forward_to_matrix_ir(&module, 1).is_err());

    let mut module = interleaved();
    module.functions[0].instructions[2].dst = Some("first-x".into());
    assert!(lower_forward_to_matrix_ir(&module, 1).is_err());

    let mut module = interleaved();
    module.functions[0].instructions[6].output_name = Some("prediction".into());
    assert!(lower_forward_to_matrix_ir(&module, 1).is_err());

    let mut module = interleaved();
    module.functions[0].instructions[4].inputs = vec!["bias".into(); 65];
    assert!(lower_forward_to_matrix_ir(&module, 1).is_err());
}

#[test]
fn compiled_affine_relu_and_tanh_use_native_f32_operators() {
    use std::collections::HashMap;

    use matrix_ir::{DType, Op};
    use neural_graph_vm::{compile_neural_network_to_bytecode, run_neural_bytecode_forward};
    use neural_network::{ActivationKind, NeuralNetwork, PropertyBag, WeightedInput};

    let source = NeuralNetwork::new(Some("affine activation heads"))
        .input("x")
        .input("z")
        .constant("one", 1.0, PropertyBag::new())
        .weighted_sum(
            "affine",
            vec![
                WeightedInput::new("z", -1.0, "first"),
                WeightedInput::new("x", 0.5, "second"),
                WeightedInput::new("one", 0.25, "third"),
            ],
            PropertyBag::new(),
        )
        .activation(
            "relu",
            "affine",
            ActivationKind::Relu,
            PropertyBag::new(),
            "r",
        )
        .activation(
            "tanh",
            "affine",
            ActivationKind::Tanh,
            PropertyBag::new(),
            "t",
        )
        .output("result", "affine", "raw", PropertyBag::new(), "raw-edge")
        .output(
            "result-r",
            "relu",
            "positive",
            PropertyBag::new(),
            "positive-edge",
        )
        .output(
            "result-t",
            "tanh",
            "curved",
            PropertyBag::new(),
            "curved-edge",
        );
    let module = compile_neural_network_to_bytecode(&source).unwrap();
    let lowered = lower_forward_to_matrix_ir(&module, 4).unwrap();
    let ops = &lowered.graph.ops;
    assert_eq!(
        ops.iter().filter(|op| matches!(op, Op::Mul { .. })).count(),
        3
    );
    assert_eq!(
        ops.iter().filter(|op| matches!(op, Op::Add { .. })).count(),
        2
    );
    assert_eq!(
        ops.iter().filter(|op| matches!(op, Op::Max { .. })).count(),
        1
    );
    assert_eq!(
        ops.iter()
            .filter(|op| matches!(op, Op::Tanh { .. }))
            .count(),
        1
    );
    assert!(lowered
        .graph
        .tensors
        .iter()
        .all(|tensor| tensor.dtype == DType::F32));
    assert!(lowered
        .graph
        .constants
        .iter()
        .all(|constant| constant.bytes.len() == 4));
    assert_eq!(lowered.outputs.len(), 3);

    // Independently establish strongly signed scalar references for the same
    // authoring input. A separate installed CPU and Metal test executes the IR.
    for (x, z) in [(-1., 2.), (1., -2.), (0.5, -0.5), (-0.5, 0.5)] {
        let expected: f64 = -z + 0.5 * x + 0.25;
        let values = HashMap::from([("x".into(), x), ("z".into(), z)]);
        let output = run_neural_bytecode_forward(&module, &values).unwrap();
        assert_eq!(output["raw"], expected);
        assert_eq!(output["positive"], expected.max(0.));
        assert_eq!(output["curved"], expected.tanh());
    }

    let mut unsupported = module;
    let activation = unsupported.functions[0]
        .instructions
        .iter_mut()
        .find(|instruction| instruction.op == Opcode::Activate)
        .unwrap();
    activation.activation = Some("sigmoid".into());
    assert!(lower_forward_to_matrix_ir(&unsupported, 4)
        .unwrap_err()
        .contains("activation"));
}

#[test]
fn aggregate_column_budget_is_checked_before_allocating_ir_tensors() {
    let mut module = interleaved();
    let inputs = (0..512).map(|index| {
        let mut load = instruction(Opcode::LoadInput);
        load.input_name = Some("x".into());
        load.dst = Some(format!("v-{index}"));
        load
    });
    let mut output = instruction(Opcode::StoreOutput);
    output.input = Some("v-0".into());
    output.output_name = Some("x".into());
    module.functions[0].instructions = inputs.chain([output]).collect();
    assert!(lower_forward_to_matrix_ir(&module, 16_384).is_ok());

    let mut extra = instruction(Opcode::LoadInput);
    extra.input_name = Some("x".into());
    extra.dst = Some("v-512".into());
    module.functions[0].instructions.insert(0, extra);
    assert!(lower_forward_to_matrix_ir(&module, 16_384)
        .unwrap_err()
        .contains("budget"));
}
