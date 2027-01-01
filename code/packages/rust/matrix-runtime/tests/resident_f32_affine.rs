use compute_ir::{BufferId, ComputeGraph, ExecutorId, PlacedOp, Residency, CPU_EXECUTOR};
use executor_protocol::{BackendProfile, ErrorCode, ExecutorRequest, ExecutorResponse};
use matrix_ir::{DType, Op, Shape};
use matrix_runtime::resident_f32_affine::{
    ResidentF32AffineBuffers, ResidentF32AffineError, ResidentF32AffinePlan, ResidentF32AffineShape,
};

const FEATURES: [f32; 6] = [1.5, -2.0, 0.25, -0.5, 3.0, 0.75];
const WEIGHTS: [f32; 6] = [0.5, -1.25, 2.0, 0.5, -1.5, 0.25];
const BIAS: [f32; 4] = [-0.25, 1.25, 0.5, -0.5];
const PRIOR: [f32; 4] = [8.0, -9.25, 4.5, 7.0];
const OUTPUT_BYTES: u64 = 16;

fn encode(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|word| word.to_le_bytes()).collect()
}

fn oracle() -> Vec<u8> {
    // The fixture's dyadic numbers make these products and sums exact in
    // both precisions. Independent indexing catches transpose and bias errors.
    let mut predicted = Vec::new();
    for row in 0..2 {
        for column in 0..2 {
            let products = (0..3).map(|inner| {
                f64::from(FEATURES[row * 3 + inner]) * f64::from(WEIGHTS[inner * 2 + column])
            });
            predicted.push((products.sum::<f64>() + f64::from(BIAS[row * 2 + column])) as f32);
        }
    }
    let bytes = encode(&predicted);
    assert_eq!(bytes, encode(&[-3.875, -1.5625, 5.125, 1.8125]));
    bytes
}

fn reserve(exchange: &impl Fn(ExecutorRequest) -> ExecutorResponse, bytes: u64) -> BufferId {
    match exchange(ExecutorRequest::AllocBuffer { bytes }) {
        ExecutorResponse::BufferAllocated { buffer } => buffer,
        refused => panic!("native reservation refused: {refused:?}"),
    }
}

fn upload(
    exchange: &impl Fn(ExecutorRequest) -> ExecutorResponse,
    buffer: BufferId,
    data: Vec<u8>,
) {
    assert_eq!(
        exchange(ExecutorRequest::UploadBuffer {
            buffer,
            offset: 0,
            data,
        }),
        ExecutorResponse::BufferUploaded { buffer }
    );
}

fn download(
    exchange: &impl Fn(ExecutorRequest) -> ExecutorResponse,
    buffer: BufferId,
    len: u64,
) -> Vec<u8> {
    match exchange(ExecutorRequest::DownloadBuffer {
        buffer,
        offset: 0,
        len,
    }) {
        ExecutorResponse::BufferData {
            buffer: acknowledged,
            data,
        } => {
            assert_eq!(acknowledged, buffer);
            assert_eq!(data.len() as u64, len);
            data
        }
        refused => panic!("native readback refused: {refused:?}"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    MatMul,
    Add,
    Output,
}

fn check_graph(
    graph: &ComputeGraph,
    executor: ExecutorId,
    buffers: &ResidentF32AffineBuffers,
    stage: Stage,
) {
    graph
        .validate()
        .expect("each stage must have valid residency");
    assert!(graph.constants.is_empty());
    let [PlacedOp::Alloc { residency, bytes }, PlacedOp::Compute {
        op,
        executor: actual,
        ..
    }] = graph.ops.as_slice()
    else {
        panic!("the resident stage must only allocate and compute")
    };
    assert_eq!(*actual, executor);
    assert_eq!(*bytes, OUTPUT_BYTES);
    let (read_buffers, read_shapes, destination) = match (stage, op) {
        (Stage::MatMul, Op::MatMul { .. }) => (
            [buffers.features, buffers.weights],
            [[2, 3], [3, 2]],
            buffers.intermediate,
        ),
        (Stage::Add, Op::Add { .. }) => (
            [buffers.intermediate, buffers.bias],
            [[2, 2], [2, 2]],
            buffers.output,
        ),
        _ => panic!("unexpected operation in {stage:?}"),
    };
    let input_ids = op.inputs();
    assert_eq!(graph.inputs.len(), 2);
    assert_eq!(input_ids.len(), 2);
    for ((input, id), (buffer, shape)) in graph
        .inputs
        .iter()
        .zip(input_ids)
        .zip(read_buffers.into_iter().zip(read_shapes))
    {
        assert_eq!(input.id, id);
        assert_eq!(input.residency, Residency { executor, buffer });
        assert_eq!(input.dtype, DType::F32);
        assert_eq!(input.shape, Shape::from(&shape));
    }
    let place = Residency {
        executor,
        buffer: destination,
    };
    assert_eq!(*residency, place);
    assert_eq!(graph.outputs.len(), 1);
    let output = &graph.outputs[0];
    assert_eq!(output.id, op.output());
    assert_eq!(output.residency, place);
    assert_eq!(output.dtype, DType::F32);
    assert_eq!(output.shape, Shape::from(&[2, 2]));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Attempt {
    Complete,
    RefuseAdd,
    LoseAddReply,
}

fn run_attempt(
    plan: &ResidentF32AffinePlan,
    executor: ExecutorId,
    buffers: &ResidentF32AffineBuffers,
    exchange: &impl Fn(ExecutorRequest) -> ExecutorResponse,
    jobs: [u64; 2],
    attempt: Attempt,
) -> Result<Vec<u8>, ResidentF32AffineError> {
    let mut trace = Vec::new();
    let result = plan.run(jobs, |request| {
        let stage = match (&request, trace.len()) {
            (ExecutorRequest::Dispatch { job_id, graph }, 0) => {
                assert_eq!(*job_id, jobs[0]);
                check_graph(graph, executor, buffers, Stage::MatMul);
                Stage::MatMul
            }
            (ExecutorRequest::Dispatch { job_id, graph }, 1) => {
                assert_eq!(*job_id, jobs[1]);
                check_graph(graph, executor, buffers, Stage::Add);
                Stage::Add
            }
            (
                ExecutorRequest::DownloadBuffer {
                    buffer,
                    offset: 0,
                    len: OUTPUT_BYTES,
                },
                2,
            ) => {
                assert_eq!(*buffer, buffers.output);
                Stage::Output
            }
            (unexpected, _) => panic!("unexpected resident request: {unexpected:?}"),
        };
        trace.push(stage);

        if stage == Stage::Add && attempt == Attempt::RefuseAdd {
            return Some(ExecutorResponse::Error {
                code: ErrorCode::RUNTIME_ERROR,
                message: "injected refusal before dispatch".into(),
                job_id: Some(jobs[1]),
            });
        }
        let reply = exchange(request);
        if stage == Stage::Add && attempt == Attempt::LoseAddReply {
            // The real endpoint completed its write. Only delivery of this
            // acknowledgment is lost, leaving the scratch result unpublished.
            assert!(
                matches!(reply, ExecutorResponse::DispatchDone { job_id, .. } if job_id == jobs[1]),
                "native Add did not complete: {reply:?}"
            );
            return None;
        }
        Some(reply)
    });

    let expected = if attempt == Attempt::Complete {
        &[Stage::MatMul, Stage::Add, Stage::Output][..]
    } else {
        &[Stage::MatMul, Stage::Add][..]
    };
    assert_eq!(trace, expected);
    result
}

fn native_controls(
    executor: ExecutorId,
    profile: BackendProfile,
    exchange: impl Fn(ExecutorRequest) -> ExecutorResponse,
) {
    let expected = oracle();
    let prior = encode(&PRIOR);
    let mut baseline = None;
    for (attempt, first_job) in [
        (Attempt::Complete, 0),
        (Attempt::RefuseAdd, 10),
        (Attempt::LoseAddReply, 20),
    ] {
        let buffers = ResidentF32AffineBuffers {
            features: reserve(&exchange, 24),
            weights: reserve(&exchange, 24),
            bias: reserve(&exchange, OUTPUT_BYTES),
            intermediate: reserve(&exchange, 1),
            output: reserve(&exchange, 1),
        };
        let committed = reserve(&exchange, OUTPUT_BYTES);
        upload(&exchange, buffers.features, encode(&FEATURES));
        upload(&exchange, buffers.weights, encode(&WEIGHTS));
        upload(&exchange, buffers.bias, encode(&BIAS));
        upload(&exchange, committed, prior.clone());
        let plan = ResidentF32AffinePlan::new(
            executor,
            &profile,
            ResidentF32AffineShape {
                rows: 2,
                inner: 3,
                columns: 2,
            },
            buffers,
        )
        .expect("native profile admits the fixture");
        let result = run_attempt(
            &plan,
            executor,
            &buffers,
            &exchange,
            [first_job, first_job + 1],
            attempt,
        );
        let accepted = if attempt == Attempt::Complete {
            let bytes = result.expect("uninterrupted native execution must succeed");
            baseline = Some(bytes.clone());
            bytes
        } else {
            assert!(matches!(
                result,
                Err(ResidentF32AffineError::AddAcknowledgment)
            ));
            assert_eq!(download(&exchange, committed, OUTPUT_BYTES), prior);
            if attempt == Attempt::RefuseAdd {
                assert_eq!(download(&exchange, buffers.output, 1), [0]);
            } else {
                assert_eq!(download(&exchange, buffers.output, OUTPUT_BYTES), expected);
            }

            let replayed = run_attempt(
                &plan,
                executor,
                &buffers,
                &exchange,
                [first_job + 2, first_job + 3],
                Attempt::Complete,
            )
            .expect("fresh job IDs replay both native stages");
            assert_eq!(Some(&replayed), baseline.as_ref());
            replayed
        };
        assert_eq!(accepted, expected);
        assert_eq!(download(&exchange, committed, OUTPUT_BYTES), prior);
        upload(&exchange, committed, accepted);
        assert_eq!(download(&exchange, committed, OUTPUT_BYTES), expected);
        for buffer in [
            buffers.features,
            buffers.weights,
            buffers.bias,
            buffers.intermediate,
            buffers.output,
            committed,
        ] {
            assert_eq!(
                exchange(ExecutorRequest::FreeBuffer { buffer }),
                ExecutorResponse::BufferFreed
            );
        }
    }
}

#[test]
fn resident_affine_cpu_parity_and_fault_replay() {
    let cpu = matrix_cpu::CpuExecutor::new();
    native_controls(CPU_EXECUTOR, matrix_cpu::profile(), |request| {
        cpu.handle(request)
    });
}

#[cfg(target_vendor = "apple")]
#[test]
fn resident_affine_metal_parity_and_fault_replay() {
    let metal = match matrix_metal::MetalExecutor::new() {
        Ok(device) => device,
        Err(error)
            if error == "MetalDevice::new: NoDevice"
                && std::env::var_os("NEURAL_VM_REQUIRE_METAL").is_none() =>
        {
            eprintln!("Metal device unavailable: {error}");
            return;
        }
        Err(error) => panic!("Metal executor initialization failed: {error}"),
    };
    let id = ExecutorId(1);
    metal.set_our_id(id);
    native_controls(id, matrix_metal::profile(), |request| metal.handle(request));
}
