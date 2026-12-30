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
    Alloc,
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
}

impl Exchange {
    fn reply(&mut self, executor: ExecutorId, request: Request) -> Reply {
        let call = match &request {
            Request::AllocBuffer { .. } => Call::Alloc,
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
                            self.buffers
                                .get_mut(residency)
                                .unwrap()
                                .resize(*bytes as usize, 0);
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
                                .chunks_exact(4)
                                .flat_map(|bytes| {
                                    transform(f32::from_le_bytes(bytes.try_into().unwrap()))
                                        .to_le_bytes()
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
        data.chunks_exact(4)
            .map(|x| f32::from_le_bytes(x.try_into().unwrap()))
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
