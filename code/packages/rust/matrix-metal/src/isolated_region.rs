use crate::{dispatch, profile, BufferStore, IsolatedMetalOutput, MetalExecutor};
use compute_ir::{BufferId, ComputeGraph, ExecutorId, PlacedOp, Residency, CPU_EXECUTOR};
use matrix_ir::{DType, Graph, Op, Tensor};
use matrix_runtime::Runtime;
use std::collections::HashSet;

const TABLE_LIMIT: usize = 4096;
const TENSOR_LIMIT: u64 = 16 * 1024 * 1024;
const ALLOCATION_LIMIT: u64 = 64 * 1024 * 1024;

impl MetalExecutor {
    /// Runs a bounded F32 MatrixIR graph exclusively on this Metal device.
    /// Inputs and outputs use little-endian bytes in declaration order.
    /// Raw executor requests cannot access the run's private allocations.
    pub fn run_isolated_graph(
        &self,
        graph: &Graph,
        inputs: &[&[u8]],
    ) -> Result<IsolatedMetalOutput, String> {
        let (plan, executor, sizes) = prepare(graph, inputs)?;
        self.run_prepared_graph(&plan, executor, &sizes, inputs)
    }

    fn run_prepared_graph(
        &self,
        plan: &ComputeGraph,
        executor: ExecutorId,
        sizes: &[usize],
        inputs: &[&[u8]],
    ) -> Result<IsolatedMetalOutput, String> {
        let state = self.state.lock().map_err(|_| "Metal state unavailable")?;
        let mut buffers = BufferStore::new();
        for (input, data) in plan.inputs.iter().zip(inputs) {
            buffers.alloc(&state.device, input.residency.buffer, data.len())?;
            buffers.write(input.residency.buffer, 0, data)?;
        }
        let mut ctx = dispatch::DispatchCtx {
            device: &state.device,
            queue: &state.queue,
            buffers: &mut buffers,
            pipelines: &state.pipelines,
            our_id: executor,
        };
        let command_buffers = dispatch::run_isolated(&mut ctx, plan)?;
        let outputs = plan
            .outputs
            .iter()
            .map(|output| buffers.read(output.residency.buffer, 0, sizes[output.id.0 as usize]))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(IsolatedMetalOutput {
            outputs,
            command_buffers,
        })
    }
}

fn prepare(
    graph: &Graph,
    inputs: &[&[u8]],
) -> Result<(ComputeGraph, ExecutorId, Vec<usize>), String> {
    if [
        graph.tensors.len(),
        graph.inputs.len(),
        graph.constants.len(),
        graph.outputs.len(),
        graph.ops.len(),
    ]
    .into_iter()
    .any(|len| len > TABLE_LIMIT)
        || graph.inputs.len() != inputs.len()
    {
        return Err("isolated Metal table or input count".into());
    }
    let profile = profile();
    let mut sizes = Vec::with_capacity(graph.tensors.len());
    for tensor in &graph.tensors {
        if tensor.dtype != DType::F32
            || tensor.shape.rank() > usize::from(profile.max_tensor_rank)
            || tensor.shape.dims.iter().any(|&dim| dim > profile.max_dim)
        {
            return Err("isolated Metal tensor exceeds F32 shape limits".into());
        }
        let size = tensor
            .shape
            .byte_size(tensor.dtype)
            .filter(|&bytes| bytes <= TENSOR_LIMIT)
            .ok_or("isolated Metal tensor exceeds byte limit")?;
        sizes.push(size as usize);
    }

    let mut producers = HashSet::new();
    let mut declare = |tensor: &Tensor, len| {
        if graph.tensor(tensor.id) != Some(tensor)
            || !producers.insert(tensor.id)
            || sizes[tensor.id.0 as usize] != len
        {
            Err("isolated Metal invalid input or literal declaration")
        } else {
            Ok(())
        }
    };
    for (tensor, data) in graph.inputs.iter().zip(inputs) {
        declare(tensor, data.len())?;
    }
    for literal in &graph.constants {
        declare(&literal.tensor, literal.bytes.len())?;
    }
    for op in &graph.ops {
        if !producers.insert(op.output()) {
            return Err("isolated Metal duplicate tensor producer".into());
        }
        match op {
            Op::ReduceSum { axes, .. }
            | Op::ReduceMax { axes, .. }
            | Op::ReduceMean { axes, .. }
                if axes.len() != 1 =>
            {
                return Err("isolated Metal requires one reduction axis".into());
            }
            Op::Concat { inputs, .. } if inputs.len() > TABLE_LIMIT => {
                return Err("isolated Metal concat input count".into());
            }
            _ => {}
        }
    }

    let mut runtime = Runtime::new(profile.clone());
    runtime.set_healthy(CPU_EXECUTOR, false);
    let executor = runtime.register("metal", profile);
    let mut plan = runtime
        .plan(graph)
        .map_err(|error| format!("isolated Metal plan: {error:?}"))?;

    let initial_bytes = inputs.iter().map(|data| data.len() as u64).chain(
        plan.constants
            .iter()
            .map(|literal| literal.bytes.len() as u64),
    );
    let allocation_bytes = plan.ops.iter().filter_map(|step| {
        if let PlacedOp::Alloc { bytes, .. } = step {
            Some(*bytes)
        } else {
            None
        }
    });
    let output_bytes = plan
        .outputs
        .iter()
        .map(|output| sizes[output.id.0 as usize] as u64);
    if initial_bytes
        .chain(allocation_bytes)
        .chain(output_bytes)
        .sum::<u64>()
        > ALLOCATION_LIMIT
    {
        return Err("isolated Metal exceeds allocation budget".into());
    }

    // The planner numbers buffers independently per endpoint. CPU residency
    // here holds only the host inputs and source literals. Keep those IDs
    // distinct while retaining the planner's local copy and free steps.
    fn localize(residency: &mut Residency, executor: ExecutorId) {
        if residency.executor == CPU_EXECUTOR {
            residency.executor = executor;
            residency.buffer = BufferId(residency.buffer.0 | (1 << 63));
        }
    }

    for tensor in plan
        .inputs
        .iter_mut()
        .chain(&mut plan.tensors)
        .chain(&mut plan.outputs)
    {
        localize(&mut tensor.residency, executor);
    }
    for literal in &mut plan.constants {
        localize(&mut literal.residency, executor);
    }
    for step in &mut plan.ops {
        match step {
            PlacedOp::Alloc { residency, .. } | PlacedOp::Free { residency } => {
                localize(residency, executor)
            }
            PlacedOp::Transfer { src, dst, .. } => {
                localize(src, executor);
                localize(dst, executor);
            }
            PlacedOp::Compute { .. } => {}
        }
    }
    plan.validate()
        .map_err(|error| format!("isolated Metal placement: {error:?}"))?;
    Ok((plan, executor, sizes))
}

#[cfg(test)]
mod tests;
