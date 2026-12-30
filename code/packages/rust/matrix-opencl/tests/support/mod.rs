use std::sync::Arc;

use coding_adventures_json_serializer::serialize;
use coding_adventures_json_value::{parse, JsonValue};
use compute_ir::{
    BufferId, ComputeGraph, OpTiming, PlacedConstant, PlacedOp, PlacedTensor, Residency,
    WIRE_FORMAT_VERSION,
};
use executor_protocol::{block_on, ExecutorRequest, ExecutorResponse, Transport};
use matrix_ir::{DType, Graph, Shape};
use matrix_opencl::{AddDevice, OpenClExecutor};

pub struct NamedFixture {
    pub graph: Graph,
    pub input_name: String,
    pub output_names: Vec<String>,
    pub input: Vec<u8>,
}

pub fn named_fixture() -> NamedFixture {
    let fixture = named_from_json(
        include_str!("../fixtures/named-bias.json"),
        &[
            0xc080_0000,
            0x8000_0000,
            1,
            1,
            1,
            0x3f80_0000,
            0x7f80_0000,
            0x3f80_0000,
        ],
    );
    assert_eq!(fixture.graph.inputs[0].shape, Shape::from(&[8, 1]));
    assert_eq!(fixture.input_name, "reading");
    assert_eq!(fixture.output_names, ["prediction", "summary"]);
    fixture
}

pub fn named_from_json(manifest: &str, input_words: &[u32]) -> NamedFixture {
    // The portable inference manifest separates graph bytes and ordered names.
    let manifest = parse(manifest).unwrap();
    let JsonValue::Object(fields) = &manifest else {
        panic!("fixture is not an object")
    };
    let field = |name| {
        fields
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
            .unwrap()
    };
    let names = |name| {
        let JsonValue::Array(items) = field(name) else {
            panic!("missing fixture names")
        };
        items
            .iter()
            .map(|item| {
                let JsonValue::String(name) = item else {
                    panic!("non-string fixture name")
                };
                name.clone()
            })
            .collect::<Vec<_>>()
    };
    let graph = matrix_ir_json::decode(&serialize(field("graph")).unwrap()).unwrap();
    graph.validate().unwrap();
    assert_eq!(graph.inputs.len(), 1);
    assert_eq!(graph.inputs[0].dtype, DType::F32);
    let mut input_names = names("input_names");
    assert_eq!(input_names.len(), 1);
    let input_name = input_names.pop().unwrap();
    let output_names = names("output_names");
    assert_eq!(output_names.len(), graph.outputs.len());
    let input: Vec<_> = input_words
        .iter()
        .copied()
        .flat_map(u32::to_le_bytes)
        .collect();
    assert_eq!(
        graph.inputs[0].shape.byte_size(DType::F32),
        Some(input.len() as u64)
    );
    NamedFixture {
        graph,
        input_name,
        output_names,
        input,
    }
}

pub fn replay<D: AddDevice + 'static>(
    fixture: &NamedFixture,
    device: &Arc<OpenClExecutor<D>>,
) -> Vec<Vec<u8>> {
    let graph = &fixture.graph;
    let transport = device.transport();
    let send = |request| block_on(transport.request(request)).unwrap();
    let column = fixture.input.len() as u64;
    let response = send(ExecutorRequest::AllocBuffer { bytes: column });
    let ExecutorResponse::BufferAllocated {
        buffer: input_buffer,
    } = response
    else {
        panic!("fixture input allocation: {response:?}");
    };
    let uploaded = send(ExecutorRequest::UploadBuffer {
        buffer: input_buffer,
        offset: 0,
        data: fixture.input.clone(),
    });
    assert_eq!(
        uploaded,
        ExecutorResponse::BufferUploaded {
            buffer: input_buffer
        }
    );
    let place = |buffer| Residency {
        executor: device.executor_id(),
        buffer,
    };
    let tensors: Vec<_> = graph
        .tensors
        .iter()
        .map(|tensor| PlacedTensor {
            id: tensor.id,
            dtype: tensor.dtype,
            shape: tensor.shape.clone(),
            residency: place(if tensor.id == graph.inputs[0].id {
                input_buffer
            } else {
                BufferId(100 + u64::from(tensor.id.0))
            }),
        })
        .collect();
    let ops = graph
        .ops
        .iter()
        .flat_map(|op| {
            [
                PlacedOp::Alloc {
                    residency: tensors[op.output().0 as usize].residency,
                    bytes: column,
                },
                PlacedOp::Compute {
                    op: op.clone(),
                    executor: device.executor_id(),
                    timing: OpTiming { estimated_ns: 0 },
                },
            ]
        })
        .collect();
    let placed = ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: graph
            .inputs
            .iter()
            .map(|input| tensors[input.id.0 as usize].clone())
            .collect(),
        outputs: graph
            .outputs
            .iter()
            .map(|output| tensors[output.0 as usize].clone())
            .collect(),
        constants: graph
            .constants
            .iter()
            .map(|literal| PlacedConstant {
                tensor: literal.tensor.id,
                residency: tensors[literal.tensor.id.0 as usize].residency,
                bytes: literal.bytes.clone(),
            })
            .collect(),
        ops,
        tensors,
    };
    placed.validate().unwrap();
    let outputs = placed.outputs.clone();
    let response = send(ExecutorRequest::Dispatch {
        job_id: 12,
        graph: placed,
    });
    assert!(
        matches!(&response, ExecutorResponse::DispatchDone { job_id: 12, timings } if timings.iter().map(|timing| timing.op_index as usize).eq((1..graph.ops.len()*2).step_by(2))),
        "{response:?}"
    );
    outputs
        .iter()
        .map(|tensor| {
            let buffer = tensor.residency.buffer;
            let response = send(ExecutorRequest::DownloadBuffer {
                buffer,
                offset: 0,
                len: column,
            });
            let ExecutorResponse::BufferData { data, .. } = response else {
                panic!("fixture output download: {response:?}");
            };
            data
        })
        .collect()
}

pub fn cpu(fixture: &NamedFixture) -> Vec<Vec<u8>> {
    matrix_cpu::run_graph_on_cpu(&fixture.graph, std::slice::from_ref(&fixture.input)).unwrap()
}
