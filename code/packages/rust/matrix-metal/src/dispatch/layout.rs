//! Checked axis movement. The device copies F32 storage as u32 words.

use std::collections::HashMap;

use compute_ir::{ComputeGraph, ExecutorId, PlacedTensor, Residency};
use matrix_ir::{DType, Op, TensorId};
use metal_compute::MetalBuffer;

use super::{record, DispatchCtx, GraphDispatch};

const KERNEL: &str = "copy_axis_words";

struct Copy<'a> {
    source: &'a MetalBuffer,
    words: u32,
    arguments: [u8; 32],
}

struct Placement {
    source_start: u32,
    output_start: u32,
    count: u32,
    step: u32,
}

pub(super) fn dispatch(
    ctx: &mut GraphDispatch<'_, '_>,
    graph: &ComputeGraph,
    op: &Op,
    executor: ExecutorId,
) -> Result<(), String> {
    let context = &*ctx.context;
    let live = &ctx.live;
    let (output, axis) = match op {
        Op::Slice { output, axis, .. } | Op::Concat { output, axis, .. } => {
            (*output, *axis as usize)
        }
        _ => unreachable!("only axis layout operations reach this dispatcher"),
    };
    let output = tensor(graph, output, axis)?;
    if output.residency.executor != executor {
        return Err("Metal layout output is not on the selected executor".into());
    }

    let output_buffer = checked_buffer(context, output.residency, output)?;
    // Validate every source before recording any section. The second
    // traversal uses the same immutable bindings without retaining a
    // host-side copy of every command in a large Concat.
    visit(context, graph, op, live, output, axis, |_| Ok(()))?;
    if output.shape.dims.contains(&0) {
        return Ok(());
    }

    let pipeline = context
        .pipelines
        .get(KERNEL)
        .ok_or("Metal axis copy pipeline is missing")?;
    let width = pipeline.preferred_threads_1d();
    visit(context, graph, op, live, output, axis, |copy| {
        record(&mut ctx.pending, context.queue, |encoder| {
            encoder.set_pipeline(pipeline);
            encoder.set_buffer(copy.source, 0);
            encoder.set_buffer(output_buffer, 1);
            encoder.set_bytes(&copy.arguments, 2);
            encoder.dispatch_threads_1d(copy.words, width);
        })
    })
}

fn visit<'a>(
    ctx: &'a DispatchCtx<'_>,
    graph: &ComputeGraph,
    op: &Op,
    live: &HashMap<TensorId, Residency>,
    output: &PlacedTensor,
    axis: usize,
    mut visit_copy: impl FnMut(Copy<'a>) -> Result<(), String>,
) -> Result<(), String> {
    let mut admit = |source, placement| -> Result<(), String> {
        if let Some(copy) = prepare(ctx, live, source, output, axis, placement)? {
            visit_copy(copy)?;
        }
        Ok(())
    };
    match op {
        Op::Slice {
            input,
            start,
            end,
            step,
            ..
        } => {
            let source = tensor(graph, *input, axis)?;
            validate_other_axes(source, output, axis)?;
            if *step == 0 || *start > *end || *end > source.shape.dims[axis] {
                return Err("invalid Metal slice range".into());
            }
            let count = (*end - *start).div_ceil(*step);
            if count != output.shape.dims[axis] {
                return Err("Metal slice extent differs from its output".into());
            }
            admit(
                source,
                Placement {
                    source_start: *start,
                    output_start: 0,
                    count,
                    step: *step,
                },
            )?;
        }
        Op::Concat { inputs, .. } => {
            if inputs.is_empty() {
                return Err("Metal concat requires at least one input".into());
            }
            let mut offset = 0u32;
            for &input in inputs {
                let source = tensor(graph, input, axis)?;
                validate_other_axes(source, output, axis)?;
                let count = source.shape.dims[axis];
                let end = offset
                    .checked_add(count)
                    .ok_or("Metal concat axis overflows")?;
                if end > output.shape.dims[axis] {
                    return Err("Metal concat input exceeds the output axis".into());
                }
                admit(
                    source,
                    Placement {
                        source_start: 0,
                        output_start: offset,
                        count,
                        step: 1,
                    },
                )?;
                offset = end;
            }
            if offset != output.shape.dims[axis] {
                return Err("Metal concat inputs do not fill the output axis".into());
            }
        }
        _ => unreachable!("only axis layout operations reach this dispatcher"),
    }
    Ok(())
}

fn tensor(graph: &ComputeGraph, id: TensorId, axis: usize) -> Result<&PlacedTensor, String> {
    let tensor = graph
        .tensor(id)
        .ok_or_else(|| format!("missing Metal layout tensor {}", id.0))?;
    if tensor.id != id
        || tensor.dtype != DType::F32
        || tensor.shape.rank() > 4
        || axis >= tensor.shape.rank()
    {
        return Err("Metal layout requires an F32 tensor and a valid axis of rank 1..=4".into());
    }
    Ok(tensor)
}

fn validate_other_axes(
    source: &PlacedTensor,
    output: &PlacedTensor,
    axis: usize,
) -> Result<(), String> {
    if source.shape.rank() != output.shape.rank()
        || source
            .shape
            .dims
            .iter()
            .zip(&output.shape.dims)
            .enumerate()
            .any(|(i, (from, to))| i != axis && from != to)
    {
        return Err("Metal layout changed an extent outside its axis".into());
    }
    Ok(())
}

fn prepare<'a>(
    ctx: &'a DispatchCtx<'_>,
    live: &HashMap<TensorId, Residency>,
    source: &PlacedTensor,
    output: &PlacedTensor,
    axis: usize,
    placement: Placement,
) -> Result<Option<Copy<'a>>, String> {
    let source_residency = live.get(&source.id).copied().ok_or_else(|| {
        format!(
            "Metal layout tensor {} has no live input buffer",
            source.id.0
        )
    })?;
    if source_residency.executor != output.residency.executor {
        return Err("Metal layout requires all buffers on the selected executor".into());
    }
    if source_residency.buffer == output.residency.buffer {
        return Err("Metal layout output overlaps its input".into());
    }

    let input = checked_buffer(ctx, source_residency, source)?;
    if placement.count == 0 || output.shape.dims.contains(&0) {
        return Ok(None);
    }

    let outer = product(&output.shape.dims[..axis])?;
    let inner = product(&output.shape.dims[axis + 1..])?;
    let words = outer
        .checked_mul(placement.count)
        .and_then(|count| count.checked_mul(inner))
        .ok_or("Metal layout work size overflows")?;
    let fields = [
        inner,
        source.shape.dims[axis],
        output.shape.dims[axis],
        placement.source_start,
        placement.output_start,
        placement.count,
        placement.step,
        words,
    ];
    let mut arguments = [0; 32];
    for (bytes, value) in arguments.as_chunks_mut::<4>().0.iter_mut().zip(fields) {
        bytes.copy_from_slice(&value.to_le_bytes());
    }
    Ok(Some(Copy {
        source: input,
        words,
        arguments,
    }))
}

fn checked_buffer<'a>(
    ctx: &'a DispatchCtx<'_>,
    residency: Residency,
    tensor: &PlacedTensor,
) -> Result<&'a MetalBuffer, String> {
    let buffer = ctx.buffers.get(residency.buffer)?;
    let size = tensor
        .shape
        .byte_size(tensor.dtype)
        .ok_or("Metal layout buffer size overflows")?;
    if size > buffer.len() as u64 {
        return Err(format!(
            "Metal layout buffer {} is shorter than tensor {}",
            residency.buffer.0, tensor.id.0
        ));
    }
    Ok(buffer)
}

fn product(dimensions: &[u32]) -> Result<u32, String> {
    dimensions
        .iter()
        .try_fold(1u32, |size, &extent| size.checked_mul(extent))
        .ok_or_else(|| "Metal layout stride overflows".into())
}
