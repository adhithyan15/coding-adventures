#![cfg(target_vendor = "apple")]

use executor_protocol::{ExecutorRequest as Request, ExecutorResponse as Reply};
use matrix_ir::{DType, Graph, GraphBuilder, Shape};
use matrix_metal::MetalExecutor;

fn words(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn prefix_and_literal() -> (Graph, Vec<u8>) {
    let mut build = GraphBuilder::new();
    let shape = Shape::from(&[4]);
    let input = build.input(DType::F32, shape.clone());
    let first = build.neg(&input);
    let literal = build.constant(DType::F32, shape, words(&[7.0, -2.0, 0.0, 2.0]));
    let last = build.add(&first, &literal);
    build.output(&first);
    build.output(&last);
    build.output(&first);
    (build.build().unwrap(), words(&[4.0, -3.0, 0.0, -0.0]))
}

#[test]
fn isolated_graph_combines_packets_and_preserves_signed_zero() {
    let (graph, input) = prefix_and_literal();
    let metal = MetalExecutor::new().unwrap();
    let Reply::BufferAllocated { buffer } = metal.handle(Request::AllocBuffer { bytes: 16 }) else {
        panic!("raw sentinel allocation failed");
    };
    let raw = words(&[29.0, 31.0, 37.0, 41.0]);
    assert_eq!(
        metal.handle(Request::UploadBuffer {
            buffer,
            offset: 0,
            data: raw.clone(),
        }),
        Reply::BufferUploaded { buffer }
    );

    let result = metal.run_isolated_graph(&graph, &[&input]).unwrap();
    assert_eq!(result.command_buffers, 1);
    assert_eq!(
        result.outputs,
        [
            words(&[-4.0, 3.0, -0.0, 0.0]),
            words(&[3.0, 1.0, 0.0, 2.0]),
            words(&[-4.0, 3.0, -0.0, 0.0]),
        ]
    );
    assert_eq!(
        metal.handle(Request::DownloadBuffer {
            buffer,
            offset: 0,
            len: 16
        }),
        Reply::BufferData { buffer, data: raw }
    );
}

#[test]
fn isolated_admission_handles_malformed_declarations_and_all_axes() {
    let (mut graph, input) = prefix_and_literal();
    let metal = MetalExecutor::new().unwrap();
    assert!(metal.run_isolated_graph(&graph, &[&input[..12]]).is_err());
    graph.constants[0].tensor.id = matrix_ir::TensorId(u32::MAX);
    assert!(metal.run_isolated_graph(&graph, &[&input]).is_err());

    let mut build = GraphBuilder::new();
    let input_tensor = build.input(DType::F32, Shape::from(&[2, 2]));
    let all_axes = build.reduce_sum(&input_tensor, vec![0, 1], false);
    build.output(&all_axes);
    assert!(metal
        .run_isolated_graph(&build.build().unwrap(), &[&input])
        .is_err());

    let (graph, input) = prefix_and_literal();
    assert_eq!(
        metal
            .run_isolated_graph(&graph, &[&input])
            .unwrap()
            .command_buffers,
        1
    );
}
