use compute_ir::{
    BufferId, ComputeGraph, ComputeIrError, ExecutorId, OpTiming, PlacedConstant, PlacedOp,
    PlacedTensor, Residency, WIRE_FORMAT_VERSION,
};
use matrix_ir::{DType, Op, Shape, TensorId};

// Buffer ids are scoped to an executor: these are distinct residencies.
const SOURCE: Residency = Residency {
    executor: ExecutorId(0),
    buffer: BufferId(17),
};
const RECEIVER: Residency = Residency {
    executor: ExecutorId(1),
    buffer: BufferId(17),
};

fn direct_output() -> ComputeGraph {
    let input = PlacedTensor {
        id: TensorId(0),
        dtype: DType::F32,
        shape: Shape::from(&[2]),
        residency: SOURCE,
    };
    ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: vec![input.clone()],
        outputs: vec![input.clone()],
        constants: vec![],
        ops: vec![],
        tensors: vec![input],
    }
}

fn alloc(residency: Residency) -> PlacedOp {
    PlacedOp::Alloc {
        residency,
        bytes: 8,
    }
}

fn transfer(src: Residency, dst: Residency) -> PlacedOp {
    PlacedOp::Transfer {
        tensor: TensorId(0),
        src,
        dst,
        bytes: 8,
        timing: OpTiming { estimated_ns: 0 },
    }
}

#[test]
fn transferred_output_must_use_receiver() {
    let mut graph = direct_output();
    graph.ops = vec![alloc(RECEIVER), transfer(SOURCE, RECEIVER)];
    graph.outputs[0].residency = RECEIVER;
    assert_eq!(graph.tensors[0].residency, SOURCE);
    assert!(graph.validate().is_ok());

    // The original buffer still exists, but output readback must target the receiver.
    let mut stale_alias = graph.outputs[0].clone();
    stale_alias.residency = SOURCE;
    graph.outputs.push(stale_alias);
    assert_eq!(
        graph.validate(),
        Err(ComputeIrError::OutputNotResident {
            tensor: TensorId(0),
            declared_residency: SOURCE,
            actual_residency: Some(RECEIVER),
        })
    );
    graph.outputs.pop();
    assert!(graph.validate().is_ok());
}

#[test]
fn freed_output_does_not_reappear_after_allocation() {
    let mut graph = direct_output();
    graph.ops = vec![PlacedOp::Free { residency: SOURCE }];
    let expected = Err(ComputeIrError::OutputNotResident {
        tensor: TensorId(0),
        declared_residency: SOURCE,
        actual_residency: None,
    });
    assert_eq!(graph.validate(), expected);
    graph.ops.push(alloc(SOURCE));
    assert_eq!(graph.validate(), expected);
}

#[test]
fn allocated_but_never_produced_output_is_invalid() {
    let mut graph = direct_output();
    graph.inputs.clear();
    graph.ops.push(alloc(SOURCE));
    assert!(graph.validate().is_err());
}

#[test]
fn output_must_match_table_shape() {
    let mut graph = direct_output();
    graph.outputs[0].shape = Shape::from(&[1, 2]);
    assert_eq!(
        graph.validate(),
        Err(ComputeIrError::OutputMetadataMismatch {
            tensor: TensorId(0)
        })
    );
}

#[test]
fn output_must_match_table_dtype() {
    let mut graph = direct_output();
    graph.outputs[0].dtype = DType::I32;
    assert_eq!(
        graph.validate(),
        Err(ComputeIrError::OutputMetadataMismatch {
            tensor: TensorId(0)
        })
    );
}

#[test]
fn direct_constant_computed_and_empty_outputs_are_legal() {
    let mut graph = direct_output();
    graph.outputs.push(graph.outputs[0].clone());
    graph.tensors[0].shape = Shape::from(&[0]);
    graph.inputs[0].shape = graph.tensors[0].shape.clone();
    for output in &mut graph.outputs {
        output.shape = graph.tensors[0].shape.clone();
    }
    assert!(graph.validate().is_ok());

    let mut graph = direct_output();
    graph.inputs.clear();
    graph.constants.push(PlacedConstant {
        tensor: TensorId(0),
        bytes: vec![0; 8],
        residency: SOURCE,
    });
    assert!(graph.validate().is_ok());

    let mut graph = direct_output();
    let mut computed = graph.tensors[0].clone();
    computed.id = TensorId(1);
    computed.residency.buffer = BufferId(18);
    graph.tensors.push(computed.clone());
    graph.outputs = vec![computed.clone(), computed.clone()];
    graph.ops = vec![
        alloc(computed.residency),
        PlacedOp::Compute {
            op: Op::Neg {
                input: TensorId(0),
                output: computed.id,
            },
            executor: SOURCE.executor,
            timing: OpTiming { estimated_ns: 0 },
        },
        PlacedOp::Free { residency: SOURCE },
    ];
    assert!(graph.validate().is_ok());
    graph.outputs.clear();
    assert!(graph.validate().is_ok());
}

#[derive(Clone, Copy, Debug)]
enum Action {
    Allocate(usize),
    Release(usize),
    TransferFrom(usize),
}

const ACTIONS: [Action; 6] = [
    Action::Allocate(0),
    Action::Allocate(1),
    Action::Release(0),
    Action::Release(1),
    Action::TransferFrom(0),
    Action::TransferFrom(1),
];

fn placed_trace(actions: &[Action]) -> ComputeGraph {
    let slots = [SOURCE, RECEIVER];
    let mut graph = direct_output();
    graph.ops = actions
        .iter()
        .map(|&action| match action {
            Action::Allocate(slot) => alloc(slots[slot]),
            Action::Release(slot) => PlacedOp::Free {
                residency: slots[slot],
            },
            Action::TransferFrom(slot) => transfer(slots[slot], slots[1 - slot]),
        })
        .collect();
    graph
}

fn terminal_slot(actions: &[Action]) -> Result<Option<usize>, ()> {
    // The oracle gives each allocated buffer a distinct generation. It
    // remembers the value's generation after Free, so a later Alloc of
    // the same slot cannot make that value readable.
    let mut generations = [Some(0), None];
    let mut value = (0, 0);
    for (index, &action) in actions.iter().enumerate() {
        match action {
            Action::Allocate(slot) if generations[slot].is_none() => {
                generations[slot] = Some(index + 1);
            }
            Action::Release(slot) if generations[slot].is_some() => {
                generations[slot] = None;
            }
            Action::TransferFrom(slot) if value.0 == slot && generations[slot] == Some(value.1) => {
                let target = 1 - slot;
                value = (target, generations[target].ok_or(())?);
            }
            _ => return Err(()),
        }
    }
    let live = (generations[value.0] == Some(value.1)).then_some(value.0);
    Ok(live)
}

#[test]
fn bounded_residency_trace_faults_match_generation_oracle() {
    let radix = ACTIONS.len();
    let mut accepted = 0;
    let mut rejected = 0;
    for length in 0..=4 {
        for mut encoded in 0..radix.pow(length) {
            let actions: Vec<_> = (0..length)
                .map(|_| {
                    let action = ACTIONS[encoded % radix];
                    encoded /= radix;
                    action
                })
                .collect();
            let mut graph = placed_trace(&actions);
            let expected = terminal_slot(&actions);
            for (slot, residency) in [SOURCE, RECEIVER].into_iter().enumerate() {
                graph.outputs[0].residency = residency;
                // The v1 decoder preserves synthetic mutations; validation
                // is a separate operation on the returned graph.
                let decoded = ComputeGraph::from_bytes(&graph.to_bytes()).unwrap();
                assert_eq!(decoded, graph);
                let valid = decoded.validate().is_ok();
                assert_eq!(
                    valid,
                    expected == Ok(Some(slot)),
                    "trace {actions:?}, declared slot {slot}, oracle {expected:?}",
                );
                if valid {
                    accepted += 1;
                } else {
                    rejected += 1;
                }
            }
        }
    }
    assert_eq!((accepted, rejected), (12, 3098));
}
