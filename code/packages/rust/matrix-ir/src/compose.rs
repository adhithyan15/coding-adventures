//! Compose existing graphs while retaining SSA and explicit tensor shapes.

use crate::{Graph, Op, TensorId};
use std::fmt;

/// Which graph or binding prevented composition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComposeError {
    InvalidUpstream,
    InvalidDownstream,
    BindingCount,
    UnknownBinding { input: usize, tensor: TensorId },
    IncompatibleBinding { input: usize },
    IndexOverflow,
}

impl fmt::Display for ComposeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "cannot compose matrix graphs: {self:?}")
    }
}

impl std::error::Error for ComposeError {}

/// Connect every downstream input to an existing upstream tensor.
///
/// Supply bindings in the order the downstream graph declares its inputs.
/// Bindings must have equal dtype and shape. Several inputs may share one
/// upstream tensor. The result keeps the upstream input list and exposes
/// the downstream outputs in order, including repeated and pass-through
/// outputs. Upstream tensor IDs remain stable for later composition.
pub fn compose_graphs(
    upstream: &Graph,
    downstream: &Graph,
    bindings: &[TensorId],
) -> Result<Graph, ComposeError> {
    if !valid_source(upstream) {
        return Err(ComposeError::InvalidUpstream);
    }
    if !valid_source(downstream) {
        return Err(ComposeError::InvalidDownstream);
    }
    if downstream.inputs.len() != bindings.len() {
        return Err(ComposeError::BindingCount);
    }
    let fresh_tensors = downstream.tensors.len() - bindings.len();
    for (existing, additional) in [
        (upstream.tensors.len(), fresh_tensors),
        (upstream.constants.len(), downstream.constants.len()),
        (upstream.ops.len(), downstream.ops.len()),
    ] {
        if existing
            .checked_add(additional)
            .and_then(|n| u32::try_from(n).ok())
            .is_none()
        {
            return Err(ComposeError::IndexOverflow);
        }
    }
    let mut remap = vec![None; downstream.tensors.len()];
    for (index, (formal, &actual)) in downstream.inputs.iter().zip(bindings).enumerate() {
        let source = upstream
            .tensor(actual)
            .ok_or(ComposeError::UnknownBinding {
                input: index,
                tensor: actual,
            })?;
        if source.dtype != formal.dtype || source.shape != formal.shape {
            return Err(ComposeError::IncompatibleBinding { input: index });
        }
        remap[formal.id.0 as usize] = Some(actual);
    }

    let mut joined = upstream.clone();
    // Allocate in table order, independent of declaration order. Bound
    // inputs already have IDs, so only local values become fresh tensors.
    for (tensor, mapped) in downstream.tensors.iter().zip(&mut remap) {
        if mapped.is_none() {
            let mut fresh = tensor.clone();
            fresh.id = TensorId(joined.tensors.len() as u32);
            *mapped = Some(fresh.id);
            joined.tensors.push(fresh);
        }
    }
    let resolve = |id: TensorId| remap[id.0 as usize].expect("every declared tensor mapped");
    let constant_base = joined.constants.len() as u32;
    joined
        .constants
        .extend(downstream.constants.iter().cloned().map(|mut constant| {
            constant.tensor.id = resolve(constant.tensor.id);
            constant
        }));
    joined.ops.extend(
        downstream
            .ops
            .iter()
            .cloned()
            .map(|op| relocate(op, resolve, constant_base)),
    );
    joined.outputs = downstream.outputs.iter().copied().map(resolve).collect();
    Ok(joined)
}

/// Public graph tables may be constructed directly. Check that their inputs,
/// constants and op outputs introduce every tensor exactly once. Then use the
/// normal MatrixIR validator for topology, operation semantics and outputs.
fn valid_source(graph: &Graph) -> bool {
    let mut defined = vec![false; graph.tensors.len()];
    let mut introduce = |id: TensorId| {
        defined
            .get_mut(id.0 as usize)
            .is_some_and(|slot| !std::mem::replace(slot, true))
    };
    for tensor in graph
        .inputs
        .iter()
        .chain(graph.constants.iter().map(|c| &c.tensor))
    {
        if graph.tensor(tensor.id) != Some(tensor) || !introduce(tensor.id) {
            return false;
        }
    }
    if !graph.ops.iter().all(|op| introduce(op.output())) || defined.contains(&false) {
        return false;
    }
    graph.validate().is_ok()
}

fn relocate(mut op: Op, resolve: impl Fn(TensorId) -> TensorId, constant_base: u32) -> Op {
    match &mut op {
        Op::Neg { input, output }
        | Op::Abs { input, output }
        | Op::Sqrt { input, output }
        | Op::Exp { input, output }
        | Op::Log { input, output }
        | Op::Tanh { input, output }
        | Op::Recip { input, output }
        | Op::ReduceSum { input, output, .. }
        | Op::ReduceMax { input, output, .. }
        | Op::ReduceMean { input, output, .. }
        | Op::Reshape { input, output, .. }
        | Op::Transpose { input, output, .. }
        | Op::Broadcast { input, output, .. }
        | Op::Slice { input, output, .. }
        | Op::Cast { input, output, .. } => {
            *input = resolve(*input);
            *output = resolve(*output);
        }
        Op::Add { lhs, rhs, output }
        | Op::Sub { lhs, rhs, output }
        | Op::Mul { lhs, rhs, output }
        | Op::Div { lhs, rhs, output }
        | Op::Max { lhs, rhs, output }
        | Op::Min { lhs, rhs, output }
        | Op::Pow { lhs, rhs, output }
        | Op::Equal { lhs, rhs, output }
        | Op::Less { lhs, rhs, output }
        | Op::Greater { lhs, rhs, output }
        | Op::MatMul {
            a: lhs,
            b: rhs,
            output,
        } => {
            *lhs = resolve(*lhs);
            *rhs = resolve(*rhs);
            *output = resolve(*output);
        }
        Op::Where {
            predicate,
            true_value,
            false_value,
            output,
        } => {
            *predicate = resolve(*predicate);
            *true_value = resolve(*true_value);
            *false_value = resolve(*false_value);
            *output = resolve(*output);
        }
        Op::Concat { inputs, output, .. } => {
            for input in inputs {
                *input = resolve(*input);
            }
            *output = resolve(*output);
        }
        Op::Const { constant, output } => {
            *constant += constant_base;
            *output = resolve(*output);
        }
    }
    op
}
