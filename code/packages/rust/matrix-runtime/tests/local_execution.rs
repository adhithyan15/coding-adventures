use std::collections::BTreeSet;

use compute_ir::{BufferId, ExecutorId, PlacedOp};
use executor_protocol::{
    ErrorCode, ExecutorRequest as Request, ExecutorResponse as Reply, OpTiming,
};
use matrix_ir::{DType, Graph, GraphBuilder, Shape, TensorId};
use matrix_runtime::{
    local_graph_storage, local_graph_storage_from_descriptors, run_local_graph,
    run_local_graph_with_budget, BackendProfile, LocalGraphStorage, LocalRunFailure,
};

const DEVICE: ExecutorId = ExecutorId(7);
const JOB: u64 = 23;

fn profile() -> BackendProfile {
    BackendProfile {
        kind: "fake".into(),
        supported_ops: u32::MAX,
        supported_dtypes: 0b0000_0001,
        gflops_f32: 1,
        gflops_f64: 0,
        gflops_u8: 0,
        gflops_i32: 0,
        host_to_device_bw: 1,
        device_to_host_bw: 1,
        device_internal_bw: 1,
        launch_overhead_ns: 0,
        transport_latency_ns: 0,
        on_device_mib: 64,
        max_tensor_rank: 16,
        max_dim: u32::MAX,
    }
}

fn graph() -> Graph {
    let mut b = GraphBuilder::new();
    let x = b.input(DType::F32, Shape::from(&[1]));
    let c = b.constant(DType::F32, Shape::from(&[1]), 2.0_f32.to_le_bytes().into());
    let y = b.add(&x, &c);
    b.output(&y);
    b.output(&x);
    b.build().unwrap()
}

#[derive(Default)]
struct Endpoint {
    calls: usize,
    live: BTreeSet<BufferId>,
    releases: Vec<BufferId>,
    fault_calls: Vec<usize>,
    replace: Option<(usize, Reply)>,
}

impl Endpoint {
    fn exchange(&mut self, request: Request) -> Reply {
        self.calls += 1;
        if let Request::FreeBuffer { buffer } = &request {
            self.releases.push(*buffer);
        }
        if self.fault_calls.contains(&self.calls) {
            return Reply::Error {
                code: ErrorCode::RUNTIME_ERROR,
                message: "injected rejection".into(),
                job_id: None,
            };
        }
        if self
            .replace
            .as_ref()
            .is_some_and(|(at, _)| *at == self.calls)
        {
            return self.replace.take().unwrap().1;
        }

        let live: Vec<_> = self.live.iter().copied().collect();
        match request {
            Request::AllocBuffer { bytes } => {
                assert_eq!(bytes, if live.len() >= 2 { 1 } else { 4 });
                let buffer = BufferId(self.calls as u64 + 100);
                assert!(self.live.insert(buffer));
                Reply::BufferAllocated { buffer }
            }
            Request::UploadBuffer {
                buffer,
                offset,
                data,
            } => {
                assert_eq!(buffer, live[0]);
                assert_eq!(offset, 0);
                assert_eq!(data, 3.0_f32.to_le_bytes());
                Reply::BufferUploaded { buffer }
            }
            Request::Dispatch { job_id, graph } => {
                assert_eq!(job_id, JOB);
                graph.validate().unwrap();
                assert_eq!(graph.constants[0].bytes, 2.0_f32.to_le_bytes());
                assert_eq!(graph.inputs[0].residency.buffer, live[0]);
                assert_eq!(graph.constants[0].residency.buffer, live[1]);
                assert_eq!(graph.outputs[0].residency.buffer, live[3]);
                assert!(graph.tensors.iter().all(|t| t.residency.executor == DEVICE));
                assert!(matches!(
                    &graph.ops[..],
                    [
                        PlacedOp::Alloc { bytes: 4, .. },
                        PlacedOp::Compute {
                            executor: DEVICE,
                            ..
                        },
                        PlacedOp::Alloc { bytes: 4, .. },
                        PlacedOp::Compute {
                            executor: DEVICE,
                            ..
                        },
                    ]
                ));
                Reply::DispatchDone {
                    job_id,
                    timings: vec![OpTiming {
                        op_index: 3,
                        ns: 19,
                    }],
                }
            }
            Request::DownloadBuffer {
                buffer,
                offset,
                len,
            } => {
                assert_eq!(offset, 0);
                assert_eq!(len, 4);
                let n = if buffer == live[0] {
                    3.0_f32
                } else {
                    assert_eq!(buffer, live[3]);
                    5.0_f32
                };
                Reply::BufferData {
                    buffer,
                    data: n.to_le_bytes().into(),
                }
            }
            Request::FreeBuffer { buffer } => {
                assert!(self.live.remove(&buffer));
                Reply::BufferFreed
            }
            _ => panic!("unexpected request: {request:?}"),
        }
    }
}

fn run(
    endpoint: &mut Endpoint,
) -> Result<matrix_runtime::LocalGraphOutput, matrix_runtime::LocalRunError> {
    run_local_graph(
        &graph(),
        &[&3.0_f32.to_le_bytes()],
        DEVICE,
        &profile(),
        JOB,
        |req| endpoint.exchange(req),
    )
}

#[test]
fn selected_device_and_output_order_survive_the_protocol() {
    let mut endpoint = Endpoint::default();
    let output = run(&mut endpoint).unwrap();
    assert_eq!(
        output.outputs,
        [5.0_f32.to_le_bytes(), 3.0_f32.to_le_bytes()]
    );
    assert_eq!(
        output.timings,
        [OpTiming {
            op_index: 3,
            ns: 19
        }]
    );
    assert_eq!(endpoint.calls, 12);
    assert_eq!(
        endpoint.releases,
        [BufferId(104), BufferId(103), BufferId(102), BufferId(101)]
    );
    assert!(endpoint.live.is_empty());
}

#[test]
fn local_budget_charges_dispatch_buffers_before_any_endpoint_request() {
    let graph = graph();
    let input = 3.0_f32.to_le_bytes();
    let inputs = [&input[..]];
    let profile = profile();
    // Four F32 tensors: an input, a constant, and two operation results.
    // At reservation time the operation buffers are one-byte placeholders.
    let storage = local_graph_storage_from_descriptors(&graph, &profile).unwrap();
    assert_eq!(
        storage,
        local_graph_storage(&graph, &inputs, &profile).unwrap()
    );
    assert_eq!(
        storage,
        LocalGraphStorage {
            initial_reservation_bytes: 10,
            resident_tensor_bytes: 16,
        }
    );

    let mut endpoint = Endpoint::default();
    for available in [0, 10, 15] {
        let error = run_local_graph_with_budget(
            &graph,
            &inputs,
            DEVICE,
            &profile,
            JOB,
            available,
            |request| endpoint.exchange(request),
        )
        .unwrap_err();
        assert_eq!(
            error.failure,
            Some(LocalRunFailure::BudgetExceeded {
                required_bytes: 16,
                available_bytes: available,
            })
        );
        assert!(error.unreleased.is_empty());
        assert_eq!(endpoint.calls, 0);
        assert!(endpoint.live.is_empty());
    }

    let output =
        run_local_graph_with_budget(&graph, &inputs, DEVICE, &profile, JOB, 16, |request| {
            endpoint.exchange(request)
        })
        .unwrap();
    assert_eq!(output.outputs, [5.0_f32.to_le_bytes(), input]);
    assert_eq!(endpoint.calls, 12);
    assert!(endpoint.live.is_empty());
}

#[test]
fn descriptor_storage_validates_capabilities_and_graph() {
    let graph = graph();
    let mut unsupported_dtype = profile();
    unsupported_dtype.supported_dtypes = 0;
    assert_eq!(
        local_graph_storage_from_descriptors(&graph, &unsupported_dtype),
        Err(LocalRunFailure::UnsupportedProfile)
    );
    let mut unsupported_op = profile();
    unsupported_op.supported_ops = 0;
    assert_eq!(
        local_graph_storage_from_descriptors(&graph, &unsupported_op),
        Err(LocalRunFailure::UnsupportedProfile)
    );

    // Constants are already part of the graph. Their bytes must match the
    // validated descriptors even when the caller has no input payloads yet.
    let mut bad_constant = graph.clone();
    bad_constant.constants[0].bytes.pop();
    assert_eq!(
        local_graph_storage_from_descriptors(&bad_constant, &profile()),
        Err(LocalRunFailure::InvalidGraph)
    );
}

#[test]
fn malformed_inputs_take_precedence_over_a_local_budget_refusal() {
    let graph = graph();
    let profile = profile();
    let input = [0_u8; 3];
    let inputs = [&input[..]];
    assert_eq!(
        local_graph_storage(&graph, &inputs, &profile),
        Err(LocalRunFailure::InputLength)
    );
    let error = run_local_graph_with_budget(&graph, &inputs, DEVICE, &profile, JOB, 0, |_| {
        panic!("malformed input reached the endpoint")
    })
    .unwrap_err();
    assert_eq!(error.failure, Some(LocalRunFailure::InputLength));
    assert!(error.unreleased.is_empty());
}

#[test]
fn all_primary_fault_positions_reclaim_every_owned_id_and_allow_retry() {
    for failure in 1..=8 {
        let mut endpoint = Endpoint {
            fault_calls: vec![failure],
            ..Default::default()
        };
        let error = run(&mut endpoint).unwrap_err();
        let expected = match failure {
            1..=4 => LocalRunFailure::Allocate,
            5 => LocalRunFailure::Upload,
            6 => LocalRunFailure::Dispatch,
            7..=8 => LocalRunFailure::Download,
            _ => unreachable!(),
        };
        assert_eq!(error.failure, Some(expected));
        assert!(error.unreleased.is_empty());
        assert!(endpoint.live.is_empty());
        let reservations = (failure - 1).min(4);
        let releases: Vec<_> = (1..=reservations)
            .rev()
            .map(|n| BufferId(100 + n as u64))
            .collect();
        assert_eq!(endpoint.releases, releases);
        assert_eq!(
            run(&mut endpoint).unwrap().outputs[0],
            5.0_f32.to_le_bytes()
        );
        assert!(endpoint.live.is_empty());
    }
}

#[test]
fn first_failure_and_all_unconfirmed_releases_are_reported() {
    let mut endpoint = Endpoint {
        fault_calls: vec![6, 7, 10],
        ..Default::default()
    };
    let error = run(&mut endpoint).unwrap_err();
    assert_eq!(error.failure, Some(LocalRunFailure::Dispatch));
    assert_eq!(error.unreleased, [BufferId(104), BufferId(101)]);
    assert_eq!(endpoint.live, error.unreleased.into_iter().collect());
    assert_eq!(
        endpoint.releases,
        [BufferId(104), BufferId(103), BufferId(102), BufferId(101)]
    );

    let mut endpoint = Endpoint {
        fault_calls: vec![11],
        ..Default::default()
    };
    let error = run(&mut endpoint).unwrap_err();
    assert_eq!(error.failure, None);
    assert_eq!(error.unreleased, [BufferId(102)]);
}

#[test]
fn stale_or_malformed_acknowledgments_cannot_publish_outputs() {
    let probes = [
        (
            2,
            Reply::BufferAllocated {
                buffer: BufferId(101),
            },
            LocalRunFailure::Allocate,
        ),
        (
            5,
            Reply::BufferUploaded {
                buffer: BufferId(102),
            },
            LocalRunFailure::Upload,
        ),
        (
            6,
            Reply::DispatchDone {
                job_id: JOB + 1,
                timings: Vec::new(),
            },
            LocalRunFailure::Dispatch,
        ),
        (
            7,
            Reply::BufferData {
                buffer: BufferId(102),
                data: vec![0; 4],
            },
            LocalRunFailure::Download,
        ),
        (
            8,
            Reply::BufferData {
                buffer: BufferId(101),
                data: vec![0; 3],
            },
            LocalRunFailure::Download,
        ),
    ];
    for (call, response, failure) in probes {
        let mut endpoint = Endpoint {
            replace: Some((call, response)),
            ..Default::default()
        };
        let error = run(&mut endpoint).unwrap_err();
        assert_eq!(error.failure, Some(failure));
        assert!(error.unreleased.is_empty());
        assert!(endpoint.live.is_empty());
    }
}

#[test]
fn malformed_and_oversized_graphs_are_rejected_without_io() {
    let no_io = |_| panic!("the endpoint heard an invalid graph");
    let mut bad = graph();
    bad.constants[0].tensor.id = TensorId(u32::MAX);
    assert!(run_local_graph(&bad, &[&[0; 4]], DEVICE, &profile(), JOB, no_io).is_err());

    let mut bad = graph();
    bad.inputs[0].shape = Shape::from(&[2]);
    assert!(run_local_graph(&bad, &[&[0; 8]], DEVICE, &profile(), JOB, no_io).is_err());
    assert!(run_local_graph(&graph(), &[&[0; 3]], DEVICE, &profile(), JOB, no_io).is_err());

    let mut b = GraphBuilder::new();
    let large = b.input(DType::F32, Shape::from(&[4 * 1024 * 1024]));
    for _ in 0..5 {
        b.output(&large);
    }
    assert!(run_local_graph(&b.build().unwrap(), &[&[]], DEVICE, &profile(), JOB, no_io).is_err());
}

#[test]
fn all_combinations_of_release_faults_match_the_reservation_ledger() {
    for primary_fault in 0..=8 {
        let reservations = if primary_fault == 0 {
            4
        } else {
            (primary_fault - 1).min(4)
        };
        let first_release = if primary_fault == 0 {
            9
        } else {
            primary_fault + 1
        };
        for mask in 0..1 << reservations {
            let mut faults: Vec<_> = (0..reservations)
                .filter(|bit| mask & (1 << bit) != 0)
                .map(|bit| first_release + bit)
                .collect();
            if primary_fault > 0 {
                faults.push(primary_fault);
            }
            let mut endpoint = Endpoint {
                fault_calls: faults,
                ..Default::default()
            };
            let expected: Vec<_> = (0..reservations)
                .filter(|bit| mask & (1 << bit) != 0)
                .map(|bit| BufferId(100 + (reservations - bit) as u64))
                .collect();
            match run(&mut endpoint) {
                Ok(_) => assert_eq!((primary_fault, mask), (0, 0)),
                Err(error) => {
                    assert_eq!(error.unreleased, expected);
                    assert_eq!(error.failure.is_some(), primary_fault > 0);
                }
            }
            assert_eq!(endpoint.live, expected.into_iter().collect());
        }
    }
}

#[test]
fn structured_malformed_graph_mutations_never_reach_the_endpoint() {
    let mut seed = 19_u32;
    for _ in 0..4096 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let bad_id = TensorId(seed | 0x8000_0000);
        let mut bad = graph();
        match seed % 8 {
            0 => bad.constants[0].tensor.id = bad_id,
            1 => bad.inputs[0].id = bad_id,
            2 => bad.tensors[2].id = bad_id,
            3 => bad.constants[0].bytes.push(0),
            4 => bad.outputs.push(bad_id),
            5 => bad.ops[1] = bad.ops[0].clone(),
            6 => bad.tensors[1].shape = Shape::from(&[u32::MAX, u32::MAX]),
            7 => bad.inputs.push(bad.inputs[0].clone()),
            _ => unreachable!(),
        }
        let result = run_local_graph(&bad, &[&[0; 4]], DEVICE, &profile(), JOB, |_| {
            panic!("invalid graph touched an endpoint")
        });
        assert_eq!(
            local_graph_storage_from_descriptors(&bad, &profile()).unwrap_err(),
            result.unwrap_err().failure.unwrap()
        );
    }
}

#[test]
fn profile_rejects_unsupported_op_dtype_and_extent_before_reservation() {
    let never = |_| panic!("unsupported graph touched the endpoint");
    let mut b = GraphBuilder::new();
    let x = b.input(DType::U8, Shape::from(&[4]));
    b.output(&x);
    let u8_graph = b.build().unwrap();
    let e = run_local_graph(&u8_graph, &[&[0; 4]], DEVICE, &profile(), JOB, never).unwrap_err();
    assert_eq!(e.failure, Some(LocalRunFailure::UnsupportedProfile));

    let mut no_add = profile();
    no_add.supported_ops = 1_u32 << graph().ops[0].wire_tag();
    let e = run_local_graph(&graph(), &[&[0; 4]], DEVICE, &no_add, JOB, never).unwrap_err();
    assert_eq!(e.failure, Some(LocalRunFailure::UnsupportedProfile));

    let mut no_vectors = profile();
    no_vectors.max_tensor_rank = 0;
    let e = run_local_graph(&graph(), &[&[0; 4]], DEVICE, &no_vectors, JOB, never).unwrap_err();
    assert_eq!(e.failure, Some(LocalRunFailure::UnsupportedProfile));

    let mut small = profile();
    small.max_dim = 3;
    small.supported_dtypes = u8::MAX;
    let e = run_local_graph(&u8_graph, &[&[0; 4]], DEVICE, &small, JOB, never).unwrap_err();
    assert_eq!(e.failure, Some(LocalRunFailure::UnsupportedProfile));
}

#[test]
fn repeated_reduction_axes_are_rejected_before_device_work() {
    let mut b = GraphBuilder::new();
    let x = b.input(DType::F32, Shape::from(&[2]));
    let mean = b.reduce_mean(&x, vec![0, 0], false);
    b.output(&mean);
    let g = b.build().unwrap();
    let error = run_local_graph(&g, &[&[0; 8]], DEVICE, &profile(), JOB, |_| {
        panic!("repeated axes reached the endpoint")
    })
    .unwrap_err();
    assert_eq!(error.failure, Some(LocalRunFailure::InvalidGraph));
}

#[test]
fn timing_records_reference_distinct_compute_operations() {
    for indices in [&[0][..], &[5], &[1, 1], &[1, 3, 1]] {
        let timings = indices
            .iter()
            .map(|&op_index| OpTiming { op_index, ns: 1 })
            .collect();
        let mut endpoint = Endpoint {
            replace: Some((
                6,
                Reply::DispatchDone {
                    job_id: JOB,
                    timings,
                },
            )),
            ..Default::default()
        };
        let error = run(&mut endpoint).unwrap_err();
        assert_eq!(error.failure, Some(LocalRunFailure::Dispatch));
        assert!(error.unreleased.is_empty());
        assert!(endpoint.live.is_empty());
    }
}
