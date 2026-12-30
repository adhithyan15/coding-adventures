//! Opt-in OpenCL F32 Add over the existing MatrixIR executor protocol.

#[cfg(feature = "native-opencl")]
pub mod native;

mod plan;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use compute_ir::{BufferId, ExecutorId, CPU_EXECUTOR};
use executor_protocol::{
    BackendProfile, ErrorCode, ExecutorRequest, ExecutorResponse, LocalTransport, OpTiming,
    PROTOCOL_VERSION,
};
use matrix_ir::{DType, Op, TensorId};
use matrix_runtime::Runtime;
use plan::{Command, DispatchPlan};

const MAX_BUFFER: usize = 16 * 1024 * 1024;
const MAX_RESIDENT: usize = 64 * 1024 * 1024;
const MAX_TENSORS: usize = 256;
const MAX_OPERATIONS: usize = 768;
const MAX_RANK: usize = 4;
const MAX_DIMENSION: u32 = 65_535;

/// Failures at the backend's narrow driver boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceError {
    Unavailable(&'static str),
    Call { operation: &'static str, code: i32 },
}

impl std::fmt::Display for DeviceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable(reason) => write!(f, "OpenCL unavailable: {reason}"),
            Self::Call { operation, code } => write!(f, "OpenCL {operation} failed ({code})"),
        }
    }
}

impl std::error::Error for DeviceError {}

/// Owns the device and creates buffers that release by dropping their handles.
/// Successful methods complete before returning. Add reads its inputs and
/// writes only its separate output, including on driver error.
pub trait AddDevice: Send {
    type Buffer: Send;

    fn allocate(&mut self, bytes: usize) -> Result<Self::Buffer, DeviceError>;
    fn upload(
        &mut self,
        buffer: &Self::Buffer,
        offset: usize,
        data: &[u8],
    ) -> Result<(), DeviceError>;
    fn download(
        &mut self,
        buffer: &Self::Buffer,
        offset: usize,
        data: &mut [u8],
    ) -> Result<(), DeviceError>;
    fn add(
        &mut self,
        lhs: &Self::Buffer,
        rhs: &Self::Buffer,
        output: &Self::Buffer,
        elements: usize,
    ) -> Result<(), DeviceError>;
}

/// F32 Add is the only advertised kernel family. Cost fields are conservative
/// planning hints rather than device measurements.
pub fn profile() -> BackendProfile {
    let add = Op::Add {
        lhs: TensorId(0),
        rhs: TensorId(0),
        output: TensorId(1),
    };
    BackendProfile {
        kind: "opencl".into(),
        supported_ops: 1 << add.wire_tag(),
        supported_dtypes: 1 << DType::F32.wire_tag(),
        gflops_f32: 1,
        gflops_f64: 0,
        gflops_u8: 0,
        gflops_i32: 0,
        host_to_device_bw: 1,
        device_to_host_bw: 1,
        device_internal_bw: 1,
        launch_overhead_ns: 100_000,
        transport_latency_ns: 0,
        on_device_mib: (MAX_RESIDENT / (1024 * 1024)) as u32,
        max_tensor_rank: MAX_RANK as u8,
        max_dim: MAX_DIMENSION,
    }
}

pub struct OpenClExecutor<D: AddDevice> {
    id: ExecutorId,
    state: Mutex<State<D>>,
}

struct State<D: AddDevice> {
    buffers: HashMap<BufferId, Buffer<D::Buffer>>,
    device: D,
    next_buffer: u64,
    stopping: bool,
}

struct Buffer<B> {
    length: usize,
    reserved: bool,
    storage: Option<B>,
}

impl<D: AddDevice> OpenClExecutor<D> {
    /// Add an already available device to a runtime with its CPU fallback.
    pub fn attach(device: D, runtime: &mut Runtime) -> Result<Self, DeviceError> {
        if !runtime
            .executors()
            .first()
            .is_some_and(|entry| entry.id == CPU_EXECUTOR && entry.kind == "cpu")
        {
            return Err(DeviceError::Unavailable(
                "runtime must have the CPU executor",
            ));
        }
        let id = runtime.register("opencl", profile());
        Ok(Self {
            id,
            state: Mutex::new(State {
                buffers: HashMap::new(),
                device,
                next_buffer: 1,
                stopping: false,
            }),
        })
    }

    pub fn executor_id(&self) -> ExecutorId {
        self.id
    }

    pub fn transport(self: &Arc<Self>) -> LocalTransport
    where
        D: 'static,
    {
        let executor = Arc::clone(self);
        LocalTransport::new(move |request| executor.handle(request))
    }

    pub fn handle(&self, request: ExecutorRequest) -> ExecutorResponse {
        let job = match &request {
            ExecutorRequest::Dispatch { job_id, .. } => Some(*job_id),
            _ => None,
        };
        let response = self
            .state
            .lock()
            .map_err(|_| Failure::invalid("executor lock poisoned"))
            .and_then(|mut state| state.request(self.id, request));
        response.unwrap_or_else(|failure| ExecutorResponse::Error {
            code: failure.code,
            message: failure.message,
            job_id: job,
        })
    }
}

impl<D: AddDevice> State<D> {
    fn request(
        &mut self,
        id: ExecutorId,
        request: ExecutorRequest,
    ) -> Result<ExecutorResponse, Failure> {
        if self.stopping {
            return Ok(ExecutorResponse::ShuttingDown);
        }
        match request {
            ExecutorRequest::Register {
                protocol_version,
                executor_kind,
                ..
            } => {
                if protocol_version != PROTOCOL_VERSION || executor_kind != "opencl" {
                    return Err(Failure {
                        code: ErrorCode::VERSION_MISMATCH,
                        message: "unsupported OpenCL registration".into(),
                    });
                }
                Ok(ExecutorResponse::Registered { executor_id: id })
            }
            ExecutorRequest::Heartbeat => Ok(ExecutorResponse::Alive { profile: profile() }),
            ExecutorRequest::AllocBuffer { bytes } => {
                let length = extent(bytes)?;
                let total = self
                    .buffers
                    .values()
                    .map(|buffer| buffer.length)
                    .sum::<usize>();
                if total + length > MAX_RESIDENT || self.buffers.len() >= MAX_TENSORS {
                    return Err(Failure::limit());
                }
                while self.buffers.contains_key(&BufferId(self.next_buffer)) {
                    self.next_buffer =
                        self.next_buffer.checked_add(1).ok_or_else(Failure::limit)?;
                }
                let buffer = BufferId(self.next_buffer);
                self.next_buffer = self.next_buffer.checked_add(1).ok_or_else(Failure::limit)?;
                let mut allocation = allocate(&mut self.device, length)?;
                allocation.reserved = true;
                self.buffers.insert(buffer, allocation);
                Ok(ExecutorResponse::BufferAllocated { buffer })
            }
            ExecutorRequest::UploadBuffer {
                buffer,
                offset,
                data,
            } => {
                let target = self.buffers.get_mut(&buffer).ok_or_else(Failure::missing)?;
                let offset = checked_range(target.length, offset, data.len())?;
                if !data.is_empty() {
                    // A failed write can still have modified the device buffer.
                    target.reserved = false;
                    self.device.upload(target.storage()?, offset, &data)?;
                }
                Ok(ExecutorResponse::BufferUploaded { buffer })
            }
            ExecutorRequest::DownloadBuffer {
                buffer,
                offset,
                len,
            } => {
                let target = self.buffers.get(&buffer).ok_or_else(Failure::missing)?;
                let length = extent(len)?;
                let offset = checked_range(target.length, offset, length)?;
                let mut data = vec![0; length];
                if length != 0 {
                    self.device.download(target.storage()?, offset, &mut data)?;
                }
                Ok(ExecutorResponse::BufferData { buffer, data })
            }
            ExecutorRequest::FreeBuffer { buffer } => {
                self.buffers.remove(&buffer).ok_or_else(Failure::missing)?;
                Ok(ExecutorResponse::BufferFreed)
            }
            ExecutorRequest::Dispatch { job_id, graph } => {
                let existing = self
                    .buffers
                    .iter()
                    .map(|(&id, buffer)| (id, (buffer.length, buffer.reserved)))
                    .collect();
                let plan = DispatchPlan::new(id, &graph, existing)?;
                let timings = self.execute(plan)?;
                for input in &graph.inputs {
                    if let Some(buffer) = self.buffers.get_mut(&input.residency.buffer) {
                        buffer.reserved = false;
                    }
                }
                Ok(ExecutorResponse::DispatchDone { job_id, timings })
            }
            ExecutorRequest::Shutdown => {
                self.buffers.clear();
                self.stopping = true;
                Ok(ExecutorResponse::ShuttingDown)
            }
            _ => Err(Failure::unsupported()),
        }
    }

    fn execute(&mut self, plan: DispatchPlan<'_>) -> Result<Vec<OpTiming>, Failure> {
        let mut staged = HashMap::new();
        let mut freed = HashSet::new();
        let mut timings = Vec::new();
        for command in plan.commands {
            match command {
                Command::Allocate {
                    buffer,
                    length,
                    initial,
                } => {
                    let value = allocate(&mut self.device, length)?;
                    if let Some(initial) = initial.filter(|data| !data.is_empty()) {
                        self.device.upload(value.storage()?, 0, initial)?;
                    }
                    staged.insert(buffer, value);
                }
                Command::Free(buffer) => {
                    staged.remove(&buffer);
                    if self.buffers.contains_key(&buffer) {
                        freed.insert(buffer);
                    }
                }
                Command::Add {
                    lhs,
                    rhs,
                    output,
                    elements,
                    op_index,
                } => {
                    if elements != 0 {
                        let input = |id| {
                            staged
                                .get(&id)
                                .or_else(|| self.buffers.get(&id))
                                .ok_or_else(Failure::missing)
                                .and_then(Buffer::storage)
                        };
                        let left = input(lhs)?;
                        let right = input(rhs)?;
                        let target = staged
                            .get(&output)
                            .ok_or_else(Failure::missing)?
                            .storage()?;
                        self.device.add(left, right, target, elements)?;
                    }
                    timings.push(OpTiming { op_index, ns: 0 });
                }
            }
        }
        self.buffers.retain(|id, _| !freed.contains(id));
        self.buffers.extend(staged);
        Ok(timings)
    }
}

impl<B> Buffer<B> {
    fn storage(&self) -> Result<&B, Failure> {
        self.storage.as_ref().ok_or_else(Failure::missing)
    }
}

fn allocate<D: AddDevice>(device: &mut D, length: usize) -> Result<Buffer<D::Buffer>, Failure> {
    let storage = if length == 0 {
        None
    } else {
        Some(device.allocate(length)?)
    };
    Ok(Buffer {
        length,
        reserved: false,
        storage,
    })
}

fn extent(bytes: u64) -> Result<usize, Failure> {
    usize::try_from(bytes)
        .ok()
        .filter(|&length| length <= MAX_BUFFER)
        .ok_or_else(Failure::limit)
}

fn checked_range(size: usize, offset: u64, length: usize) -> Result<usize, Failure> {
    let offset = usize::try_from(offset).map_err(|_| Failure::invalid("invalid buffer offset"))?;
    if offset.checked_add(length).is_none_or(|end| end > size) {
        return Err(Failure::invalid("buffer range exceeds allocation"));
    }
    Ok(offset)
}

#[derive(Debug)]
struct Failure {
    code: ErrorCode,
    message: String,
}

impl Failure {
    fn invalid(reason: &str) -> Self {
        Self {
            code: ErrorCode::RUNTIME_ERROR,
            message: reason.into(),
        }
    }

    fn missing() -> Self {
        Self::invalid("unknown OpenCL buffer")
    }

    fn unsupported() -> Self {
        Self {
            code: ErrorCode::NOT_IMPLEMENTED,
            message: "only local F32 Add dispatch is available".into(),
        }
    }

    fn limit() -> Self {
        Self {
            code: ErrorCode::OUT_OF_MEMORY,
            message: "OpenCL buffer or graph budget exceeded".into(),
        }
    }
}

impl From<DeviceError> for Failure {
    fn from(error: DeviceError) -> Self {
        Self {
            code: ErrorCode::RUNTIME_ERROR,
            message: error.to_string(),
        }
    }
}
