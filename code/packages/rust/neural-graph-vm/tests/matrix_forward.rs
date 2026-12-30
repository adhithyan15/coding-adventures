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
