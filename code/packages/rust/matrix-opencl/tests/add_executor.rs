mod support;

use std::cell::RefCell;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};

use compute_ir::{
    BufferId, ComputeGraph, ExecutorId, OpTiming, PlacedConstant, PlacedOp, PlacedTensor,
    Residency, WIRE_FORMAT_VERSION,
};
use executor_protocol::{block_on, ErrorCode, ExecutorRequest, ExecutorResponse, Transport};
use matrix_ir::{DType, Op, Shape, TensorId};
use matrix_opencl::{profile, AddDevice, DeviceError, MulDevice, OpenClExecutor};
use matrix_runtime::Runtime;

#[derive(Default)]
struct Counters {
    allocations: AtomicUsize,
    uploads: AtomicUsize,
    downloads: AtomicUsize,
    fail_allocate: AtomicBool,
    fail_upload: AtomicBool,
    fail_download: AtomicBool,
    fail_on_add: AtomicUsize,
    fail_mul: AtomicBool,
    mul_calls: AtomicUsize,
    calls: AtomicUsize,
    releases: AtomicUsize,
}

impl Counters {
    fn driver_calls(&self) -> [usize; 6] {
        [
            &self.allocations,
            &self.uploads,
            &self.downloads,
            &self.calls,
            &self.mul_calls,
            &self.releases,
        ]
        .map(|counter| counter.load(Ordering::Relaxed))
    }
}

struct MockBuffer {
    counters: Arc<Counters>,
    bytes: RefCell<Vec<u8>>,
}

impl Drop for MockBuffer {
    fn drop(&mut self) {
        self.counters.releases.fetch_add(1, Ordering::Relaxed);
    }
}

struct MockDevice(Arc<Counters>);

impl AddDevice for MockDevice {
    type Buffer = MockBuffer;

    fn allocate(&mut self, bytes: usize) -> Result<Self::Buffer, DeviceError> {
        self.0.allocations.fetch_add(1, Ordering::Relaxed);
        if self.0.fail_allocate.load(Ordering::Relaxed) {
            return Err(DeviceError::Call {
                operation: "injected allocation",
                code: -5,
            });
        }
        Ok(MockBuffer {
            counters: Arc::clone(&self.0),
            bytes: RefCell::new(vec![0; bytes]),
        })
    }

    fn upload(
        &mut self,
        buffer: &Self::Buffer,
        offset: usize,
        data: &[u8],
    ) -> Result<(), DeviceError> {
        self.0.uploads.fetch_add(1, Ordering::Relaxed);
        if self.0.fail_upload.load(Ordering::Relaxed) {
            return Err(DeviceError::Call {
                operation: "injected upload",
                code: -5,
            });
        }
        buffer.bytes.borrow_mut()[offset..offset + data.len()].copy_from_slice(data);
        Ok(())
    }

    fn download(
        &mut self,
        buffer: &Self::Buffer,
        offset: usize,
        data: &mut [u8],
    ) -> Result<(), DeviceError> {
        self.0.downloads.fetch_add(1, Ordering::Relaxed);
        data.copy_from_slice(&buffer.bytes.borrow()[offset..offset + data.len()]);
        if self.0.fail_download.load(Ordering::Relaxed) {
            return Err(DeviceError::Call {
                operation: "injected download",
                code: -5,
            });
        }

        Ok(())
    }

    fn add(
        &mut self,
        lhs: &Self::Buffer,
        rhs: &Self::Buffer,
        output: &Self::Buffer,
        elements: usize,
    ) -> Result<(), DeviceError> {
        let call = self.0.calls.fetch_add(1, Ordering::Relaxed) + 1;
        let left = lhs.bytes.borrow();
        let right = rhs.bytes.borrow();
        let mut target = output.bytes.borrow_mut();
        for index in 0..elements {
            let range = 4 * index..4 * index + 4;
            let a = f32::from_le_bytes(left[range.clone()].try_into().unwrap());
            let b = f32::from_le_bytes(right[range.clone()].try_into().unwrap());
            target[range].copy_from_slice(&(a + b).to_le_bytes());
        }
        if self.0.fail_on_add.load(Ordering::Relaxed) == call {
            return Err(DeviceError::Call {
                operation: "injected Add",
                code: -5,
            });
        }
        Ok(())
    }
}

impl MulDevice for MockDevice {
    fn mul(
        &mut self,
        lhs: &Self::Buffer,
        rhs: &Self::Buffer,
        output: &Self::Buffer,
        elements: usize,
    ) -> Result<(), DeviceError> {
        self.0.mul_calls.fetch_add(1, Ordering::Relaxed);
        let lhs = lhs.bytes.borrow();
        let rhs = rhs.bytes.borrow();
        let mut output = output.bytes.borrow_mut();
        for index in 0..elements {
            let range = 4 * index..4 * index + 4;
            let a = f32::from_le_bytes(lhs[range.clone()].try_into().unwrap());
            let b = f32::from_le_bytes(rhs[range.clone()].try_into().unwrap());
            output[range].copy_from_slice(&(a * b).to_le_bytes());
        }
        if self.0.fail_mul.load(Ordering::Relaxed) {
            return Err(DeviceError::Call {
                operation: "injected Mul after write",
                code: -5,
            });
        }
        Ok(())
    }
}

fn bytes(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn fixture(cpu: &Arc<OpenClExecutor<MockDevice>>, width: u32) -> (BufferId, ComputeGraph) {
    let source = cpu.handle(ExecutorRequest::AllocBuffer {
        bytes: 4 * u64::from(width),
    });
    let ExecutorResponse::BufferAllocated { buffer } = source else {
        panic!("unexpected buffer response: {source:?}");
    };
    let r = |buffer| Residency {
        executor: cpu.executor_id(),
        buffer,
    };
    let tensor = |id, buffer| PlacedTensor {
        id: TensorId(id),
        dtype: DType::F32,
        shape: Shape::from(&[width, 1]),
        residency: r(buffer),
    };
    let input = tensor(0, buffer);
    let bias = tensor(1, BufferId(100));
    let output = tensor(2, BufferId(101));
    let graph = ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: vec![input.clone()],
        outputs: vec![output.clone(), output.clone()],
        constants: vec![PlacedConstant {
            tensor: bias.id,
            bytes: bytes(&vec![2.0; width as usize]),
            residency: bias.residency,
        }],
        ops: vec![
            PlacedOp::Alloc {
                residency: output.residency,
                bytes: 4 * u64::from(width),
            },
            PlacedOp::Compute {
                op: Op::Add {
                    lhs: input.id,
                    rhs: bias.id,
                    output: output.id,
                },
                executor: cpu.executor_id(),
                timing: OpTiming { estimated_ns: 0 },
            },
        ],
        tensors: vec![input, bias, output],
    };
    graph.validate().unwrap();
    (buffer, graph)
}

fn make(counters: &Arc<Counters>) -> Arc<OpenClExecutor<MockDevice>> {
    let mut profile_cpu = profile();
    profile_cpu.kind = "cpu".to_owned();
    let mut runtime = Runtime::new(profile_cpu);
    Arc::new(OpenClExecutor::attach(MockDevice(Arc::clone(counters)), &mut runtime).unwrap())
}

#[test]
fn typed_transport_dispatches_literal_bias_and_output_alias() {
    let counters = Arc::new(Counters::default());
    let device = make(&counters);
    let (input, graph) = fixture(&device, 3);
    let transport = device.transport();
    let submit = |request| block_on(transport.request(request)).unwrap();
    assert_eq!(
        submit(ExecutorRequest::UploadBuffer {
            buffer: input,
            offset: 0,
            data: bytes(&[-4.0, 1.0, 3.0])
        }),
        ExecutorResponse::BufferUploaded { buffer: input }
    );
    let output = graph.outputs[0].residency.buffer;
    assert!(matches!(
        submit(ExecutorRequest::Dispatch { job_id: 3, graph }),
        ExecutorResponse::DispatchDone { job_id: 3, .. }
    ));
    assert_eq!(
        submit(ExecutorRequest::DownloadBuffer {
            buffer: output,
            offset: 0,
            len: 12
        }),
        ExecutorResponse::BufferData {
            buffer: output,
            data: bytes(&[-2.0, 3.0, 5.0])
        }
    );
    assert_eq!(counters.calls.load(Ordering::Relaxed), 1);
}

#[test]
fn driver_failure_drops_unpublished_results_and_retries_same_graph() {
    let counters = Arc::new(Counters::default());
    let device = make(&counters);
    let (input, graph) = fixture(&device, 3);
    let upload = device.handle(ExecutorRequest::UploadBuffer {
        buffer: input,
        offset: 0,
        data: bytes(&[-4.0, 1.0, 3.0]),
    });
    assert!(matches!(upload, ExecutorResponse::BufferUploaded { .. }));
    let output = graph.outputs[0].residency.buffer;
    counters.fail_on_add.store(1, Ordering::Relaxed);
    assert!(matches!(
        device.handle(ExecutorRequest::Dispatch {
            job_id: 4,
            graph: graph.clone()
        }),
        ExecutorResponse::Error {
            job_id: Some(4),
            ..
        }
    ));
    assert_eq!(counters.releases.load(Ordering::Relaxed), 2);
    assert!(matches!(
        device.handle(ExecutorRequest::DownloadBuffer {
            buffer: output,
            offset: 0,
            len: 12
        }),
        ExecutorResponse::Error { .. }
    ));
    assert_eq!(
        device.handle(ExecutorRequest::DownloadBuffer {
            buffer: input,
            offset: 0,
            len: 12
        }),
        ExecutorResponse::BufferData {
            buffer: input,
            data: bytes(&[-4.0, 1.0, 3.0])
        }
    );
    counters.fail_on_add.store(0, Ordering::Relaxed);
    assert!(matches!(
        device.handle(ExecutorRequest::Dispatch { job_id: 5, graph }),
        ExecutorResponse::DispatchDone { job_id: 5, .. }
    ));
}

#[test]
fn zero_extent_and_unsupported_operations_do_not_call_driver_kernel() {
    let counters = Arc::new(Counters::default());
    let device = make(&counters);
    let (_, graph) = fixture(&device, 0);
    assert!(matches!(
        device.handle(ExecutorRequest::Dispatch { job_id: 6, graph }),
        ExecutorResponse::DispatchDone { job_id: 6, .. }
    ));
    let (_, mut unsupported) = fixture(&device, 1);
    let PlacedOp::Compute { op, .. } = &mut unsupported.ops[1] else {
        unreachable!()
    };
    *op = Op::Neg {
        input: TensorId(0),
        output: TensorId(2),
    };
    assert!(matches!(
        device.handle(ExecutorRequest::Dispatch {
            job_id: 7,
            graph: unsupported
        }),
        ExecutorResponse::Error {
            job_id: Some(7),
            ..
        }
    ));
    assert_eq!(counters.calls.load(Ordering::Relaxed), 0);
}

#[test]
fn shared_named_fixture_matches_the_ordinary_cpu_fallback() {
    let counters = Arc::new(Counters::default());
    let fixture = support::named_fixture();
    assert_eq!(fixture.input_name, "reading");
    assert_eq!(fixture.output_names.len(), 2);
    let expected = support::cpu(&fixture);
    let device = make(&counters);
    assert_eq!(support::replay(&fixture, &device), expected);
}

#[test]
fn unavailable_driver_does_not_register_and_cpu_runs_the_same_artifact() {
    let mut runtime = Runtime::new(matrix_cpu::profile());
    let refused: Result<MockDevice, _> = Err(DeviceError::Unavailable("injected device refusal"));
    let result = refused.and_then(|device| OpenClExecutor::attach(device, &mut runtime));
    assert!(matches!(result, Err(DeviceError::Unavailable(_))));
    assert_eq!(runtime.executors().len(), 1);
    assert_eq!(runtime.executors()[0].kind, "cpu");
    let fixture = support::named_fixture();
    assert_eq!(support::cpu(&fixture).len(), 2);
}

#[test]
fn allocation_upload_and_download_faults_keep_the_owned_input_and_allow_retry() {
    let counters = Arc::new(Counters::default());
    let device = make(&counters);
    let (input, graph) = fixture(&device, 2);
    let upload = |values| ExecutorRequest::UploadBuffer {
        buffer: input,
        offset: 0,
        data: bytes(values),
    };
    let download = || ExecutorRequest::DownloadBuffer {
        buffer: input,
        offset: 0,
        len: 8,
    };
    let dispatch = |job_id| ExecutorRequest::Dispatch {
        job_id,
        graph: graph.clone(),
    };
    assert_eq!(
        device.handle(upload(&[3.0, 4.0])),
        ExecutorResponse::BufferUploaded { buffer: input }
    );

    counters.fail_allocate.store(true, Ordering::Relaxed);
    assert!(matches!(
        device.handle(dispatch(21)),
        ExecutorResponse::Error {
            job_id: Some(21),
            ..
        }
    ));
    counters.fail_allocate.store(false, Ordering::Relaxed);
    assert_eq!(counters.releases.load(Ordering::Relaxed), 0);

    counters.fail_upload.store(true, Ordering::Relaxed);
    assert!(matches!(
        device.handle(upload(&[-7.0, -8.0])),
        ExecutorResponse::Error { .. }
    ));
    assert!(matches!(
        device.handle(dispatch(22)),
        ExecutorResponse::Error {
            job_id: Some(22),
            ..
        }
    ));
    counters.fail_upload.store(false, Ordering::Relaxed);
    assert_eq!(counters.releases.load(Ordering::Relaxed), 1);
    assert_eq!(counters.calls.load(Ordering::Relaxed), 0);

    counters.fail_download.store(true, Ordering::Relaxed);
    assert!(matches!(
        device.handle(download()),
        ExecutorResponse::Error { .. }
    ));
    counters.fail_download.store(false, Ordering::Relaxed);
    assert_eq!(
        device.handle(download()),
        ExecutorResponse::BufferData {
            buffer: input,
            data: bytes(&[3.0, 4.0])
        }
    );
    assert!(matches!(
        device.handle(dispatch(23)),
        ExecutorResponse::DispatchDone { job_id: 23, .. }
    ));
}

#[test]
fn second_completion_fault_discards_both_results_and_defers_the_input_free() {
    let counters = Arc::new(Counters::default());
    let device = make(&counters);
    let (input, mut graph) = fixture(&device, 2);
    assert_eq!(
        device.handle(ExecutorRequest::UploadBuffer {
            buffer: input,
            offset: 0,
            data: bytes(&[-4.0, 3.0])
        }),
        ExecutorResponse::BufferUploaded { buffer: input }
    );
    let first = graph.outputs[0].residency.buffer;
    let final_buffer = BufferId(102);
    let mut result = graph.outputs[0].clone();
    result.id = TensorId(3);
    result.residency.buffer = final_buffer;
    graph.ops.push(PlacedOp::Free {
        residency: graph.inputs[0].residency,
    });
    graph.ops.push(PlacedOp::Alloc {
        residency: result.residency,
        bytes: 8,
    });
    graph.ops.push(PlacedOp::Compute {
        op: Op::Add {
            lhs: TensorId(2),
            rhs: TensorId(1),
            output: result.id,
        },
        executor: result.residency.executor,
        timing: OpTiming { estimated_ns: 0 },
    });
    graph.tensors.push(result.clone());
    graph.outputs = vec![result];
    graph.validate().unwrap();
    let download = |buffer| ExecutorRequest::DownloadBuffer {
        buffer,
        offset: 0,
        len: 8,
    };

    counters.fail_on_add.store(2, Ordering::Relaxed);
    assert!(matches!(
        device.handle(ExecutorRequest::Dispatch {
            job_id: 29,
            graph: graph.clone()
        }),
        ExecutorResponse::Error {
            job_id: Some(29),
            ..
        }
    ));
    assert_eq!(counters.calls.load(Ordering::Relaxed), 2);
    assert_eq!(counters.releases.load(Ordering::Relaxed), 3);
    for unpublished in [first, final_buffer] {
        assert!(matches!(
            device.handle(download(unpublished)),
            ExecutorResponse::Error { .. }
        ));
    }
    assert_eq!(
        device.handle(download(input)),
        ExecutorResponse::BufferData {
            buffer: input,
            data: bytes(&[-4.0, 3.0])
        }
    );

    counters.fail_on_add.store(0, Ordering::Relaxed);
    assert!(matches!(
        device.handle(ExecutorRequest::Dispatch { job_id: 30, graph }),
        ExecutorResponse::DispatchDone { job_id: 30, .. }
    ));
    assert_eq!(counters.calls.load(Ordering::Relaxed), 4);
    assert!(matches!(
        device.handle(download(input)),
        ExecutorResponse::Error { .. }
    ));
    assert_eq!(
        device.handle(download(final_buffer)),
        ExecutorResponse::BufferData {
            buffer: final_buffer,
            data: bytes(&[0.0, 7.0])
        }
    );
}

#[test]
fn device_calls_start_only_after_admission() {
    let counters = Arc::new(Counters::default());
    let device = make(&counters);
    let (_, graph) = fixture(&device, 2);
    let initial_allocations = counters.allocations.load(Ordering::Relaxed);

    let mut oversized = graph.clone();
    let PlacedOp::Alloc { bytes, .. } = &mut oversized.ops[0] else {
        unreachable!()
    };
    *bytes = 16 * 1024 * 1024 + 1;
    assert!(matches!(
        device.handle(ExecutorRequest::Dispatch {
            job_id: 31,
            graph: oversized
        }),
        ExecutorResponse::Error {
            code: ErrorCode::OUT_OF_MEMORY,
            ..
        }
    ));

    let mut incomplete = graph.clone();
    let PlacedOp::Alloc { bytes, .. } = &mut incomplete.ops[0] else {
        unreachable!()
    };
    *bytes = 4;
    assert!(matches!(
        device.handle(ExecutorRequest::Dispatch {
            job_id: 32,
            graph: incomplete
        }),
        ExecutorResponse::Error {
            code: ErrorCode::RUNTIME_ERROR,
            ..
        }
    ));
    assert_eq!(
        counters.allocations.load(Ordering::Relaxed),
        initial_allocations
    );
    assert_eq!(counters.calls.load(Ordering::Relaxed), 0);
    assert!(matches!(
        device.handle(ExecutorRequest::Dispatch { job_id: 33, graph }),
        ExecutorResponse::DispatchDone { job_id: 33, .. }
    ));
}

fn reserve<D: AddDevice>(executor: &OpenClExecutor<D>, bytes: u64) -> BufferId {
    let request = executor.handle(ExecutorRequest::AllocBuffer { bytes });
    let ExecutorResponse::BufferAllocated { buffer } = request else {
        panic!("reservation refused: {request:?}");
    };
    buffer
}

fn reserved_outputs(graph: &mut ComputeGraph, literal: BufferId, result: BufferId) {
    graph.constants[0].residency.buffer = literal;
    graph.tensors[1].residency.buffer = literal;
    graph.tensors[2].residency.buffer = result;
    for output in &mut graph.outputs {
        output.residency.buffer = result;
    }
    let PlacedOp::Alloc { residency, .. } = &mut graph.ops[0] else {
        unreachable!()
    };
    residency.buffer = result;
    graph.validate().unwrap();
}

#[test]
fn reserved_literal_and_output_resize_only_commit_after_success() {
    let counters = Arc::new(Counters::default());
    let device = make(&counters);
    let (input, mut graph) = fixture(&device, 2);
    let literal = reserve(&device, 8);
    let result = reserve(&device, 1);
    let unrelated = reserve(&device, 8);
    for (buffer, values) in [(input, [3.0, 4.0]), (unrelated, [50.0, 60.0])] {
        assert_eq!(
            device.handle(ExecutorRequest::UploadBuffer {
                buffer,
                offset: 0,
                data: bytes(&values)
            }),
            ExecutorResponse::BufferUploaded { buffer }
        );
    }
    reserved_outputs(&mut graph, literal, result);

    counters.fail_on_add.store(1, Ordering::Relaxed);
    assert!(matches!(
        device.handle(ExecutorRequest::Dispatch {
            job_id: 41,
            graph: graph.clone()
        }),
        ExecutorResponse::Error {
            job_id: Some(41),
            ..
        }
    ));
    assert_eq!(counters.calls.load(Ordering::Relaxed), 1);
    assert_eq!(counters.releases.load(Ordering::Relaxed), 2);
    let download = |buffer, len| ExecutorRequest::DownloadBuffer {
        buffer,
        offset: 0,
        len,
    };
    assert_eq!(
        device.handle(download(literal, 8)),
        ExecutorResponse::BufferData {
            buffer: literal,
            data: vec![0; 8]
        }
    );
    assert_eq!(
        device.handle(download(result, 1)),
        ExecutorResponse::BufferData {
            buffer: result,
            data: vec![0]
        }
    );
    assert!(matches!(
        device.handle(download(result, 8)),
        ExecutorResponse::Error { .. }
    ));

    counters.fail_on_add.store(0, Ordering::Relaxed);
    assert!(matches!(
        device.handle(ExecutorRequest::Dispatch { job_id: 42, graph }),
        ExecutorResponse::DispatchDone { job_id: 42, .. }
    ));
    assert_eq!(
        device.handle(download(result, 8)),
        ExecutorResponse::BufferData {
            buffer: result,
            data: bytes(&[5.0, 6.0])
        }
    );
    assert_eq!(
        device.handle(download(unrelated, 8)),
        ExecutorResponse::BufferData {
            buffer: unrelated,
            data: bytes(&[50.0, 60.0])
        }
    );
}

#[test]
fn uploaded_unrelated_buffer_cannot_be_taken_as_a_result_reservation() {
    let counters = Arc::new(Counters::default());
    let device = make(&counters);
    let (_, mut graph) = fixture(&device, 2);
    let literal = reserve(&device, 8);
    let unrelated = reserve(&device, 8);
    assert_eq!(
        device.handle(ExecutorRequest::UploadBuffer {
            buffer: unrelated,
            offset: 0,
            data: bytes(&[50.0, 60.0])
        }),
        ExecutorResponse::BufferUploaded { buffer: unrelated }
    );
    reserved_outputs(&mut graph, literal, unrelated);
    assert!(matches!(
        device.handle(ExecutorRequest::Dispatch { job_id: 43, graph }),
        ExecutorResponse::Error {
            job_id: Some(43),
            ..
        }
    ));
    assert_eq!(counters.calls.load(Ordering::Relaxed), 0);
    assert_eq!(
        device.handle(ExecutorRequest::DownloadBuffer {
            buffer: unrelated,
            offset: 0,
            len: 8
        }),
        ExecutorResponse::BufferData {
            buffer: unrelated,
            data: bytes(&[50.0, 60.0])
        }
    );
}

#[test]
fn freeing_a_staged_replacement_also_releases_the_original_reservation() {
    let counters = Arc::new(Counters::default());
    let device = make(&counters);
    let (_, mut graph) = fixture(&device, 2);
    let literal = reserve(&device, 8);
    let result = reserve(&device, 8);
    reserved_outputs(&mut graph, literal, result);
    graph.ops.push(PlacedOp::Free {
        residency: graph.constants[0].residency,
    });
    graph.validate().unwrap();

    assert!(matches!(
        device.handle(ExecutorRequest::Dispatch { job_id: 44, graph }),
        ExecutorResponse::DispatchDone { job_id: 44, .. }
    ));
    assert!(matches!(
        device.handle(ExecutorRequest::DownloadBuffer {
            buffer: literal,
            offset: 0,
            len: 8
        }),
        ExecutorResponse::Error { .. }
    ));
    assert_eq!(counters.releases.load(Ordering::Relaxed), 3);
    assert_eq!(
        device.handle(ExecutorRequest::DownloadBuffer {
            buffer: result,
            offset: 0,
            len: 8
        }),
        ExecutorResponse::BufferData {
            buffer: result,
            data: bytes(&[2.0, 2.0])
        }
    );
}

fn mixed_fixture(device: &Arc<OpenClExecutor<MockDevice>>, width: u32) -> (BufferId, ComputeGraph) {
    let (input, mut graph) = fixture(device, width);
    let product = PlacedTensor {
        id: TensorId(3),
        residency: Residency {
            executor: device.executor_id(),
            buffer: BufferId(102),
        },
        ..graph.tensors[2].clone()
    };
    graph.ops.push(PlacedOp::Alloc {
        residency: product.residency,
        bytes: u64::from(width) * 4,
    });
    graph.ops.push(PlacedOp::Compute {
        op: Op::Mul {
            lhs: TensorId(2),
            rhs: TensorId(1),
            output: product.id,
        },
        executor: device.executor_id(),
        timing: OpTiming { estimated_ns: 0 },
    });
    graph.tensors.push(product.clone());
    graph.outputs.push(product);
    graph.validate().unwrap();
    (input, graph)
}

fn with_mul(counters: &Arc<Counters>, runtime: &mut Runtime) -> Arc<OpenClExecutor<MockDevice>> {
    Arc::new(OpenClExecutor::attach_with_mul(MockDevice(Arc::clone(counters)), runtime).unwrap())
}

#[test]
fn add_only_attachment_rejects_late_mul_before_any_driver_work() {
    let counters = Arc::new(Counters::default());
    let mut runtime = Runtime::new(matrix_cpu::profile());
    let device =
        Arc::new(OpenClExecutor::attach(MockDevice(Arc::clone(&counters)), &mut runtime).unwrap());
    let (_, graph) = mixed_fixture(&device, 1);
    let add_profile = profile();
    assert_eq!(runtime.executors()[1].profile, add_profile);
    assert_eq!(
        device.handle(ExecutorRequest::Heartbeat),
        ExecutorResponse::Alive {
            profile: add_profile
        }
    );
    let allocations = counters.allocations.load(Ordering::Relaxed);
    assert!(matches!(
        device.handle(ExecutorRequest::Dispatch { job_id: 51, graph }),
        ExecutorResponse::Error {
            code: ErrorCode::NOT_IMPLEMENTED,
            job_id: Some(51),
            ..
        }
    ));
    assert_eq!(counters.allocations.load(Ordering::Relaxed), allocations);
    assert_eq!(counters.calls.load(Ordering::Relaxed), 0);
    assert_eq!(counters.mul_calls.load(Ordering::Relaxed), 0);
}

#[test]
fn mul_profile_and_zero_extent_use_the_same_opt_in() {
    let counters = Arc::new(Counters::default());
    let mut runtime = Runtime::new(matrix_cpu::profile());
    let device = with_mul(&counters, &mut runtime);
    let (_, graph) = mixed_fixture(&device, 0);
    let mut expected = profile();
    let PlacedOp::Compute { op, .. } = &graph.ops[3] else {
        panic!("missing Mul")
    };
    expected.supported_ops |= 1 << op.wire_tag();
    assert_eq!(runtime.executors()[1].profile, expected);
    assert_eq!(
        device.handle(ExecutorRequest::Heartbeat),
        ExecutorResponse::Alive { profile: expected }
    );
    assert!(matches!(
        device.handle(ExecutorRequest::Dispatch { job_id: 52, graph }),
        ExecutorResponse::DispatchDone { job_id: 52, timings }
        if timings.iter().map(|op| op.op_index).collect::<Vec<_>>() == [1, 3]
    ));
    assert_eq!(counters.allocations.load(Ordering::Relaxed), 0);
    assert_eq!(counters.calls.load(Ordering::Relaxed), 0);
    assert_eq!(counters.mul_calls.load(Ordering::Relaxed), 0);
}

#[test]
fn mul_write_failure_discards_prior_add_and_defers_input_free_until_retry() {
    let counters = Arc::new(Counters::default());
    let mut runtime = Runtime::new(matrix_cpu::profile());
    let device = with_mul(&counters, &mut runtime);
    let (input, mut graph) = mixed_fixture(&device, 1);
    graph.ops.insert(
        2,
        PlacedOp::Free {
            residency: graph.inputs[0].residency,
        },
    );
    graph.validate().unwrap();
    assert_eq!(
        device.handle(ExecutorRequest::UploadBuffer {
            buffer: input,
            offset: 0,
            data: bytes(&[3.0])
        }),
        ExecutorResponse::BufferUploaded { buffer: input }
    );
    let download = |buffer| {
        device.handle(ExecutorRequest::DownloadBuffer {
            buffer,
            offset: 0,
            len: 4,
        })
    };
    counters.fail_mul.store(true, Ordering::Relaxed);
    assert!(matches!(
        device.handle(ExecutorRequest::Dispatch {
            job_id: 53,
            graph: graph.clone()
        }),
        ExecutorResponse::Error {
            code: ErrorCode::RUNTIME_ERROR,
            job_id: Some(53),
            ..
        }
    ));
    assert_eq!(counters.calls.load(Ordering::Relaxed), 1);
    assert_eq!(counters.mul_calls.load(Ordering::Relaxed), 1);
    assert_eq!(counters.releases.load(Ordering::Relaxed), 3);
    assert_eq!(
        download(input),
        ExecutorResponse::BufferData {
            buffer: input,
            data: bytes(&[3.0])
        }
    );
    for buffer in [BufferId(101), BufferId(102)] {
        assert!(matches!(download(buffer), ExecutorResponse::Error { .. }));
    }
    counters.fail_mul.store(false, Ordering::Relaxed);
    assert!(matches!(
        device.handle(ExecutorRequest::Dispatch { job_id: 54, graph }),
        ExecutorResponse::DispatchDone { job_id: 54, timings }
        if timings.iter().map(|op| op.op_index).collect::<Vec<_>>() == [1, 4]
    ));
    assert!(matches!(download(input), ExecutorResponse::Error { .. }));
    assert_eq!(
        download(BufferId(101)),
        ExecutorResponse::BufferData {
            buffer: BufferId(101),
            data: bytes(&[5.0])
        }
    );
    assert_eq!(
        download(BufferId(102)),
        ExecutorResponse::BufferData {
            buffer: BufferId(102),
            data: bytes(&[10.0])
        }
    );
}

#[test]
fn mul_requires_exact_equal_shapes_even_when_its_byte_extent_matches() {
    let counters = Arc::new(Counters::default());
    let mut runtime = Runtime::new(matrix_cpu::profile());
    let device = with_mul(&counters, &mut runtime);
    let (_, mut graph) = mixed_fixture(&device, 1);
    graph.tensors[3].shape = Shape::from(&[1]);
    graph.outputs[2] = graph.tensors[3].clone();
    let allocations = counters.allocations.load(Ordering::Relaxed);
    assert!(matches!(
        device.handle(ExecutorRequest::Dispatch { job_id: 55, graph }),
        ExecutorResponse::Error {
            code: ErrorCode::RUNTIME_ERROR,
            job_id: Some(55),
            ..
        }
    ));
    assert_eq!(counters.allocations.load(Ordering::Relaxed), allocations);
    assert_eq!(counters.calls.load(Ordering::Relaxed), 0);
    assert_eq!(counters.mul_calls.load(Ordering::Relaxed), 0);
}

#[test]
fn mixed_packet_can_keep_unused_foreign_and_non_f32_table_entries() {
    let counters = Arc::new(Counters::default());
    let mut runtime = Runtime::new(matrix_cpu::profile());
    let device = with_mul(&counters, &mut runtime);
    let (input, mut graph) = mixed_fixture(&device, 3);
    let output = graph.outputs[2].residency.buffer;
    // Use the same numeric buffer IDs as local bindings to ensure only the
    // actual binding references enter this packet's placement and budget.
    let mut foreign = graph.tensors[0].clone();
    foreign.id = TensorId(4);
    foreign.residency.executor = ExecutorId(0);
    foreign.dtype = DType::F64;
    foreign.shape = Shape::from(&[u32::MAX, 1, 1, 1, 1]);
    graph.tensors.push(foreign);

    let mut local_i32 = graph.tensors[1].clone();
    local_i32.dtype = DType::I32;
    for id in 5..256 {
        local_i32.id = TensorId(id);
        graph.tensors.push(local_i32.clone());
    }

    assert_eq!(
        device.handle(ExecutorRequest::UploadBuffer {
            buffer: input,
            offset: 0,
            data: bytes(&[-4.0, 1.0, 3.0]),
        }),
        ExecutorResponse::BufferUploaded { buffer: input }
    );
    assert!(matches!(
        device.handle(ExecutorRequest::Dispatch { job_id: 61, graph }),
        ExecutorResponse::DispatchDone { job_id: 61, .. }
    ));
    assert_eq!(
        device.handle(ExecutorRequest::DownloadBuffer {
            buffer: output,
            offset: 0,
            len: 12
        }),
        ExecutorResponse::BufferData {
            buffer: output,
            data: bytes(&[-4.0, 6.0, 10.0])
        }
    );
    assert_eq!(counters.calls.load(Ordering::Relaxed), 1);
    assert_eq!(counters.mul_calls.load(Ordering::Relaxed), 1);
}

#[test]
fn local_admission_checks_every_referenced_descriptor_before_driver_work() {
    let counters = Arc::new(Counters::default());
    let mut runtime = Runtime::new(matrix_cpu::profile());
    let device = with_mul(&counters, &mut runtime);
    let (_, graph) = mixed_fixture(&device, 3);
    let before = counters.driver_calls();
    let reject = |graph, expected| {
        let response = device.handle(ExecutorRequest::Dispatch { job_id: 62, graph });
        let ExecutorResponse::Error {
            code,
            job_id: Some(62),
            ..
        } = response
        else {
            panic!("unexpected response {response:?}");
        };
        assert_eq!(code, expected);
        assert_eq!(counters.driver_calls(), before);
    };

    let mut input = graph.clone();
    input.tensors[0].residency.executor = ExecutorId(0);
    input.inputs[0] = input.tensors[0].clone();
    reject(input, ErrorCode::NOT_IMPLEMENTED);

    let mut output = graph.clone();
    output.tensors[3].residency.executor = ExecutorId(0);
    output.outputs[2] = output.tensors[3].clone();
    reject(output, ErrorCode::NOT_IMPLEMENTED);

    let mut literal = graph.clone();
    literal.tensors[1].residency.executor = ExecutorId(0);
    literal.constants[0].residency = literal.tensors[1].residency;
    reject(literal, ErrorCode::NOT_IMPLEMENTED);

    let mut result = graph.clone();
    result.outputs.pop();
    result.tensors[3].dtype = DType::F64;
    reject(result, ErrorCode::NOT_IMPLEMENTED);

    for replace_left in [true, false] {
        let mut operand = graph.clone();
        operand.tensors.push(PlacedTensor {
            id: TensorId(4),
            residency: Residency {
                executor: ExecutorId(0),
                buffer: BufferId(100),
            },
            ..operand.tensors[1].clone()
        });
        let Some(PlacedOp::Compute {
            op: Op::Mul { lhs, rhs, .. },
            ..
        }) = operand.ops.last_mut()
        else {
            panic!("fixture must end with Mul");
        };
        if replace_left {
            *lhs = TensorId(4);
        } else {
            *rhs = TensorId(4);
        }
        reject(operand, ErrorCode::NOT_IMPLEMENTED);
    }

    for shape in [
        Shape::from(&[3, 1, 1, 1, 1]),
        Shape::from(&[65_536, 0]),
        Shape::from(&[4096, 2048]),
    ] {
        let mut oversized = graph.clone();
        oversized.tensors[1].shape = shape;
        reject(oversized, ErrorCode::OUT_OF_MEMORY);
    }
}

#[test]
fn unused_packet_entries_do_not_relax_structural_bounds_or_binding_checks() {
    let counters = Arc::new(Counters::default());
    let mut runtime = Runtime::new(matrix_cpu::profile());
    let device = with_mul(&counters, &mut runtime);
    let (_, graph) = mixed_fixture(&device, 3);
    let before = counters.driver_calls();
    let reject = |graph, expected| {
        let response = device.handle(ExecutorRequest::Dispatch { job_id: 63, graph });
        let ExecutorResponse::Error {
            code,
            job_id: Some(63),
            ..
        } = response
        else {
            panic!("unexpected response {response:?}");
        };
        assert_eq!(code, expected);
        assert_eq!(counters.driver_calls(), before);
    };

    let mut extra = graph.tensors[0].clone();
    extra.residency.executor = ExecutorId(0);
    let mut beyond_limit = graph.clone();
    for id in 4..257 {
        extra.id = TensorId(id);
        beyond_limit.tensors.push(extra.clone());
    }
    reject(beyond_limit, ErrorCode::OUT_OF_MEMORY);

    let mut invalid_slot = graph.clone();
    invalid_slot.tensors.push(extra);
    reject(invalid_slot, ErrorCode::RUNTIME_ERROR);

    let mut mismatched = graph.clone();
    mismatched.outputs[0].shape = Shape::from(&[3]);
    reject(mismatched, ErrorCode::RUNTIME_ERROR);

    let mut bad_constant = graph;
    bad_constant.constants[0].bytes.pop();
    reject(bad_constant, ErrorCode::RUNTIME_ERROR);
}
