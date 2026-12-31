use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use executor_protocol::{ExecutorRequest as Request, ExecutorResponse as Reply};
use matrix_opencl::{
    AddDevice, AffineDevice, AffineDeviceError, DeviceError, MulDevice, OpenClExecutor,
    ResidentAffineError, ResidentAffinePlan,
};
use matrix_runtime::Runtime;

#[derive(Default)]
struct Witness {
    calls: Vec<&'static str>,
    releases: Vec<usize>,
    retained: BTreeSet<usize>,
    fault: Option<(usize, bool)>,
    secondary_fault: Option<(usize, bool)>,
    next: usize,
}

impl Witness {
    fn call(&mut self, stage: &'static str) -> Option<bool> {
        self.calls.push(stage);
        self.fault
            .into_iter()
            .chain(self.secondary_fault)
            .find(|(index, _)| *index == self.calls.len())
            .map(|(_, after)| after)
    }
}

struct Memory {
    id: usize,
    bytes: RefCell<Vec<u8>>,
    witness: Arc<Mutex<Witness>>,
    owned: bool,
}

impl Drop for Memory {
    fn drop(&mut self) {
        if self.owned {
            assert!(self.witness.lock().unwrap().retained.remove(&self.id));
        }
    }
}

struct Driver(Arc<Mutex<Witness>>);

fn refused(operation: &'static str) -> DeviceError {
    DeviceError::Call {
        operation,
        code: -17,
    }
}

impl AddDevice for Driver {
    type Buffer = Memory;

    fn allocate(&mut self, bytes: usize) -> Result<Memory, DeviceError> {
        let mut witness = self.0.lock().unwrap();
        if witness.call("allocate").is_some() {
            return Err(refused("allocate"));
        }
        witness.next += 1;
        let id = witness.next;
        assert!(witness.retained.insert(id));
        Ok(Memory {
            id,
            bytes: RefCell::new(vec![0; bytes]),
            witness: Arc::clone(&self.0),
            owned: true,
        })
    }

    fn upload(&mut self, buffer: &Memory, offset: usize, data: &[u8]) -> Result<(), DeviceError> {
        let fault = self.0.lock().unwrap().call("upload");
        if fault != Some(false) {
            buffer.bytes.borrow_mut()[offset..offset + data.len()].copy_from_slice(data);
        }
        fault.map_or(Ok(()), |_| Err(refused("upload")))
    }

    fn download(
        &mut self,
        buffer: &Memory,
        offset: usize,
        data: &mut [u8],
    ) -> Result<(), DeviceError> {
        let fault = self.0.lock().unwrap().call("download");
        if fault != Some(false) {
            let len = data.len();
            data.copy_from_slice(&buffer.bytes.borrow()[offset..offset + len]);
        }
        fault.map_or(Ok(()), |_| Err(refused("download")))
    }

    fn add(&mut self, _: &Memory, _: &Memory, _: &Memory, _: usize) -> Result<(), DeviceError> {
        panic!("ordinary raw Add must not implement resident affine")
    }
}

impl MulDevice for Driver {
    fn mul(&mut self, _: &Memory, _: &Memory, _: &Memory, _: usize) -> Result<(), DeviceError> {
        panic!("ordinary raw Mul must not implement resident affine")
    }
}

impl AffineDevice for Driver {
    fn affine(
        &mut self,
        input: &Memory,
        scale: &Memory,
        bias: &Memory,
        output: &Memory,
        elements: usize,
    ) -> Result<(), AffineDeviceError> {
        let fault = self.0.lock().unwrap().call("affine");
        if fault != Some(false) {
            let [input, scale, bias] = [input, scale, bias].map(|buffer| buffer.bytes.borrow());
            for (index, dst) in output
                .bytes
                .borrow_mut()
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .enumerate()
            {
                let lane = |data: &[u8]| {
                    f32::from_le_bytes(data[4 * index..4 * index + 4].try_into().unwrap())
                };
                let product = std::hint::black_box(lane(&input) * lane(&scale));
                dst.copy_from_slice(&(product + lane(&bias)).to_le_bytes());
            }
            assert_eq!(output.bytes.borrow().len(), elements * 4);
        }
        fault.map_or(Ok(()), |_| Err(refused("affine").into()))
    }

    fn release_affine_buffer(&mut self, mut buffer: Memory) -> Result<(), DeviceError> {
        let mut witness = self.0.lock().unwrap();
        let fault = witness.call("release");
        witness.releases.push(buffer.id);
        if fault != Some(false) {
            assert!(witness.retained.remove(&buffer.id));
        }
        // Explicit release owns the attempt even when its outcome is unknown.
        buffer.owned = false;
        fault.map_or(Ok(()), |_| Err(refused("release")))
    }
}

fn executor() -> (OpenClExecutor<Driver>, Arc<Mutex<Witness>>) {
    let witness = Arc::new(Mutex::new(Witness::default()));
    let mut cpu = matrix_opencl::profile();
    cpu.kind = "cpu".into();
    let mut runtime = Runtime::new(cpu);
    let executor =
        OpenClExecutor::attach_with_mul(Driver(Arc::clone(&witness)), &mut runtime).unwrap();
    (executor, witness)
}

fn run(executor: &OpenClExecutor<Driver>) -> Result<Vec<u8>, ResidentAffineError> {
    let input = 7.0_f32.to_le_bytes();
    let scale = 2.0_f32.to_le_bytes();
    let bias = (-3.0_f32).to_le_bytes();
    executor.run_resident_affine(&ResidentAffinePlan::new(&input, &scale, &bias).unwrap())
}

#[test]
fn one_kernel_one_readback_and_private_reverse_cleanup() {
    let (executor, witness) = executor();
    assert_eq!(run(&executor).unwrap(), 11.0_f32.to_le_bytes());
    let witness = witness.lock().unwrap();
    assert_eq!(
        witness.calls,
        [
            "allocate", "allocate", "allocate", "allocate", "upload", "upload", "upload", "affine",
            "download", "release", "release", "release", "release",
        ]
    );
    assert_eq!(witness.releases, [4, 3, 2, 1]);
    assert!(witness.retained.is_empty());
}

#[test]
fn allocation_upload_completion_and_download_refusals_unwind_known_buffers() {
    for failed in 1..=9 {
        for after in [false, true] {
            let (executor, witness) = executor();
            let Reply::BufferAllocated { buffer } =
                executor.handle(Request::AllocBuffer { bytes: 4 })
            else {
                panic!("sentinel");
            };
            assert_eq!(
                executor.handle(Request::UploadBuffer {
                    buffer,
                    offset: 0,
                    data: vec![3, 1, 4, 1]
                }),
                Reply::BufferUploaded { buffer }
            );
            {
                let mut witness = witness.lock().unwrap();
                witness.calls.clear();
                witness.fault = Some((failed, after));
            }
            assert!(matches!(
                run(&executor),
                Err(ResidentAffineError::Execution(AffineDeviceError { command: Some(_), cleanup })) if cleanup.is_empty()
            ));
            {
                let mut witness = witness.lock().unwrap();
                assert_eq!(witness.retained, BTreeSet::from([1]));
                let cleanup: Vec<_> = witness.calls.iter().skip(failed).copied().collect();
                assert!(cleanup.iter().all(|&stage| stage == "release"));
                witness.calls.clear();
                witness.fault = None;
            }
            assert_eq!(
                executor.handle(Request::DownloadBuffer {
                    buffer,
                    offset: 0,
                    len: 4
                }),
                Reply::BufferData {
                    buffer,
                    data: vec![3, 1, 4, 1]
                }
            );
            assert_eq!(run(&executor).unwrap(), 11.0_f32.to_le_bytes());
            assert_eq!(
                executor.handle(Request::FreeBuffer { buffer }),
                Reply::BufferFreed
            );
        }
    }
}

#[test]
fn release_refusal_once_before_or_after_effect_withholds_output() {
    for after in [false, true] {
        let (executor, witness) = executor();
        witness.lock().unwrap().fault = Some((10, after));
        assert!(matches!(
            run(&executor),
            Err(ResidentAffineError::Execution(AffineDeviceError { command: None, cleanup })) if cleanup == [refused("release")]
        ));
        let recorded = witness.lock().unwrap();
        assert_eq!(recorded.releases, [4, 3, 2, 1]);
        assert_eq!(
            recorded.retained,
            if after {
                BTreeSet::new()
            } else {
                BTreeSet::from([4])
            }
        );
        let length = recorded.calls.len();
        drop(recorded);
        assert!(matches!(
            run(&executor),
            Err(ResidentAffineError::Unavailable(_))
        ));
        assert_eq!(witness.lock().unwrap().calls.len(), length);
    }
}

#[test]
fn command_and_cleanup_errors_are_both_returned() {
    let (executor, witness) = executor();
    {
        let mut witness = witness.lock().unwrap();
        witness.fault = Some((8, true));
        witness.secondary_fault = Some((9, true));
    }
    assert_eq!(
        run(&executor),
        Err(ResidentAffineError::Execution(AffineDeviceError {
            command: Some(refused("affine")),
            cleanup: vec![refused("release")],
        }))
    );
    let witness = witness.lock().unwrap();
    assert_eq!(witness.releases, [4, 3, 2, 1]);
    assert!(witness.retained.is_empty());
}

#[test]
fn exact_word_extents_empty_calls_and_shared_capacity() {
    let (executor, witness) = executor();
    assert!(matches!(
        ResidentAffinePlan::new(&[0; 3], &[0; 3], &[0; 3]),
        Err(ResidentAffineError::InvalidExtent)
    ));
    assert!(matches!(
        ResidentAffinePlan::new(&[0; 4], &[], &[0; 4]),
        Err(ResidentAffineError::LengthMismatch)
    ));
    assert!(executor
        .run_resident_affine(&ResidentAffinePlan::new(&[], &[], &[]).unwrap())
        .unwrap()
        .is_empty());
    assert!(witness.lock().unwrap().calls.is_empty());
    let large = vec![0; 16 * 1024 * 1024];
    let plan = ResidentAffinePlan::new(&large, &large, &large).unwrap();
    let Reply::BufferAllocated { buffer } = executor.handle(Request::AllocBuffer { bytes: 1 })
    else {
        panic!()
    };
    assert!(matches!(
        executor.run_resident_affine(&plan),
        Err(ResidentAffineError::ResourceLimit)
    ));
    assert_eq!(witness.lock().unwrap().calls, ["allocate"]);
    assert_eq!(
        executor.handle(Request::FreeBuffer { buffer }),
        Reply::BufferFreed
    );
    {
        let mut witness = witness.lock().unwrap();
        witness.calls.clear();
        witness.fault = Some((1, false));
    }
    assert!(matches!(
        executor.run_resident_affine(&plan),
        Err(ResidentAffineError::Execution(AffineDeviceError { command: Some(_), cleanup })) if cleanup.is_empty()
    ));
    assert_eq!(witness.lock().unwrap().calls, ["allocate"]);
}

#[test]
fn private_affine_handles_share_the_ordinary_handle_limit() {
    let (executor, witness) = executor();
    let mut buffers = Vec::new();
    for _ in 0..252 {
        let Reply::BufferAllocated { buffer } = executor.handle(Request::AllocBuffer { bytes: 1 })
        else {
            panic!("ordinary handle allocation");
        };
        buffers.push(buffer);
    }
    assert_eq!(run(&executor).unwrap(), 11.0_f32.to_le_bytes());
    let Reply::BufferAllocated { buffer } = executor.handle(Request::AllocBuffer { bytes: 1 })
    else {
        panic!("remaining ordinary handle allocation");
    };
    buffers.push(buffer);
    let calls = witness.lock().unwrap().calls.len();
    assert!(matches!(
        run(&executor),
        Err(ResidentAffineError::ResourceLimit)
    ));
    assert_eq!(witness.lock().unwrap().calls.len(), calls);
    for buffer in buffers {
        assert_eq!(
            executor.handle(Request::FreeBuffer { buffer }),
            Reply::BufferFreed
        );
    }
    assert!(witness.lock().unwrap().retained.is_empty());
}
