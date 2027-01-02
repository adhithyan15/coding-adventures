use crate::{run_graph_on_cpu, CpuExecutor, PreparedCpuGraph};
use compute_ir::BufferId;
use executor_protocol::{ExecutorRequest, ExecutorResponse};
use matrix_ir::{DType, Graph, GraphBuilder, Shape, Tensor, TensorId};

fn bytes(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn additive_graph(bias: &[f32]) -> Graph {
    let shape = Shape::from(&[u32::try_from(bias.len()).unwrap()]);
    let mut builder = GraphBuilder::new();
    let left = builder.input(DType::F32, shape.clone());
    let right = builder.input(DType::F32, shape.clone());
    let literal = builder.constant(DType::F32, shape, bytes(bias));
    let sum = builder.add(&left, &right);
    let biased = builder.add(&sum, &literal);
    builder.output(&biased);
    builder.output(&sum);
    builder.output(&biased);
    builder.build().unwrap()
}

fn expected(left: &[f32], right: &[f32], bias: &[f32]) -> Vec<Vec<u8>> {
    let sum: Vec<_> = left.iter().zip(right).map(|(x, y)| x + y).collect();
    let biased: Vec<_> = sum.iter().zip(bias).map(|(x, y)| x + y).collect();
    vec![bytes(&biased), bytes(&sum), bytes(&biased)]
}

#[test]
fn generated_repeated_runs_match_ordinary_cpu_and_scalar_results() {
    for width in 1..=8 {
        for seed in 0..4 {
            let bias: Vec<_> = (0..width).map(|i| (i + seed - 2) as f32 / 8.0).collect();
            let mut graph = additive_graph(&bias);
            // Two inputs, literal source and literal result, and two sums.
            let reserved = u64::try_from(width).unwrap() * 6 * 4;
            let prepared = PreparedCpuGraph::prepare(&graph, reserved).unwrap();
            let original = graph.clone();
            graph.constants[0].bytes.fill(0);
            graph.outputs.swap(0, 1);
            assert_ne!(graph, original);
            drop(graph);
            for row in [0, 1, 2, 3, 4, 5, 6, 7, 0] {
                let left: Vec<_> = (0..width)
                    .map(|i| (i + row * 3 - seed) as f32 / 4.0)
                    .collect();
                let right: Vec<_> = (0..width)
                    .map(|i| (seed * row - 2 * i) as f32 / 2.0)
                    .collect();
                let inputs = [bytes(&left), bytes(&right)];
                let scalar = expected(&left, &right, &bias);
                assert_eq!(prepared.run(&inputs).unwrap(), scalar);
                assert_eq!(run_graph_on_cpu(&original, &inputs).unwrap(), scalar);
            }
        }
    }
}

#[test]
fn zero_byte_compute_and_identity_outputs_keep_each_position() {
    let mut builder = GraphBuilder::new();
    let input = builder.input(DType::F32, Shape::from(&[0]));
    let negated = builder.neg(&input);
    builder.output(&input);
    builder.output(&negated);
    builder.output(&input);
    let graph = builder.build().unwrap();
    let prepared = PreparedCpuGraph::prepare(&graph, 0).unwrap();
    assert_eq!(prepared.run(&[vec![]]).unwrap(), vec![Vec::<u8>::new(); 3]);
    assert_eq!(prepared.run(&[vec![]]), run_graph_on_cpu(&graph, &[vec![]]));
    assert!(prepared
        .run(&[])
        .unwrap_err()
        .contains("input count mismatch"));
}

#[test]
fn reservation_and_input_checks_run_before_any_executor_request() {
    let graph = additive_graph(&[0.5, -2.0, 4.0]);
    let too_small = PreparedCpuGraph::prepare(&graph, 71).err().unwrap();
    assert!(too_small.contains("exceeds limit"), "{too_small}");
    let over_hard_limit = PreparedCpuGraph::prepare(&graph, 4_294_967_297)
        .err()
        .unwrap();
    assert!(
        over_hard_limit.contains("max_reservation_bytes"),
        "{over_hard_limit}"
    );

    let mut builder = GraphBuilder::new();
    let tiny = builder.input(DType::F32, Shape::from(&[1, 1]));
    let huge = builder.broadcast(&tiny, Shape::from(&[1, 4_194_305]));
    builder.output(&huge);
    let huge = builder.build().unwrap();
    let err = PreparedCpuGraph::prepare(&huge, 32 * 1024 * 1024)
        .err()
        .unwrap();
    assert!(err.contains("16777216-byte limit"), "{err}");

    let prepared = PreparedCpuGraph::prepare(&graph, 72).unwrap();
    for (inputs, reason) in [
        (vec![], "input count mismatch"),
        (
            vec![vec![], vec![0; 12]],
            "graph.inputs[0] byte length mismatch",
        ),
        (
            vec![vec![0; 12], vec![0; 13]],
            "graph.inputs[1] byte length mismatch",
        ),
    ] {
        let error = prepared
            .run_with(&inputs, |_| panic!("request before input validation"))
            .unwrap_err();
        assert!(error.contains(reason), "{error}");
    }

    let mut noncanonical = graph.clone();
    noncanonical.tensors[1].id = matrix_ir::TensorId(99);
    let err = PreparedCpuGraph::prepare(&noncanonical, 72).err().unwrap();
    assert!(err.contains("TensorIdMismatch"), "{err}");

    let mut invalid = graph;
    invalid.outputs.push(matrix_ir::TensorId(u32::MAX));
    let count_first = run_graph_on_cpu(&invalid, &[]).unwrap_err();
    assert!(
        count_first.contains("input count mismatch"),
        "{count_first}"
    );
    let plan_first = run_graph_on_cpu(&invalid, &[vec![], vec![]]).unwrap_err();
    assert!(
        plan_first.contains("matrix-runtime plan failed"),
        "{plan_first}"
    );
}

#[test]
fn ordered_shared_ingress_and_inert_placements_match_ordinary_cpu() {
    let mut builder = GraphBuilder::new();
    let input = builder.input(DType::F32, Shape::from(&[1]));
    builder.output(&input);
    let mut repeated = builder.build().unwrap();
    repeated.inputs.push(repeated.inputs[0].clone());
    let inputs = [bytes(&[1.0]), bytes(&[2.0])];
    let prepared = PreparedCpuGraph::prepare(&repeated, 4).unwrap();
    assert_eq!(prepared.run(&inputs).unwrap(), vec![bytes(&[2.0])]);
    assert_eq!(prepared.run(&inputs), run_graph_on_cpu(&repeated, &inputs));

    let mut dormant = additive_graph(&[0.5, -2.0, 4.0]);
    for id in [6, 7] {
        dormant
            .tensors
            .push(Tensor::new(TensorId(id), DType::F32, Shape::from(&[64])));
    }
    let prepared = PreparedCpuGraph::prepare(&dormant, 72).unwrap();
    let inputs = [bytes(&[1.0, 2.0, 3.0]), bytes(&[4.0, 5.0, 6.0])];
    assert_eq!(prepared.run(&inputs), run_graph_on_cpu(&dormant, &inputs));
    assert_eq!(prepared.run(&inputs).unwrap()[1], bytes(&[5.0, 7.0, 9.0]));
}

#[test]
fn incompatible_extent_and_constant_metadata_are_refused_at_preparation() {
    // The planner assigns the earlier dormant row the same address as
    // the only input. The ordinary first reservation is too short.
    let dormant = Tensor::new(TensorId(0), DType::F32, Shape::from(&[1]));
    let live = Tensor::new(TensorId(1), DType::F32, Shape::from(&[2]));
    let incompatible = Graph {
        inputs: vec![live.clone()],
        outputs: vec![live.id],
        ops: vec![],
        tensors: vec![dormant, live],
        constants: vec![],
    };
    incompatible.validate().unwrap();
    let err = PreparedCpuGraph::prepare(&incompatible, 8).err().unwrap();
    assert!(err.contains("input exceeds its reservation"), "{err}");
    let err = run_graph_on_cpu(&incompatible, &[bytes(&[1.0, 2.0])]).unwrap_err();
    assert!(err.contains("UploadBuffer (input 0)"), "{err}");

    let mut invalid_constant = additive_graph(&[1.0]);
    invalid_constant.constants[0].tensor.id = TensorId(99);
    let err = PreparedCpuGraph::prepare(&invalid_constant, 24)
        .err()
        .unwrap();
    assert!(
        err.contains("constant differs from its declared tensor"),
        "{err}"
    );
}

#[derive(Clone, Copy, Debug)]
enum Fault {
    AllocType,
    ConstantEcho,
    InputEcho,
    JobEcho,
    SecondOutputEcho,
    SecondOutputLength,
}

#[test]
fn bad_protocol_replies_fail_closed_and_same_preparation_retries() {
    let bias = [0.5, -2.0, 4.0];
    let graph = additive_graph(&bias);
    let prepared = PreparedCpuGraph::prepare(&graph, 72).unwrap();
    let a = [1.0, 2.0, -1.0];
    let b = [-4.0, 0.5, 6.0];
    let initial = [bytes(&a), bytes(&b)];
    let other = [bytes(&b), bytes(&b)];
    assert_eq!(prepared.run(&initial).unwrap(), expected(&a, &b, &bias));

    // A private endpoint that reserved a buffer before this call cannot
    // masquerade as a fresh CpuExecutor.
    let seeded = CpuExecutor::new();
    assert_eq!(
        seeded.handle(ExecutorRequest::AllocBuffer { bytes: 0 }),
        ExecutorResponse::BufferAllocated {
            buffer: BufferId(1)
        },
    );
    let mut attempted = 0;
    let error = prepared
        .run_with(&other, |request| {
            attempted += 1;
            assert!(matches!(&request, ExecutorRequest::AllocBuffer { .. }));
            seeded.handle(request)
        })
        .unwrap_err();
    assert!(error.contains("AllocBuffer"), "{error}");
    assert_eq!(attempted, 1);

    for (fault, error_context, request_count) in [
        (Fault::AllocType, "AllocBuffer", 1),
        (Fault::ConstantEcho, "UploadBuffer (constant)", 7),
        (Fault::InputEcho, "UploadBuffer (input 0)", 8),
        (Fault::JobEcho, "Dispatch", 10),
        (Fault::SecondOutputEcho, "DownloadBuffer", 12),
        (Fault::SecondOutputLength, "DownloadBuffer", 12),
    ] {
        let cpu = CpuExecutor::new();
        let mut requests = 0;
        let mut first_output = None;
        let error = prepared
            .run_with(&other, |request| {
                requests += 1;
                let response = cpu.handle(request);
                if requests == 11 {
                    let ExecutorResponse::BufferData { buffer, data } = &response else {
                        panic!("first real readback was not reached: {response:?}");
                    };
                    assert_eq!(data, &expected(&b, &b, &bias)[0]);
                    first_output = Some(*buffer);
                }
                match (fault, requests, response) {
                    (Fault::AllocType, 1, _) => ExecutorResponse::BufferFreed,
                    (Fault::ConstantEcho, 7, ExecutorResponse::BufferUploaded { buffer })
                    | (Fault::InputEcho, 8, ExecutorResponse::BufferUploaded { buffer }) => {
                        ExecutorResponse::BufferUploaded {
                            buffer: BufferId(buffer.0 + 100),
                        }
                    }
                    (Fault::JobEcho, 10, ExecutorResponse::DispatchDone { job_id, timings }) => {
                        ExecutorResponse::DispatchDone {
                            job_id: job_id + 1,
                            timings,
                        }
                    }
                    (
                        Fault::SecondOutputEcho,
                        12,
                        ExecutorResponse::BufferData { buffer, data },
                    ) => {
                        let first = first_output.unwrap();
                        assert_ne!(first, buffer);
                        assert_eq!(data, expected(&b, &b, &bias)[1]);
                        ExecutorResponse::BufferData {
                            buffer: first,
                            data,
                        }
                    }
                    (
                        Fault::SecondOutputLength,
                        12,
                        ExecutorResponse::BufferData { buffer, mut data },
                    ) => {
                        assert_eq!(data.len(), 12);
                        data.pop();
                        ExecutorResponse::BufferData { buffer, data }
                    }
                    (_, _, response) => response,
                }
            })
            .unwrap_err();
        assert!(error.contains(error_context), "{fault:?}: {error}");
        assert_eq!(requests, request_count, "{fault:?}");
        assert_eq!(prepared.run(&other).unwrap(), expected(&b, &b, &bias));
        assert_eq!(prepared.run(&initial).unwrap(), expected(&a, &b, &bias));
    }
}
