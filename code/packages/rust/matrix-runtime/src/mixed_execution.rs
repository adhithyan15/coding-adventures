//! Synchronous, host-routed execution of the runtime's canonical placement.

use std::collections::{HashMap, HashSet};
use std::fmt;

use compute_ir::{ComputeGraph, ExecutorId, PlacedOp, Residency};
use executor_protocol::{ExecutorRequest as Request, ExecutorResponse as Reply, OpTiming};
use matrix_ir::{Graph, Op, TensorId};

use crate::local_execution::{preflight, supports_op, supports_tensor, BYTE_LIMIT};
use crate::{LocalRunFailure, Registry, Runtime, RuntimeError};

const PLACED_STEP_LIMIT: usize = 16_384;

/// Outputs in graph order, timings indexed by placed step, and actual routing counts.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct MixedGraphOutput {
    pub outputs: Vec<Vec<u8>>,
    pub timings: Vec<OpTiming>,
    pub dispatches: usize,
    pub transfers: usize,
    pub transfer_bytes: u64,
}

/// Synchronous request stage within a mixed run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixedIoStage {
    Allocate,
    Upload,
    Dispatch,
    TransferDownload,
    TransferUpload,
    Download,
    Release,
}

/// Primary admission, planning, or exchange failure.
#[derive(Debug)]
pub enum MixedRunFailure {
    Admission(LocalRunFailure),
    Plan(RuntimeError),
    JobIdRange,
    Exchange {
        executor: ExecutorId,
        stage: MixedIoStage,
    },
}

/// A failed mixed run. Unconfirmed releases use actual endpoint identities.
#[derive(Debug)]
pub struct MixedRunError {
    /// `None` if execution succeeded and only final cleanup failed.
    pub failure: Option<MixedRunFailure>,
    /// Reservations whose release was not acknowledged, in attempt order.
    pub unreleased: Vec<Residency>,
}

impl fmt::Display for MixedRunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "mixed local execution: {:?}; unreleased buffers: {:?}",
            self.failure, self.unreleased
        )
    }
}

impl std::error::Error for MixedRunError {}

impl From<MixedRunFailure> for MixedRunError {
    fn from(failure: MixedRunFailure) -> Self {
        Self {
            failure: Some(failure),
            unreleased: Vec::new(),
        }
    }
}

impl From<LocalRunFailure> for MixedRunFailure {
    fn from(failure: LocalRunFailure) -> Self {
        Self::Admission(failure)
    }
}

type RunResult<T> = Result<T, MixedRunFailure>;

impl Runtime {
    /// Plan and execute a bounded inference graph across registered local devices.
    ///
    /// Route each executor ID to a distinct synchronous endpoint. The callback
    /// must return without panicking. A refused allocation must leave no buffer
    /// behind. Successful allocations acknowledge a fresh live ID on their own
    /// endpoint. A caller can recover unconfirmed releases using the exact pairs
    /// in the error. The helper sends no requests until admission passes and
    /// publishes output only after all reservations have been released.
    pub fn run_local_mixed_graph(
        &self,
        graph: &Graph,
        inputs: &[&[u8]],
        first_job_id: u64,
        exchange: impl FnMut(ExecutorId, Request) -> Reply,
    ) -> Result<MixedGraphOutput, MixedRunError> {
        let (sizes, _) = preflight(graph, inputs, None).map_err(MixedRunFailure::Admission)?;
        let plan = self.plan(graph).map_err(MixedRunFailure::Plan)?;
        admit_plan(&plan, graph, &sizes, self.registry(), first_job_id)?;
        let mut runner = Runner::new(&plan, &sizes, first_job_id, exchange);
        let result = runner.execute(inputs);
        runner.cleanup();
        match result {
            Ok(()) if runner.unreleased.is_empty() => Ok(runner.output),
            result => Err(MixedRunError {
                failure: result.err(),
                unreleased: runner.unreleased,
            }),
        }
    }
}

fn admit_plan(
    plan: &ComputeGraph,
    graph: &Graph,
    sizes: &[u64],
    registry: &Registry,
    first_job_id: u64,
) -> RunResult<()> {
    use LocalRunFailure::{GraphLimit, InvalidPlacement, UnsupportedProfile};
    if plan.ops.len() > PLACED_STEP_LIMIT {
        return Err(GraphLimit.into());
    }
    plan.validate().map_err(|_| InvalidPlacement)?;
    let possible_jobs = graph
        .ops
        .iter()
        .filter(|op| !matches!(op, Op::Const { .. }))
        .count();
    first_job_id
        .checked_add(possible_jobs.saturating_sub(1) as u64)
        .ok_or(MixedRunFailure::JobIdRange)?;

    let mut extents = HashMap::new();
    let mut live = HashMap::new();
    let mut allocated = 0;
    let mut transferred = 0;
    let size = |tensor: TensorId| sizes[tensor.0 as usize];
    let endpoint = |executor| {
        registry
            .get(executor)
            .filter(|entry| entry.healthy)
            .map(|entry| &entry.profile)
            .ok_or(UnsupportedProfile)
    };
    let initial = plan
        .inputs
        .iter()
        .map(|t| (t.id, t.residency))
        .chain(plan.constants.iter().map(|c| (c.tensor, c.residency)));
    for (id, residency) in initial {
        endpoint(residency.executor)?;
        if extents.insert(residency, size(id)).is_some() {
            return Err(InvalidPlacement.into());
        }
        live.insert(id, residency);
        allocated += size(id);
    }
    for step in &plan.ops {
        match step {
            PlacedOp::Alloc { residency, bytes } => {
                endpoint(residency.executor)?;
                if !(1..=BYTE_LIMIT).contains(bytes) {
                    return Err(GraphLimit.into());
                }
                extents.insert(*residency, *bytes);
                allocated += bytes;
            }
            PlacedOp::Free { residency } => {
                extents.remove(residency);
                live.retain(|_, actual| actual != residency);
            }
            PlacedOp::Transfer {
                tensor,
                src,
                dst,
                bytes,
                ..
            } => {
                if *bytes != size(*tensor)
                    || extents.get(src) != Some(bytes)
                    || extents.get(dst) != Some(bytes)
                {
                    return Err(InvalidPlacement.into());
                }
                transferred += bytes;
                live.insert(*tensor, *dst);
            }
            PlacedOp::Compute { executor, op, .. } => {
                let profile = endpoint(*executor)?;
                let id = op.output();
                let birth = plan.tensors[id.0 as usize].residency;
                if extents.get(&birth) != Some(&size(id)) {
                    return Err(InvalidPlacement.into());
                }
                if !supports_op(profile, op)
                    || op
                        .inputs()
                        .into_iter()
                        .chain([id])
                        .any(|id| !supports_tensor(profile, &graph.tensors[id.0 as usize]))
                {
                    return Err(UnsupportedProfile.into());
                }
                live.insert(id, birth);
            }
        }
    }
    if allocated > BYTE_LIMIT || transferred > BYTE_LIMIT {
        return Err(GraphLimit.into());
    }
    for output in &plan.outputs {
        let table = &plan.tensors[output.id.0 as usize];
        if output.dtype != table.dtype
            || output.shape != table.shape
            || live.get(&output.id) != Some(&output.residency)
            || extents.get(&output.residency) != Some(&size(output.id))
        {
            return Err(InvalidPlacement.into());
        }
    }
    Ok(())
}

struct Runner<'a, F> {
    plan: &'a ComputeGraph,
    sizes: &'a [u64],
    first_job_id: u64,
    exchange: F,
    handles: HashMap<Residency, Residency>,
    live: HashMap<TensorId, Residency>,
    owned: HashSet<Residency>,
    ordered: Vec<Residency>,
    unreleased: Vec<Residency>,
    output: MixedGraphOutput,
}

impl<'a, F: FnMut(ExecutorId, Request) -> Reply> Runner<'a, F> {
    fn new(plan: &'a ComputeGraph, sizes: &'a [u64], first_job_id: u64, exchange: F) -> Self {
        Self {
            plan,
            sizes,
            first_job_id,
            exchange,
            handles: HashMap::new(),
            live: HashMap::new(),
            owned: HashSet::new(),
            ordered: Vec::new(),
            unreleased: Vec::new(),
            output: MixedGraphOutput::default(),
        }
    }

    fn execute(&mut self, inputs: &[&[u8]]) -> RunResult<()> {
        for (t, &data) in self.plan.inputs.iter().zip(inputs) {
            let actual = self.reserve(t.residency, self.size(t.id))?;
            self.upload(actual, data.to_vec(), MixedIoStage::Upload)?;
            self.live.insert(t.id, t.residency);
        }
        for literal in &self.plan.constants {
            let actual = self.reserve(literal.residency, literal.bytes.len() as u64)?;
            self.upload(actual, literal.bytes.clone(), MixedIoStage::Upload)?;
            self.live.insert(literal.tensor, literal.residency);
        }
        let mut packet = Vec::new();
        let mut device = None;
        for (index, step) in self.plan.ops.iter().enumerate() {
            if let PlacedOp::Compute { executor, op, .. } = step {
                if !matches!(op, Op::Const { .. }) {
                    if device.is_some_and(|previous| previous != *executor) {
                        self.dispatch(device.take(), &mut packet)?;
                    }
                    device = Some(*executor);
                    packet.push(index);
                    continue;
                }
            }
            if let PlacedOp::Alloc { residency, bytes } = step {
                // The compute packet installs the full output extent before
                // running the producer. That destination only needs an ID
                // now. Host uploads to constants and transfer destinations
                // need their full backing as soon as they are reserved.
                let reserved_bytes = match self.plan.ops.get(index + 1) {
                    Some(PlacedOp::Compute { op, .. })
                        if !matches!(op, Op::Const { .. })
                            && self
                                .plan
                                .tensor(op.output())
                                .is_some_and(|tensor| tensor.residency == *residency) =>
                    {
                        1
                    }
                    _ => *bytes,
                };
                self.reserve(*residency, reserved_bytes)?;
                continue;
            }
            self.dispatch(device.take(), &mut packet)?;
            match step {
                PlacedOp::Compute {
                    op: Op::Const { constant, output },
                    ..
                } => {
                    let birth = self.plan.tensors[output.0 as usize].residency;
                    let bytes = self.plan.constants[*constant as usize].bytes.clone();
                    self.upload(self.handles[&birth], bytes, MixedIoStage::Upload)?;
                    self.live.insert(*output, birth);
                }
                PlacedOp::Transfer {
                    tensor,
                    src,
                    dst,
                    bytes,
                    ..
                } => {
                    if self.live.get(tensor) != Some(src) {
                        return Err(LocalRunFailure::InvalidPlacement.into());
                    }
                    let data =
                        self.download(self.handles[src], *bytes, MixedIoStage::TransferDownload)?;
                    self.upload(self.handles[dst], data, MixedIoStage::TransferUpload)?;
                    self.live.insert(*tensor, *dst);
                    self.output.transfers += 1;
                    self.output.transfer_bytes += bytes;
                }
                PlacedOp::Free { residency } => {
                    let actual = self
                        .handles
                        .remove(residency)
                        .ok_or(LocalRunFailure::InvalidPlacement)?;
                    self.release(actual)?;
                    self.live.retain(|_, location| location != residency);
                }
                _ => unreachable!("compute and allocation were handled before the packet boundary"),
            }
        }
        self.dispatch(device.take(), &mut packet)?;
        for output in &self.plan.outputs {
            if self.live.get(&output.id) != Some(&output.residency) {
                return Err(LocalRunFailure::InvalidPlacement.into());
            }
            let data = self.download(
                self.handles[&output.residency],
                self.size(output.id),
                MixedIoStage::Download,
            )?;
            self.output.outputs.push(data);
        }
        Ok(())
    }

    fn size(&self, tensor: TensorId) -> u64 {
        self.sizes[tensor.0 as usize]
    }

    fn reserve(&mut self, planned: Residency, bytes: u64) -> RunResult<Residency> {
        let executor = planned.executor;
        let fail = MixedRunFailure::Exchange {
            executor,
            stage: MixedIoStage::Allocate,
        };
        let Reply::BufferAllocated { buffer } =
            (self.exchange)(executor, Request::AllocBuffer { bytes })
        else {
            return Err(fail);
        };
        let location = Residency { executor, buffer };
        if !self.owned.insert(location) {
            return Err(fail);
        }
        self.handles.insert(planned, location);
        self.ordered.push(location);
        Ok(location)
    }

    fn release(&mut self, actual: Residency) -> RunResult<()> {
        self.owned.remove(&actual);
        let Residency { executor, buffer } = actual;
        match (self.exchange)(executor, Request::FreeBuffer { buffer }) {
            Reply::BufferFreed => Ok(()),
            _ => {
                self.unreleased.push(actual);
                Err(MixedRunFailure::Exchange {
                    executor,
                    stage: MixedIoStage::Release,
                })
            }
        }
    }

    fn cleanup(&mut self) {
        for actual in std::mem::take(&mut self.ordered).into_iter().rev() {
            if self.owned.contains(&actual) {
                let _ = self.release(actual);
            }
        }
    }

    fn upload(&mut self, actual: Residency, data: Vec<u8>, stage: MixedIoStage) -> RunResult<()> {
        let Residency { executor, buffer } = actual;
        match (self.exchange)(
            executor,
            Request::UploadBuffer {
                buffer,
                offset: 0,
                data,
            },
        ) {
            Reply::BufferUploaded { buffer: ack } if ack == buffer => Ok(()),
            _ => Err(MixedRunFailure::Exchange { executor, stage }),
        }
    }

    fn download(&mut self, actual: Residency, len: u64, stage: MixedIoStage) -> RunResult<Vec<u8>> {
        let Residency { executor, buffer } = actual;
        match (self.exchange)(
            executor,
            Request::DownloadBuffer {
                buffer,
                offset: 0,
                len,
            },
        ) {
            Reply::BufferData { buffer: ack, data }
                if ack == buffer && data.len() as u64 == len =>
            {
                Ok(data)
            }
            _ => Err(MixedRunFailure::Exchange { executor, stage }),
        }
    }

    fn dispatch(&mut self, executor: Option<ExecutorId>, packet: &mut Vec<usize>) -> RunResult<()> {
        let Some(executor) = executor else {
            return Ok(());
        };
        let mut region = ComputeGraph {
            format_version: self.plan.format_version,
            inputs: Vec::new(),
            outputs: Vec::new(),
            constants: Vec::new(),
            tensors: self.plan.tensors.clone(),
            ops: Vec::with_capacity(packet.len() * 2),
        };
        let mut assigned = HashSet::new();
        let mut produced = Vec::with_capacity(packet.len());
        for &index in packet.iter() {
            let PlacedOp::Compute { op, timing, .. } = &self.plan.ops[index] else {
                unreachable!()
            };
            for input in op.inputs() {
                if assigned.insert(input) {
                    let location = self
                        .live
                        .get(&input)
                        .ok_or(LocalRunFailure::InvalidPlacement)?;
                    let tensor = &mut region.tensors[input.0 as usize];
                    tensor.residency = self.handles[location];
                    region.inputs.push(tensor.clone());
                }
            }
            let id = op.output();
            let tensor = &mut region.tensors[id.0 as usize];
            let birth = tensor.residency;
            tensor.residency = self.handles[&birth];
            region.ops.push(PlacedOp::Alloc {
                residency: tensor.residency,
                bytes: self.size(id),
            });
            region.ops.push(PlacedOp::Compute {
                op: op.clone(),
                executor,
                timing: *timing,
            });
            assigned.insert(id);
            produced.push((id, birth));
        }
        region
            .validate()
            .map_err(|_| LocalRunFailure::InvalidPlacement)?;
        let job_id = self.first_job_id + self.output.dispatches as u64;
        let fail = || MixedRunFailure::Exchange {
            executor,
            stage: MixedIoStage::Dispatch,
        };
        let Reply::DispatchDone {
            job_id: ack,
            timings,
        } = (self.exchange)(
            executor,
            Request::Dispatch {
                job_id,
                graph: region,
            },
        )
        else {
            return Err(fail());
        };
        if ack != job_id || timings.len() > packet.len() {
            return Err(fail());
        }
        let mut seen = HashSet::new();
        for timing in timings {
            let index = timing.op_index as usize;
            if index.is_multiple_of(2) || !seen.insert(index) {
                return Err(fail());
            }
            let placed = packet.get(index / 2).ok_or_else(fail)?;
            self.output.timings.push(OpTiming {
                op_index: *placed as u32,
                ns: timing.ns,
            });
        }
        self.live.extend(produced);
        self.output.dispatches += 1;
        packet.clear();
        Ok(())
    }
}
