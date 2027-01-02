//! Single-device execution through synchronous MX03 requests.
//!
//! Reserve every ID through the executor, even when dispatch will allocate
//! the final output buffer. The same ID ledger then covers failures both
//! before dispatch and partway through the graph.

use std::collections::HashSet;
use std::fmt;

use compute_ir::{
    BufferId, ComputeGraph, ExecutorId, PlacedConstant, PlacedOp, PlacedTensor, Residency,
    WIRE_FORMAT_VERSION,
};
use executor_protocol::{
    BackendProfile, ExecutorRequest as Request, ExecutorResponse as Reply, OpTiming,
};
use matrix_ir::{Graph, Op, Tensor, TensorId};

const TABLE_LIMIT: usize = 4_096;
const RANK_LIMIT: usize = 16;
const TENSOR_LIMIT: u64 = 16 * 1024 * 1024;
pub(crate) const BYTE_LIMIT: u64 = 64 * 1024 * 1024;

/// Output bytes in graph declaration order and optional executor telemetry.
#[derive(Debug, PartialEq, Eq)]
pub struct LocalGraphOutput {
    pub outputs: Vec<Vec<u8>>,
    pub timings: Vec<OpTiming>,
}

/// Logical buffer requirements of a validated single-device graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalGraphStorage {
    /// Requested capacity before dispatch, including one byte per operation result.
    pub initial_reservation_bytes: u64,
    /// Declared input, constant and operation-result extents retained by the graph.
    pub resident_tensor_bytes: u64,
}

/// First failing stage of a local execution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalRunFailure {
    GraphLimit,
    InvalidGraph,
    UnsupportedProfile,
    InputCount,
    InputLength,
    /// Declared resident tensors exceed the caller's available logical buffer bytes.
    BudgetExceeded {
        required_bytes: u64,
        available_bytes: u64,
    },
    InvalidPlacement,
    Allocate,
    Upload,
    Dispatch,
    Download,
}

/// A failed graph or unconfirmed release. No output is published in either case.
#[derive(Debug, PartialEq, Eq)]
pub struct LocalRunError {
    /// `None` when graph execution succeeded and only release failed.
    pub failure: Option<LocalRunFailure>,
    /// IDs whose release was not acknowledged, in release-attempt order.
    pub unreleased: Vec<BufferId>,
}

impl fmt::Display for LocalRunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "local matrix execution: {:?}; unreleased buffers: {:?}",
            self.failure, self.unreleased
        )
    }
}

impl std::error::Error for LocalRunError {}

impl From<LocalRunFailure> for LocalRunError {
    fn from(failure: LocalRunFailure) -> Self {
        Self {
            failure: Some(failure),
            unreleased: Vec::new(),
        }
    }
}

/// Determine the direct graph's logical storage without making endpoint requests.
///
/// The resident charge includes result buffers created inside dispatch. It covers
/// the declared extents of the graph's tensors. Hosts account for backend scratch,
/// transient replacement allocation, and memory shared with other requests separately.
pub fn local_graph_storage(
    graph: &Graph,
    inputs: &[&[u8]],
    profile: &BackendProfile,
) -> Result<LocalGraphStorage, LocalRunFailure> {
    let (sizes, initial) = preflight(graph, inputs, Some(profile))?;
    Ok(storage_totals(&sizes, &initial))
}

/// Determine logical graph buffer requirements before materializing inputs.
///
/// Validates graph declarations, constants and endpoint capabilities. The
/// caller supplies the same graph and profile when executing, at which point
/// the runtime also checks the materialized input count and extents. The caller
/// owns the reservation and any costs beyond declared tensor buffers.
pub fn local_graph_storage_from_descriptors(
    graph: &Graph,
    profile: &BackendProfile,
) -> Result<LocalGraphStorage, LocalRunFailure> {
    let (sizes, initial) = preflight_descriptors(graph, Some(profile))?;
    Ok(storage_totals(&sizes, &initial))
}

fn storage_totals(sizes: &[u64], initial: &[bool]) -> LocalGraphStorage {
    LocalGraphStorage {
        initial_reservation_bytes: sizes
            .iter()
            .zip(initial)
            .map(|(&size, &initial)| reservation_bytes(size, initial))
            .sum(),
        resident_tensor_bytes: sizes.iter().sum(),
    }
}

/// Execute a bounded graph on one selected device with no transfers or fallback.
///
/// Bind `exchange` to a synchronous endpoint with that device ID and profile.
/// Each successful allocation must acknowledge a fresh ID. Rejected allocations must leave no
/// reservation, and dispatch must finish before it returns a reply. Requests
/// must return without panicking. A caller can recover any unconfirmed releases
/// on the same endpoint using the IDs in the error. Input bytes are in tensor
/// declaration order. This helper bounds storage, while the caller selects
/// computationally appropriate graphs.
pub fn run_local_graph(
    graph: &Graph,
    inputs: &[&[u8]],
    executor: ExecutorId,
    profile: &BackendProfile,
    job_id: u64,
    exchange: impl FnMut(Request) -> Reply,
) -> Result<LocalGraphOutput, LocalRunError> {
    let (sizes, initial) = preflight(graph, inputs, Some(profile))?;
    run_preflighted_local_graph(
        graph,
        inputs,
        executor,
        job_id,
        (&sizes, &initial),
        exchange,
    )
}

/// Execute a local graph only when its resident tensor extent fits the supplied budget.
///
/// Takes the same endpoint and cleanup contract as [`run_local_graph`]. The
/// caller is responsible for making the budget available for the execution.
/// Exhaustion refuses the graph before invoking the endpoint.
pub fn run_local_graph_with_budget(
    graph: &Graph,
    inputs: &[&[u8]],
    executor: ExecutorId,
    profile: &BackendProfile,
    job_id: u64,
    available_bytes: u64,
    exchange: impl FnMut(Request) -> Reply,
) -> Result<LocalGraphOutput, LocalRunError> {
    let (sizes, initial) = preflight(graph, inputs, Some(profile))?;
    let required_bytes = sizes.iter().sum();
    if required_bytes > available_bytes {
        return Err(LocalRunFailure::BudgetExceeded {
            required_bytes,
            available_bytes,
        }
        .into());
    }
    run_preflighted_local_graph(
        graph,
        inputs,
        executor,
        job_id,
        (&sizes, &initial),
        exchange,
    )
}

fn run_preflighted_local_graph(
    graph: &Graph,
    inputs: &[&[u8]],
    executor: ExecutorId,
    job_id: u64,
    (sizes, initial): (&[u64], &[bool]),
    mut exchange: impl FnMut(Request) -> Reply,
) -> Result<LocalGraphOutput, LocalRunError> {
    let mut reservations = Vec::with_capacity(graph.tensors.len());
    let result = (|| {
        let mut unique = HashSet::with_capacity(graph.tensors.len());
        for (&size, &initial) in sizes.iter().zip(initial) {
            let bytes = reservation_bytes(size, initial);
            match exchange(Request::AllocBuffer { bytes }) {
                Reply::BufferAllocated { buffer } if unique.insert(buffer) => {
                    reservations.push(buffer);
                }
                _ => return Err(LocalRunFailure::Allocate),
            }
        }
        let placed = place(graph, executor, sizes, &reservations);
        placed
            .validate()
            .map_err(|_| LocalRunFailure::InvalidPlacement)?;
        execute(placed, inputs, sizes, job_id, &mut exchange)
    })();

    // Each ID belongs to this call and is attempted exactly once. Keep
    // releasing after a failure, then withhold all staged output.
    let unreleased: Vec<_> = reservations
        .into_iter()
        .rev()
        .filter(|&buffer| !matches!(exchange(Request::FreeBuffer { buffer }), Reply::BufferFreed))
        .collect();
    match result {
        Ok(output) if unreleased.is_empty() => Ok(output),
        result => Err(LocalRunError {
            failure: result.err(),
            unreleased,
        }),
    }
}

fn reservation_bytes(size: u64, initial: bool) -> u64 {
    if initial {
        size
    } else {
        1
    }
}

pub(crate) fn preflight(
    graph: &Graph,
    inputs: &[&[u8]],
    profile: Option<&BackendProfile>,
) -> Result<(Vec<u64>, Vec<bool>), LocalRunFailure> {
    let (sizes, initial) = preflight_descriptors(graph, profile)?;
    if graph.inputs.len() != inputs.len() {
        return Err(LocalRunFailure::InputCount);
    }
    for (tensor, input) in graph.inputs.iter().zip(inputs) {
        if input.len() as u64 != sizes[tensor.id.0 as usize] {
            return Err(LocalRunFailure::InputLength);
        }
    }
    Ok((sizes, initial))
}

/// MatrixIR tables are public, so check declaration identity before calling the
/// semantic validator or indexing by tensor ID. Each ID is introduced only once.
fn preflight_descriptors(
    graph: &Graph,
    profile: Option<&BackendProfile>,
) -> Result<(Vec<u64>, Vec<bool>), LocalRunFailure> {
    use LocalRunFailure::{GraphLimit, InvalidGraph, UnsupportedProfile};

    if [
        graph.inputs.len(),
        graph.constants.len(),
        graph.ops.len(),
        graph.outputs.len(),
        graph.tensors.len(),
    ]
    .into_iter()
    .any(|length| length > TABLE_LIMIT)
    {
        return Err(GraphLimit);
    }

    let mut sizes = Vec::with_capacity(graph.tensors.len());
    for tensor in &graph.tensors {
        if tensor.shape.rank() > RANK_LIMIT {
            return Err(GraphLimit);
        }
        if profile.is_some_and(|profile| !supports_tensor(profile, tensor)) {
            return Err(UnsupportedProfile);
        }
        let bytes = tensor
            .shape
            .byte_size(tensor.dtype)
            .filter(|n| (1..=TENSOR_LIMIT).contains(n))
            .ok_or(GraphLimit)?;
        sizes.push(bytes);
    }
    if sizes.iter().sum::<u64>() > BYTE_LIMIT {
        return Err(GraphLimit);
    }

    let mut initial = vec![false; sizes.len()];
    for tensor in graph
        .inputs
        .iter()
        .chain(graph.constants.iter().map(|constant| &constant.tensor))
    {
        if graph.tensor(tensor.id) != Some(tensor) {
            return Err(InvalidGraph);
        }
        mark(&mut initial, tensor.id)?;
    }
    for constant in &graph.constants {
        if constant.bytes.len() as u64 != sizes[constant.tensor.id.0 as usize] {
            return Err(InvalidGraph);
        }
    }
    let mut declared = initial.clone();
    for op in &graph.ops {
        if profile.is_some_and(|profile| !supports_op(profile, op)) {
            return Err(UnsupportedProfile);
        }
        match op {
            Op::ReduceSum { axes, .. }
            | Op::ReduceMax { axes, .. }
            | Op::ReduceMean { axes, .. } => {
                if axes.len() > RANK_LIMIT {
                    return Err(GraphLimit);
                }
                // Distinct axes keep the declared shape and the executor's
                // reduction cardinality in agreement.
                if axes
                    .iter()
                    .enumerate()
                    .any(|(i, axis)| axes[..i].contains(axis))
                {
                    return Err(InvalidGraph);
                }
            }
            Op::Transpose { perm, .. } if perm.len() > RANK_LIMIT => return Err(GraphLimit),
            Op::Reshape { new_shape, .. } if new_shape.rank() > RANK_LIMIT => {
                return Err(GraphLimit)
            }
            Op::Broadcast { target_shape, .. } if target_shape.rank() > RANK_LIMIT => {
                return Err(GraphLimit)
            }
            Op::Concat { inputs, .. } if inputs.len() > TABLE_LIMIT => return Err(GraphLimit),
            _ => {}
        }
        mark(&mut declared, op.output())?;
    }
    if declared.contains(&false) {
        return Err(InvalidGraph);
    }
    graph.validate().map_err(|_| InvalidGraph)?;

    let download_bytes = graph
        .outputs
        .iter()
        .map(|out| sizes[out.0 as usize])
        .sum::<u64>();
    if download_bytes > BYTE_LIMIT {
        return Err(GraphLimit);
    }
    Ok((sizes, initial))
}

pub(crate) fn supports_tensor(profile: &BackendProfile, tensor: &Tensor) -> bool {
    let dtype = 1_u8
        .checked_shl(u32::from(tensor.dtype.wire_tag()))
        .unwrap_or(0);
    dtype & profile.supported_dtypes != 0
        && tensor.shape.rank() <= profile.max_tensor_rank as usize
        && tensor.shape.dims.iter().all(|&dim| dim <= profile.max_dim)
}

pub(crate) fn supports_op(profile: &BackendProfile, op: &Op) -> bool {
    1_u32.checked_shl(u32::from(op.wire_tag())).unwrap_or(0) & profile.supported_ops != 0
}

fn mark(seen: &mut [bool], tensor: TensorId) -> Result<(), LocalRunFailure> {
    let slot = seen
        .get_mut(tensor.0 as usize)
        .ok_or(LocalRunFailure::InvalidGraph)?;
    if std::mem::replace(slot, true) {
        return Err(LocalRunFailure::InvalidGraph);
    }
    Ok(())
}

fn place(
    graph: &Graph,
    executor: ExecutorId,
    sizes: &[u64],
    reservations: &[BufferId],
) -> ComputeGraph {
    let tensors: Vec<_> = graph
        .tensors
        .iter()
        .zip(reservations)
        .map(|(tensor, &buffer)| PlacedTensor {
            id: tensor.id,
            dtype: tensor.dtype,
            shape: tensor.shape.clone(),
            residency: Residency { executor, buffer },
        })
        .collect();
    let mut ops = Vec::with_capacity(graph.ops.len() * 2);
    for op in &graph.ops {
        let id = op.output().0 as usize;
        ops.push(PlacedOp::Alloc {
            residency: tensors[id].residency,
            bytes: sizes[id],
        });
        ops.push(PlacedOp::Compute {
            op: op.clone(),
            executor,
            timing: compute_ir::OpTiming { estimated_ns: 0 },
        });
    }
    ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: graph
            .inputs
            .iter()
            .map(|t| tensors[t.id.0 as usize].clone())
            .collect(),
        outputs: graph
            .outputs
            .iter()
            .map(|id| tensors[id.0 as usize].clone())
            .collect(),
        constants: graph
            .constants
            .iter()
            .map(|c| PlacedConstant {
                tensor: c.tensor.id,
                bytes: c.bytes.clone(),
                residency: tensors[c.tensor.id.0 as usize].residency,
            })
            .collect(),
        ops,
        tensors,
    }
}

fn execute(
    placed: ComputeGraph,
    inputs: &[&[u8]],
    sizes: &[u64],
    job_id: u64,
    exchange: &mut impl FnMut(Request) -> Reply,
) -> Result<LocalGraphOutput, LocalRunFailure> {
    for (tensor, input) in placed.inputs.iter().zip(inputs) {
        let buffer = tensor.residency.buffer;
        let response = exchange(Request::UploadBuffer {
            buffer,
            offset: 0,
            data: input.to_vec(),
        });
        if !matches!(response, Reply::BufferUploaded { buffer: acknowledged } if acknowledged == buffer)
        {
            return Err(LocalRunFailure::Upload);
        }
    }
    let downloads: Vec<_> = placed
        .outputs
        .iter()
        .map(|tensor| (tensor.residency.buffer, sizes[tensor.id.0 as usize]))
        .collect();
    let placed_ops = placed.ops.len();
    let Reply::DispatchDone {
        job_id: acknowledged,
        timings,
    } = exchange(Request::Dispatch {
        job_id,
        graph: placed,
    })
    else {
        return Err(LocalRunFailure::Dispatch);
    };
    if acknowledged != job_id || timings.len() > placed_ops / 2 {
        return Err(LocalRunFailure::Dispatch);
    }
    let mut seen = HashSet::with_capacity(timings.len());
    if timings.iter().any(|timing| {
        let index = timing.op_index as usize;
        index >= placed_ops || index.is_multiple_of(2) || !seen.insert(index)
    }) {
        return Err(LocalRunFailure::Dispatch);
    }
    let mut outputs = Vec::with_capacity(downloads.len());
    for (buffer, len) in downloads {
        match exchange(Request::DownloadBuffer {
            buffer,
            offset: 0,
            len,
        }) {
            Reply::BufferData {
                buffer: acknowledged,
                data,
            } if acknowledged == buffer && data.len() as u64 == len => {
                outputs.push(data);
            }
            _ => return Err(LocalRunFailure::Download),
        }
    }
    Ok(LocalGraphOutput { outputs, timings })
}
