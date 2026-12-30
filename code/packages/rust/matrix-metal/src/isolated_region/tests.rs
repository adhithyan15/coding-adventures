use super::*;
use executor_protocol::{ExecutorRequest as Request, ExecutorResponse as Reply};
use matrix_ir::{GraphBuilder, Shape, TensorId};

fn words(values: [f32; 4]) -> Vec<u8> {
    values.into_iter().flat_map(f32::to_le_bytes).collect()
}

fn fixture() -> (Graph, TensorId, TensorId, Vec<u8>) {
    let mut builder = GraphBuilder::new();
    let input = builder.input(DType::F32, Shape::from(&[4]));
    let previous = builder.neg(&input);
    let literal = builder.constant(DType::F32, Shape::from(&[4]), words([7.0, -2.0, 0.0, 2.0]));
    let output = builder.add(&previous, &literal);
    builder.output(&output);
    (
        builder.build().unwrap(),
        previous.id,
        literal.id,
        words([4.0, -3.0, 0.0, -0.0]),
    )
}

fn replace_const_residency(
    plan: &mut ComputeGraph,
    literal: TensorId,
    replacement: Residency,
    allocate: bool,
) {
    let tensor = &mut plan.tensors[literal.0 as usize];
    let original = tensor.residency;
    tensor.residency = replacement;
    plan.ops.retain_mut(|step| {
        let (PlacedOp::Alloc { residency, .. } | PlacedOp::Free { residency }) = step else {
            return true;
        };
        if *residency != original {
            return true;
        }
        if allocate {
            *residency = replacement;
        }
        allocate
    });
}

#[test]
fn an_old_encoder_retains_a_different_generation_after_id_reuse() {
    let (graph, _, literal, input) = fixture();
    let inputs = [input.as_slice()];
    let (mut plan, executor, sizes) = prepare(&graph, &inputs).unwrap();
    let source = plan.inputs[0].id;
    let old = plan
        .ops
        .iter()
        .find_map(|step| {
            if let PlacedOp::Transfer { tensor, dst, .. } = step {
                (*tensor == source).then_some(*dst)
            } else {
                None
            }
        })
        .unwrap();
    assert!(plan
        .ops
        .iter()
        .any(|step| matches!(step, PlacedOp::Free { residency } if *residency == old)));
    replace_const_residency(&mut plan, literal, old, true);
    plan.validate().unwrap();

    let metal = MetalExecutor::new().unwrap();
    let output = metal
        .run_prepared_graph(&plan, executor, &sizes, &inputs)
        .unwrap();
    assert_eq!(output.command_buffers, 1);
    assert_eq!(output.outputs, [words([3.0, 1.0, 0.0, 2.0])]);
}

#[test]
fn writing_a_live_compute_destination_retains_its_fence() {
    let (graph, previous, literal, input) = fixture();
    let inputs = [input.as_slice()];
    let (mut plan, executor, sizes) = prepare(&graph, &inputs).unwrap();
    let prior = plan.tensors[previous.0 as usize].residency;
    replace_const_residency(&mut plan, literal, prior, false);
    plan.validate().unwrap();

    let metal = MetalExecutor::new().unwrap();
    let output = metal
        .run_prepared_graph(&plan, executor, &sizes, &inputs)
        .unwrap();
    assert_eq!(output.command_buffers, 2);
    assert_eq!(output.outputs, [words([14.0, -4.0, 0.0, 4.0])]);
}

#[test]
fn raw_late_error_preserves_completed_prefix_while_private_failure_returns_no_outputs() {
    let (graph, previous, _, input) = fixture();
    let inputs = [input.as_slice()];
    let (mut bad_plan, executor, sizes) = prepare(&graph, &inputs).unwrap();
    for step in &mut bad_plan.ops {
        if let PlacedOp::Compute {
            op: Op::Const { constant, .. },
            ..
        } = step
        {
            *constant = u32::MAX;
        }
    }
    let metal = MetalExecutor::new().unwrap();
    let raw_source = bad_plan.inputs[0].residency.buffer;
    let raw_prefix = bad_plan.tensors[previous.0 as usize].residency.buffer;
    {
        let mut state = metal.state.lock().unwrap();
        let crate::State {
            device, buffers, ..
        } = &mut *state;
        buffers.alloc(device, raw_source, input.len()).unwrap();
        buffers.write(raw_source, 0, &input).unwrap();
    }
    let Reply::Error { message, .. } = metal.handle(Request::Dispatch {
        graph: bad_plan.clone(),
        job_id: 17,
    }) else {
        panic!("raw dispatch must reject malformed literal");
    };
    assert!(message.contains("constant index"));
    let read_prefix = || {
        metal.handle(Request::DownloadBuffer {
            buffer: raw_prefix,
            offset: 0,
            len: 16,
        })
    };
    let raw = Reply::BufferData {
        buffer: raw_prefix,
        data: words([-4.0, 3.0, -0.0, 0.0]),
    };
    assert_eq!(read_prefix(), raw);

    let other_input = words([1.0, 2.0, 3.0, 4.0]);
    let private = metal.run_prepared_graph(&bad_plan, executor, &sizes, &[&other_input]);
    assert!(private.unwrap_err().contains("constant index"));
    assert_eq!(read_prefix(), raw);
    let retry = metal.run_isolated_graph(&graph, &[&other_input]).unwrap();
    assert_eq!(retry.outputs, [words([6.0, -4.0, -3.0, -2.0])]);
    assert_eq!(read_prefix(), raw);
}
