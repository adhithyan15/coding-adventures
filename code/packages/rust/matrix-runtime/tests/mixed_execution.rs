use std::collections::{HashMap, HashSet};

use compute_ir::{BufferId, ExecutorId, PlacedOp, Residency, CPU_EXECUTOR};
use executor_protocol::{
    BackendProfile, ErrorCode, ExecutorRequest as Request, ExecutorResponse as Reply, OpTiming,
};
use matrix_ir::{DType, Graph, GraphBuilder, Op, Shape};
use matrix_runtime::Runtime;

fn profile(ops: u32) -> BackendProfile {
    BackendProfile {
        kind: "test endpoint".into(),
        supported_ops: ops,
        supported_dtypes: 1,
        gflops_f32: 1,
        gflops_f64: 0,
        gflops_u8: 0,
        gflops_i32: 0,
        host_to_device_bw: 4,
        device_to_host_bw: 4,
        device_internal_bw: 4,
        launch_overhead_ns: 0,
        transport_latency_ns: 0,
        on_device_mib: 64,
        max_tensor_rank: 16,
        max_dim: u32::MAX,
    }
}

fn fixture() -> (Graph, Runtime, ExecutorId) {
    let mut builder = GraphBuilder::new();
    let x = builder.input(DType::F32, Shape::from(&[2]));
    let a = builder.neg(&x);
    let b = builder.abs(&a);
    let c = builder.neg(&b);
    builder.output(&c);
    builder.output(&x);
    builder.output(&b);
    builder.output(&c);
    let graph = builder.build().unwrap();
    let mut runtime = Runtime::new(profile(1 << graph.ops[0].wire_tag()));
    let device = runtime.register("test-device", profile(1 << graph.ops[1].wire_tag()));
    (graph, runtime, device)
}

fn input() -> Vec<u8> {
    [-2.0f32, 3.0]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Alloc(u64),
    Upload,
    Dispatch,
    Download,
    Free(Residency),
}

#[derive(Default)]
struct Exchange {
    calls: Vec<(ExecutorId, Call)>,
    buffers: HashMap<Residency, Vec<u8>>,
    fail_at: HashSet<usize>,
    replacements: Vec<(ExecutorId, u64, u64)>,
    refuse_replacement: Option<usize>,
}

impl Exchange {
    fn reply(&mut self, executor: ExecutorId, request: Request) -> Reply {
        let call = match &request {
            Request::AllocBuffer { bytes } => Call::Alloc(*bytes),
            Request::UploadBuffer { .. } => Call::Upload,
            Request::Dispatch { .. } => Call::Dispatch,
            Request::DownloadBuffer { .. } => Call::Download,
            Request::FreeBuffer { buffer } => Call::Free(Residency {
                executor,
                buffer: *buffer,
            }),
            _ => panic!("unexpected request: {request:?}"),
        };
        self.calls.push((executor, call));
        if self.fail_at.contains(&self.calls.len()) {
            return Reply::Error {
                code: ErrorCode::RUNTIME_ERROR,
                message: "injected refusal".into(),
                job_id: None,
            };
        }

        let location = |buffer| Residency { executor, buffer };
        match request {
            Request::AllocBuffer { bytes } => {
                let buffer = (0..)
                    .map(BufferId)
                    .find(|&id| !self.buffers.contains_key(&location(id)))
                    .unwrap();
                self.buffers
                    .insert(location(buffer), vec![0; bytes as usize]);
                Reply::BufferAllocated { buffer }
            }
            Request::UploadBuffer {
                buffer,
                offset,
                data,
            } => {
                assert_eq!(offset, 0);
                assert_eq!(self.buffers[&location(buffer)].len(), data.len());
                self.buffers.insert(location(buffer), data);
                Reply::BufferUploaded { buffer }
            }
            Request::DownloadBuffer {
                buffer,
                offset,
                len,
            } => {
                assert_eq!(offset, 0);
                let data = self.buffers[&location(buffer)].clone();
                assert_eq!(data.len() as u64, len);
                Reply::BufferData { buffer, data }
            }
            Request::FreeBuffer { buffer } => {
                self.buffers
                    .remove(&location(buffer))
                    .expect("owned allocation is freed once");
                Reply::BufferFreed
            }
            Request::Dispatch { graph, job_id } => {
                graph.validate().unwrap();
                assert!(graph
                    .inputs
                    .iter()
                    .all(|input| input.residency.executor == executor));
                let mut timings = Vec::new();
                for (index, step) in graph.ops.iter().enumerate() {
                    match step {
                        PlacedOp::Alloc { residency, bytes } => {
                            assert_eq!(residency.executor, executor);
                            let buffer = self.buffers.get_mut(residency).unwrap();
                            self.replacements
                                .push((executor, buffer.len() as u64, *bytes));
                            if self.refuse_replacement == Some(self.replacements.len()) {
                                return Reply::Error {
                                    code: ErrorCode::OUT_OF_MEMORY,
                                    message: "injected refusal before replacing the reservation"
                                        .into(),
                                    job_id: Some(job_id),
                                };
                            }
                            *buffer = vec![0; *bytes as usize];
                        }
                        PlacedOp::Compute {
                            executor: target,
                            op,
                            ..
                        } => {
                            assert_eq!(*target, executor);
                            let (input, output, transform): (_, _, fn(f32) -> f32) = match op {
                                Op::Neg { input, output } => (*input, *output, |x| -x),
                                Op::Abs { input, output } => (*input, *output, f32::abs),
                                _ => panic!("unexpected test op {op:?}"),
                            };
                            let src = graph.tensor(input).unwrap().residency;
                            let dst = graph.tensor(output).unwrap().residency;
                            assert_eq!(src.executor, executor);
                            assert_eq!(dst.executor, executor);
                            let output = self.buffers[&src]
                                .as_chunks::<4>()
                                .0
                                .iter()
                                .flat_map(|bytes| {
                                    transform(f32::from_le_bytes(*bytes)).to_le_bytes()
                                })
                                .collect();
                            self.buffers.insert(dst, output);
                            timings.push(OpTiming {
                                op_index: index as u32,
                                ns: 7,
                            });
                        }
                        _ => panic!("unexpected executor-local step: {step:?}"),
                    }
                }
                Reply::DispatchDone { job_id, timings }
            }
            _ => unreachable!(),
        }
    }
}

fn reservations(exchange: &Exchange) -> Vec<(ExecutorId, u64)> {
    exchange
        .calls
        .iter()
        .filter_map(|(executor, call)| match call {
            Call::Alloc(bytes) => Some((*executor, *bytes)),
            _ => None,
        })
        .collect()
}

#[test]
fn mixed_dispatch_moves_values_using_the_current_endpoint_buffer() {
    let (graph, runtime, device) = fixture();
    let plan = runtime.plan(&graph).unwrap();
    assert_eq!(
        plan.ops
            .iter()
            .filter(|op| matches!(op, PlacedOp::Transfer { .. }))
            .count(),
        2
    );
    let mut exchange = Exchange::default();
    let output = runtime
        .run_local_mixed_graph(&graph, &[&input()], 17, |id, request| {
            exchange.reply(id, request)
        })
        .unwrap();
    fn values(data: &[u8]) -> Vec<f32> {
        data.as_chunks::<4>()
            .0
            .iter()
            .map(|x| f32::from_le_bytes(*x))
            .collect()
    }
    assert_eq!(
        output
            .outputs
            .iter()
            .map(|data| values(data))
            .collect::<Vec<_>>(),
        [
            vec![-2.0, -3.0],
            vec![-2.0, 3.0],
            vec![2.0, 3.0],
            vec![-2.0, -3.0]
        ]
    );
    let devices: Vec<_> = exchange
        .calls
        .iter()
        .filter_map(|(id, call)| (*call == Call::Dispatch).then_some(*id))
        .collect();
    assert_eq!(devices, [CPU_EXECUTOR, device, CPU_EXECUTOR]);
    assert!(exchange.buffers.is_empty());
    assert_eq!(
        reservations(&exchange),
        [
            (CPU_EXECUTOR, 8),
            (CPU_EXECUTOR, 1),
            (device, 8),
            (device, 1),
            (CPU_EXECUTOR, 8),
            (CPU_EXECUTOR, 1)
        ]
    );
    assert_eq!(
        exchange.replacements,
        [(CPU_EXECUTOR, 1, 8), (device, 1, 8), (CPU_EXECUTOR, 1, 8)]
    );
    let expected_timings = plan.ops.iter().enumerate().filter_map(|(i, op)| {
        matches!(op, PlacedOp::Compute { .. }).then_some(OpTiming {
            op_index: i as u32,
            ns: 7,
        })
    });
    assert!(output.timings.into_iter().eq(expected_timings));
}

#[test]
fn mixed_constant_uploads_keep_their_full_extent() {
    let mut builder = GraphBuilder::new();
    let literal = input();
    let constant = builder.constant(DType::F32, Shape::from(&[2]), literal.clone());
    let output = builder.abs(&constant);
    builder.output(&constant);
    builder.output(&output);
    let graph = builder.build().unwrap();
    let runtime = Runtime::new(profile(u32::MAX));
    let mut exchange = Exchange::default();
    let result = runtime
        .run_local_mixed_graph(&graph, &[], 17, |id, req| exchange.reply(id, req))
        .unwrap();
    let absolute = [2.0_f32, 3.0]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect::<Vec<_>>();
    assert_eq!(result.outputs, [literal, absolute]);
    // One declared literal, its separately uploaded Const result, then a
    // compute destination. Only the last reservation is a placeholder.
    assert_eq!(
        reservations(&exchange),
        [(CPU_EXECUTOR, 8), (CPU_EXECUTOR, 8), (CPU_EXECUTOR, 1)]
    );
    assert_eq!(exchange.replacements, [(CPU_EXECUTOR, 1, 8)]);
    assert!(exchange.buffers.is_empty());
}

#[test]
fn refused_replacement_releases_its_placeholder_and_allows_exact_retry() {
    use matrix_runtime::{MixedIoStage, MixedRunFailure};
    let (graph, runtime, device) = fixture();
    let run = |exchange: &mut Exchange| {
        runtime.run_local_mixed_graph(&graph, &[&input()], 17, |id, req| exchange.reply(id, req))
    };
    let expected = run(&mut Exchange::default()).unwrap();
    let mut exchange = Exchange {
        refuse_replacement: Some(2),
        ..Exchange::default()
    };
    let error = run(&mut exchange).unwrap_err();
    assert!(matches!(error.failure, Some(MixedRunFailure::Exchange {
        executor, stage: MixedIoStage::Dispatch,
    }) if executor == device));
    assert!(error.unreleased.is_empty());
    assert!(exchange.buffers.is_empty());
    assert_eq!(
        exchange.replacements,
        [(CPU_EXECUTOR, 1, 8), (device, 1, 8)]
    );
    // Only the first transfer read happened before the refusal. No graph
    // output was read, and every reservation has a corresponding release.
    assert_eq!(
        exchange
            .calls
            .iter()
            .filter(|(_, call)| *call == Call::Download)
            .count(),
        1
    );
    assert_eq!(
        exchange
            .calls
            .iter()
            .filter(|(_, call)| matches!(call, Call::Free(_)))
            .count(),
        reservations(&exchange).len()
    );
    exchange.refuse_replacement = None;
    assert_eq!(run(&mut exchange).unwrap(), expected);
    assert!(exchange.buffers.is_empty());
}

#[test]
fn every_rejected_request_withholds_outputs_and_releases_other_reservations() {
    let (graph, runtime, _) = fixture();
    let run = |exchange: &mut Exchange| {
        runtime.run_local_mixed_graph(&graph, &[&input()], 17, |id, request| {
            exchange.reply(id, request)
        })
    };
    let mut baseline = Exchange::default();
    let expected = run(&mut baseline).unwrap();
    for failed_call in 1..=baseline.calls.len() {
        let mut exchange = Exchange {
            fail_at: HashSet::from([failed_call]),
            ..Default::default()
        };
        let error = run(&mut exchange).unwrap_err();
        let open: HashSet<_> = exchange.buffers.keys().copied().collect();
        assert_eq!(
            open,
            error.unreleased.iter().copied().collect(),
            "call {failed_call}"
        );
        assert_eq!(
            open.len(),
            usize::from(matches!(baseline.calls[failed_call - 1].1, Call::Free(_)))
        );
        exchange.buffers.clear();
        exchange.fail_at.clear();
        assert_eq!(run(&mut exchange).unwrap(), expected);
        assert!(exchange.buffers.is_empty());
    }
}

#[test]
fn malformed_inputs_and_job_range_make_no_endpoint_request() {
    let (graph, runtime, _) = fixture();
    assert!(runtime
        .run_local_mixed_graph(&graph, &[&[0u8]], 17, |_, _| panic!(
            "invalid input called endpoint"
        ))
        .is_err());
    assert!(runtime
        .run_local_mixed_graph(&graph, &[&input()], u64::MAX, |_, _| panic!(
            "job ID overflow called endpoint"
        ))
        .is_err());
}

#[test]
fn allocation_budget_admits_exact_limit_and_rejects_the_next_word() {
    const MIB: usize = 1024 * 1024;
    let mut builder = GraphBuilder::new();
    let shape = Shape::from(&[(4 * MIB) as u32]);
    let first = builder.input(DType::F32, shape.clone());
    for _ in 0..3 {
        builder.input(DType::F32, shape.clone());
    }
    let runtime = Runtime::new(profile(u32::MAX));
    builder.output(&first);
    let graph = builder.build().unwrap();
    let input = vec![0; 16 * MIB];
    let mut seen = Exchange::default();
    let accepted = runtime
        .run_local_mixed_graph(&graph, &[input.as_slice(); 4], 0, |id, req| {
            seen.reply(id, req)
        })
        .unwrap();
    assert_eq!(accepted.outputs, std::slice::from_ref(&input));
    assert!(seen.buffers.is_empty());

    let mut over = graph.clone();
    let extra = matrix_ir::Tensor::new(matrix_ir::TensorId(4), DType::F32, Shape::from(&[1]));
    over.inputs.push(extra.clone());
    over.tensors.push(extra);
    let err = runtime
        .run_local_mixed_graph(
            &over,
            &[&input, &input, &input, &input, &[0; 4]],
            0,
            |_, _| panic!("allocation beyond the limit reached an endpoint"),
        )
        .unwrap_err();
    assert!(matches!(
        err.failure,
        Some(matrix_runtime::MixedRunFailure::Admission(
            matrix_runtime::LocalRunFailure::GraphLimit
        ))
    ));
}

#[test]
fn malformed_acknowledgments_report_the_original_endpoint_and_stop_dispatching() {
    use matrix_runtime::{MixedIoStage, MixedRunFailure};
    let (graph, runtime, device) = fixture();
    for stage in [
        MixedIoStage::TransferUpload,
        MixedIoStage::Dispatch,
        MixedIoStage::TransferDownload,
    ] {
        let mut exchange = Exchange::default();
        let mut hit = false;
        let err = runtime
            .run_local_mixed_graph(&graph, &[&input()], 7, |id, request| {
                if hit {
                    assert!(matches!(request, Request::FreeBuffer { .. }));
                }
                let actual = exchange.reply(id, request);
                if id != device || hit {
                    return actual;
                }
                match (stage, actual) {
                    (MixedIoStage::TransferUpload, Reply::BufferUploaded { buffer }) => {
                        hit = true;
                        Reply::BufferUploaded {
                            buffer: BufferId(buffer.0 + 80),
                        }
                    }
                    (MixedIoStage::Dispatch, Reply::DispatchDone { job_id, timings }) => {
                        hit = true;
                        Reply::DispatchDone {
                            job_id: job_id + 1,
                            timings,
                        }
                    }
                    (MixedIoStage::TransferDownload, Reply::BufferData { buffer, mut data }) => {
                        hit = true;
                        data.pop().unwrap();
                        Reply::BufferData { buffer, data }
                    }
                    (_, response) => response,
                }
            })
            .unwrap_err();
        assert!(hit);
        assert!(matches!(err.failure,
            Some(MixedRunFailure::Exchange { executor, stage: actual }) if executor == device && actual == stage));
        assert!(err.unreleased.is_empty());
        assert!(exchange.buffers.is_empty());
    }
}

#[test]
fn a_duplicate_live_allocator_reply_does_not_free_the_same_handle_twice() {
    use matrix_runtime::{MixedIoStage, MixedRunFailure};
    let (graph, runtime, _) = fixture();
    let mut exchange = Exchange::default();
    let mut hit = false;
    let result = runtime
        .run_local_mixed_graph(&graph, &[&input()], 7, |executor, request| {
            if !hit && executor == CPU_EXECUTOR && matches!(request, Request::AllocBuffer { .. }) {
                if let Some(known) = exchange
                    .buffers
                    .keys()
                    .find(|slot| slot.executor == executor)
                {
                    hit = true;
                    return Reply::BufferAllocated {
                        buffer: known.buffer,
                    };
                }
            }
            exchange.reply(executor, request)
        })
        .unwrap_err();
    assert!(hit);
    assert!(matches!(
        result.failure,
        Some(MixedRunFailure::Exchange {
            executor: CPU_EXECUTOR,
            stage: MixedIoStage::Allocate
        })
    ));
    assert!(result.unreleased.is_empty());
    assert!(exchange.buffers.is_empty());
    assert_eq!(
        exchange
            .calls
            .iter()
            .filter(|(_, call)| matches!(call, Call::Free(_)))
            .count(),
        1
    );
}
