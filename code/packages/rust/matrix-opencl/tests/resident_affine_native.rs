#![cfg(all(feature = "native-opencl", unix))]

use compute_ir::{
    BufferId, ComputeGraph, OpTiming, PlacedOp, PlacedTensor, Residency, WIRE_FORMAT_VERSION,
};
use executor_protocol::{ExecutorRequest as Request, ExecutorResponse as Reply};
use matrix_ir::{DType, Op, Shape, TensorId};
use matrix_opencl::native::{NativeAffineDevice, NativeMulDevice, OpenClLibrary};
use matrix_opencl::{DeviceError, OpenClExecutor, ResidentAffineError, ResidentAffinePlan};
use matrix_runtime::Runtime;

fn setup(device: NativeAffineDevice) -> OpenClExecutor<NativeAffineDevice> {
    let mut profile = matrix_opencl::profile();
    profile.kind = "cpu".into();
    OpenClExecutor::attach_with_mul(device, &mut Runtime::new(profile)).unwrap()
}

fn reserve(executor: &OpenClExecutor<NativeAffineDevice>, data: Option<f32>) -> BufferId {
    let Reply::BufferAllocated { buffer } = executor.handle(Request::AllocBuffer { bytes: 4 })
    else {
        panic!("expected a mock allocation")
    };
    if let Some(data) = data {
        assert_eq!(
            executor.handle(Request::UploadBuffer {
                buffer,
                offset: 0,
                data: data.to_le_bytes().into()
            }),
            Reply::BufferUploaded { buffer }
        );
    }
    buffer
}

fn raw_binary(
    executor: &OpenClExecutor<NativeAffineDevice>,
    buffers: [BufferId; 3],
    multiply: bool,
) -> f32 {
    let id = executor.executor_id();
    let tensors: Vec<_> = buffers
        .into_iter()
        .enumerate()
        .map(|(i, buffer)| PlacedTensor {
            id: TensorId(i as u32),
            dtype: DType::F32,
            shape: Shape::from(&[1]),
            residency: Residency {
                executor: id,
                buffer,
            },
        })
        .collect();
    let [a, b, output] = [TensorId(0), TensorId(1), TensorId(2)];
    let op = if multiply {
        Op::Mul {
            lhs: a,
            rhs: b,
            output,
        }
    } else {
        Op::Add {
            lhs: a,
            rhs: b,
            output,
        }
    };
    let graph = ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: tensors[..2].to_vec(),
        outputs: tensors[2..].to_vec(),
        constants: Vec::new(),
        ops: vec![
            PlacedOp::Alloc {
                residency: tensors[2].residency,
                bytes: 4,
            },
            PlacedOp::Compute {
                op,
                executor: id,
                timing: OpTiming { estimated_ns: 0 },
            },
        ],
        tensors,
    };
    assert!(matches!(
        executor.handle(Request::Dispatch { job_id: 77, graph }),
        Reply::DispatchDone { job_id: 77, .. }
    ));
    let Reply::BufferData { data, .. } = executor.handle(Request::DownloadBuffer {
        buffer: buffers[2],
        offset: 0,
        len: 4,
    }) else {
        panic!("expected an ordinary raw readback")
    };
    f32::from_le_bytes(data.try_into().unwrap())
}

#[test]
#[ignore = "requires an explicitly built and selected mock OpenCL driver"]
fn native_affine_checks_kernel_and_cleanup_events_without_changing_raw_binary_requests() {
    let path = std::env::var_os("OPENCL_MOCK_LIBRARY").expect("absolute mock driver path");
    assert!(std::path::Path::new(&path).is_absolute());
    let probe = unsafe { OpenClLibrary::new(&path) }.unwrap();
    let counter = |name| unsafe { probe.get::<unsafe extern "C" fn() -> u32>(name) }.unwrap();
    let set = unsafe { probe.get::<unsafe extern "C" fn(u32)>(b"mock_affine_fault\0") }.unwrap();
    let recover =
        unsafe { probe.get::<unsafe extern "C" fn()>(b"mock_recover_affine_objects\0") }.unwrap();
    let events = counter(b"mock_live_events\0");
    let memory = counter(b"mock_live_memory\0");
    let kernels = counter(b"mock_affine_kernels\0");
    let downloads = counter(b"mock_affine_readbacks\0");
    let open =
        || unsafe { NativeAffineDevice::from_library(OpenClLibrary::new(&path).unwrap(), 0, 0) };
    let input = 7.0_f32.to_le_bytes();
    let scale = 2.0_f32.to_le_bytes();
    let bias = (-3.0_f32).to_le_bytes();
    let plan = ResidentAffinePlan::new(&input, &scale, &bias).unwrap();

    unsafe { set(7) };
    assert!(matches!(open(), Err(DeviceError::Call { code: -46, .. })));
    assert!(
        unsafe { NativeMulDevice::from_library(OpenClLibrary::new(&path).unwrap(), 0, 0) }.is_ok()
    );
    unsafe { set(0) };
    {
        let executor = setup(open().unwrap());
        let before = unsafe { kernels() };
        let before_read = unsafe { downloads() };
        let input = reserve(&executor, Some(7.0));
        let scale = reserve(&executor, Some(2.0));
        unsafe { set(1) };
        assert!(matches!(
            executor.run_resident_affine(&plan),
            Err(ResidentAffineError::Execution {
                command: Some(DeviceError::Call {
                    operation: "bind tensor",
                    ..
                }),
                cleanup: None
            })
        ));
        assert_eq!(unsafe { kernels() }, before);
        assert_eq!(unsafe { memory() }, 2);
        unsafe { set(0) };
        assert_eq!(
            executor.run_resident_affine(&plan).unwrap(),
            11.0_f32.to_le_bytes()
        );
        assert_eq!(unsafe { kernels() }, before + 1);
        assert_eq!(unsafe { downloads() }, before_read + 1);
        let scaled = reserve(&executor, None);
        assert_eq!(raw_binary(&executor, [input, scale, scaled], true), 14.0);
        let output = reserve(&executor, None);
        assert_eq!(raw_binary(&executor, [scaled, scale, output], false), 16.0);
    }
    assert_eq!(unsafe { memory() }, 0);
    for mode in [2, 3, 4, 5, 6, 8, 9] {
        unsafe { set(mode) };
        let executor = setup(open().unwrap());
        let failure = executor.run_resident_affine(&plan).unwrap_err();
        match mode {
            2 | 6 => assert!(matches!(
                failure,
                ResidentAffineError::Execution {
                    command: Some(DeviceError::Call {
                        operation: "wait for OpenCL command",
                        code: -14
                    }),
                    cleanup: None
                }
            )),
            3 | 8 => assert!(matches!(
                failure,
                ResidentAffineError::Execution {
                    command: Some(DeviceError::Call {
                        operation: "release OpenCL completion event",
                        code: -58
                    }),
                    cleanup: None
                }
            )),
            4 | 5 => assert!(matches!(
                failure,
                ResidentAffineError::Execution {
                    command: None,
                    cleanup: Some(DeviceError::Call {
                        operation: "release affine buffer",
                        code: -38
                    })
                }
            )),
            9 => assert!(matches!(
                failure,
                ResidentAffineError::Execution {
                    command: Some(DeviceError::Unavailable(
                        "driver returned no completion event"
                    )),
                    cleanup: None
                }
            )),
            _ => unreachable!(),
        }
        assert_eq!(unsafe { events() }, u32::from(mode == 8));
        assert_eq!(unsafe { memory() }, u32::from(mode == 5));
        unsafe { set(0) };
        assert!(executor.run_resident_affine(&plan).is_err());
        // Test-owned handles model before-effect failures. Only the mock
        // harness knows these particular failure injections had no effect.
        unsafe { recover() };
        assert_eq!(unsafe { events() }, 0);
        assert_eq!(unsafe { memory() }, 0);
    }
    let event_releases = counter(b"mock_event_releases\0");
    let memory_releases = counter(b"mock_memory_releases\0");
    for mode in [10, 11] {
        unsafe { set(mode) };
        let executor = setup(open().unwrap());
        let before_events = unsafe { event_releases() };
        let before_memory = unsafe { memory_releases() };
        let failure = executor.run_resident_affine(&plan).unwrap_err();
        assert!(
            matches!(
                failure,
                ResidentAffineError::Execution {
                    command: Some(DeviceError::Call {
                        operation: "wait for OpenCL command",
                        code: -14
                    }),
                    cleanup: Some(DeviceError::Call {
                        operation: "release affine buffer",
                        code: -38
                    }),
                }
            ),
            "affine fault mode {mode}: {failure:?}"
        );
        assert_eq!(unsafe { event_releases() }, before_events + 1);
        assert_eq!(unsafe { memory_releases() }, before_memory + 1);
        assert_eq!(unsafe { memory() }, u32::from(mode == 10));
        unsafe { set(0) };
        assert!(matches!(
            executor.handle(Request::AllocBuffer { bytes: 4 }),
            Reply::Error { .. }
        ));
        assert_eq!(unsafe { memory_releases() }, before_memory + 1);
        unsafe { recover() };
        assert_eq!(unsafe { memory() }, 0);
    }
}
