#[cfg(target_vendor = "apple")]
mod apple {
    use compute_ir::{
        BufferId, ComputeGraph, ExecutorId, OpTiming, PlacedOp, PlacedTensor, Residency,
        CPU_EXECUTOR, WIRE_FORMAT_VERSION,
    };
    use executor_protocol::{ErrorCode, ExecutorRequest as Request, ExecutorResponse as Reply};
    use matrix_ir::{DType, Op, Shape, TensorId};
    use matrix_metal::{ComputeEvent, ComputePhase, MetalExecutor};
    use std::sync::{Arc, Mutex};

    const METAL: ExecutorId = ExecutorId(7);
    const JOB: u64 = 0x1234_5678_1122_3344;
    const TIMING: OpTiming = OpTiming { estimated_ns: 31 };

    fn word_bytes(words: &[f32]) -> Vec<u8> {
        words.iter().flat_map(|word| word.to_le_bytes()).collect()
    }

    fn allocate_input(executor: &MetalExecutor) -> BufferId {
        let data = word_bytes(&[3.25, -4., -0., 0.]);
        let Reply::BufferAllocated { buffer } = executor.handle(Request::AllocBuffer {
            bytes: data.len() as u64,
        }) else {
            panic!("ingress allocation failed")
        };
        assert!(matches!(
            executor.handle(Request::UploadBuffer { buffer, offset: 0, data }),
            Reply::BufferUploaded { buffer: accepted } if accepted == buffer
        ));
        buffer
    }

    fn tensor(id: u32, buffer: BufferId, dims: &[u32]) -> PlacedTensor {
        PlacedTensor {
            id: TensorId(id),
            dtype: DType::F32,
            shape: Shape::from(dims),
            residency: Residency {
                executor: METAL,
                buffer,
            },
        }
    }

    fn alloc(value: &PlacedTensor) -> PlacedOp {
        PlacedOp::Alloc {
            residency: value.residency,
            bytes: 16,
        }
    }

    fn compute(op: Op) -> PlacedOp {
        PlacedOp::Compute {
            op,
            executor: METAL,
            timing: TIMING,
        }
    }

    fn packet(executor: &MetalExecutor) -> ComputeGraph {
        let input = tensor(0, allocate_input(executor), &[4]);
        let reshaped = tensor(1, BufferId(20), &[2, 2]);
        let output = tensor(2, BufferId(21), &[2, 2]);
        let graph = ComputeGraph {
            format_version: WIRE_FORMAT_VERSION,
            inputs: vec![input.clone()],
            outputs: vec![output.clone()],
            constants: vec![],
            tensors: vec![input, reshaped.clone(), output.clone()],
            ops: vec![
                alloc(&reshaped),
                compute(Op::Reshape {
                    input: TensorId(0),
                    new_shape: Shape::from(&[2, 2]),
                    output: TensorId(1),
                }),
                alloc(&output),
                compute(Op::Neg {
                    input: TensorId(1),
                    output: TensorId(2),
                }),
                PlacedOp::Free {
                    residency: reshaped.residency,
                },
            ],
        };
        graph.validate().unwrap();
        graph
    }

    fn pair(job_id: u64, op_index: u32, succeeded: bool) -> [ComputeEvent; 2] {
        [
            ComputeEvent {
                job_id,
                op_index,
                phase: ComputePhase::Start,
            },
            ComputeEvent {
                job_id,
                op_index,
                phase: ComputePhase::Finish { succeeded },
            },
        ]
    }

    fn observed(executor: MetalExecutor) -> (MetalExecutor, Arc<Mutex<Vec<ComputeEvent>>>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        let executor =
            executor.with_compute_observer(move |event| sink.lock().unwrap().push(event));
        (executor, events)
    }

    #[test]
    fn host_copy_and_native_compute_report_actual_placed_indices() {
        let Ok(plain) = MetalExecutor::new() else {
            return;
        };
        let (monitored, events) = observed(MetalExecutor::new().unwrap());
        for executor in [&plain, &monitored] {
            executor.set_our_id(METAL);
            let graph = packet(executor);
            let Reply::DispatchDone { job_id, timings } =
                executor.handle(Request::Dispatch { job_id: JOB, graph })
            else {
                panic!("native Compute was refused")
            };
            assert_eq!(job_id, JOB);
            assert_eq!(
                timings
                    .iter()
                    .map(|step| (step.op_index, step.ns))
                    .collect::<Vec<_>>(),
                [(1, 0), (3, 0)]
            );
            assert!(matches!(
                executor.handle(Request::DownloadBuffer { buffer: BufferId(21), offset: 0, len: 16 }),
                Reply::BufferData { data, .. } if data == word_bytes(&[-3.25, 4., 0., -0.])
            ));
        }
        assert_eq!(
            *events.lock().unwrap(),
            [pair(JOB, 1, true), pair(JOB, 3, true)].concat()
        );
    }

    fn refusal(executor: &MetalExecutor, graph: ComputeGraph, job: u64, message_part: &str) {
        assert!(matches!(
            executor.handle(Request::Dispatch { job_id: job, graph }),
            Reply::Error { code: ErrorCode::RUNTIME_ERROR, job_id: Some(actual), message }
                if actual == job && message.contains(message_part)
        ));
    }

    #[test]
    fn unsupported_compute_finishes_failed_and_later_operations_are_silent() {
        let Ok(executor) = MetalExecutor::new() else {
            return;
        };
        let (executor, events) = observed(executor);
        let mut graph = packet(&executor);
        graph.ops[3] = compute(Op::Concat {
            inputs: vec![TensorId(1)],
            axis: 0,
            output: TensorId(2),
        });
        let final_output = tensor(3, BufferId(22), &[2, 2]);
        graph.ops.push(alloc(&final_output));
        graph.ops.push(compute(Op::Neg {
            input: TensorId(2),
            output: TensorId(3),
        }));
        graph.outputs = vec![final_output.clone()];
        graph.tensors.push(final_output);
        graph.validate().unwrap();
        refusal(&executor, graph, JOB + 1, "doesn't support op");
        assert_eq!(
            *events.lock().unwrap(),
            [pair(JOB + 1, 1, true), pair(JOB + 1, 3, false)].concat()
        );
    }

    #[test]
    fn route_and_preflight_refusals_emit_no_events() {
        let Ok(executor) = MetalExecutor::new() else {
            return;
        };
        let (executor, events) = observed(executor);
        let mut wrong_route = packet(&executor);
        let PlacedOp::Compute {
            executor: destination,
            ..
        } = &mut wrong_route.ops[1]
        else {
            panic!("missing expected Compute")
        };
        *destination = CPU_EXECUTOR;
        refusal(&executor, wrong_route, JOB + 2, "routed to CPU");
        assert!(events.lock().unwrap().is_empty());

        let mut over_extent = packet(&executor);
        over_extent
            .tensors
            .push(tensor(3, BufferId(22), &[4_194_305]));
        refusal(&executor, over_extent, JOB + 3, "exceeds");
        assert!(events.lock().unwrap().is_empty());
    }
}

#[cfg(not(target_vendor = "apple"))]
#[test]
fn stub_observer_api_preserves_device_refusal() {
    use executor_protocol::{ErrorCode, ExecutorRequest as Request, ExecutorResponse as Reply};
    use matrix_metal::{ComputeEvent, ComputePhase, MetalExecutor};
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };

    let called = Arc::new(AtomicBool::new(false));
    let sink = called.clone();
    let executor = MetalExecutor.with_compute_observer(move |event: ComputeEvent| {
        assert_eq!(event.phase, ComputePhase::Start);
        sink.store(true, Ordering::Relaxed);
    });
    assert!(matches!(
        executor.handle(Request::Heartbeat),
        Reply::Error {
            code: ErrorCode::DEVICE_LOST,
            ..
        }
    ));
    assert!(!called.load(Ordering::Relaxed));
}
