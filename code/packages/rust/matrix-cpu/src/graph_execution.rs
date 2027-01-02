//! # `graph_execution` — plan a `matrix_ir::Graph`, run it on
//! the CPU executor, return the output bytes.
//!
//! This module is the **Phase 2** core of MX07.  It is intentionally
//! Node-free so `cargo test` can exercise the real planning +
//! execution pipeline without a Node toolchain. The wrapper in
//! `matrix-rust-napi/src/lib.rs` just marshals strings/bytes across the
//! FFI boundary and calls into here.
//!
//! ## What the helper does
//!
//! ```text
//! matrix_ir::Graph    (caller-built; also reachable via matrix-ir-json::decode)
//!         │
//!         │ matrix_runtime::Runtime::plan()
//!         ▼
//! compute_ir::ComputeGraph    (with planner-assigned BufferIds)
//!         │
//!         │ allocate one CpuExecutor buffer per planner-BufferId,
//!         │ remember the planner→real BufferId map
//!         ▼
//! ComputeGraph with real BufferIds    (we rewrite every Residency in place)
//!         │
//!         │ upload constants → upload caller inputs → Dispatch → download outputs
//!         ▼
//! Vec<Vec<u8>>    (one byte vector per graph.outputs())
//! ```
//!
//! The runner reserves each translated address before uploads begin. Dispatch
//! still applies the placed schedule's ordinary allocation and release
//! records. The prepared path fixes the reservation mapping once and uses a
//! fresh endpoint per call; it shares the same upload, dispatch and download
//! sequence with the one-shot path.

use std::collections::{hash_map::Entry, HashMap};

use crate::{CpuExecutor, FIRST_BUFFER_ID};
use compute_ir::{BufferId, ComputeGraph, PlacedOp, PlacedTensor, Residency, CPU_EXECUTOR};
use executor_protocol::{ExecutorRequest, ExecutorResponse};
use matrix_ir::Graph;
use matrix_runtime::Runtime;

/// Maximum total byte size of *all* placed tensors a single
/// `run_graph_on_cpu` call is permitted to allocate.  Hard-cap to
/// prevent a malicious envelope from declaring giant tensor shapes
/// (each `Shape::byte_size` only rejects on `u64` overflow — i.e. up
/// to ~18 EB).  Without this cap, a ~500-byte JSON envelope could
/// flow into `vec![0u8; bytes]` inside `matrix-cpu`'s `BufferStore`
/// and trigger a process abort via `handle_alloc_error`.
///
/// 4 GiB is "generous for a 2026-era inference workload, well below
/// the host RAM of every CI runner this project targets". The cap is
/// fixed for now; a future core API can make it configurable if a real
/// workload demonstrates that need.
const MAX_TOTAL_BUFFER_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// Plan and execute `graph` on the CPU executor. Inputs and outputs are
/// little-endian byte vectors in declaration order.
pub fn run_graph_on_cpu(graph: &Graph, inputs: &[Vec<u8>]) -> Result<Vec<Vec<u8>>, String> {
    check_input_count(graph.inputs.len(), inputs.len())?;
    let mut placed = plan_cpu_graph(graph)?;
    check_total_buffer_bytes(
        placed.tensors.iter().map(tensor_bytes),
        MAX_TOTAL_BUFFER_BYTES,
    )?;
    for (i, input) in graph.inputs.iter().enumerate() {
        let expected = input
            .shape
            .byte_size(input.dtype)
            .ok_or_else(|| format!("graph.inputs[{i}] tensor size overflows u64"))?;
        check_input_bytes(i, expected, &inputs[i])?;
    }

    let exec = CpuExecutor::new();
    let mut request = |message| exec.handle(message);
    let mut ids = HashMap::new();
    for tensor in &placed.tensors {
        if let Entry::Vacant(entry) = ids.entry(tensor.residency.buffer) {
            entry.insert(allocate(tensor_bytes(tensor)?, &mut request)?);
        }
    }
    rewrite_residencies(&mut placed, |buffer| ids.get(&buffer).copied());
    let outputs = placed.outputs.iter().map(|out| {
        let bytes = out
            .shape
            .byte_size(out.dtype)
            .ok_or_else(|| format!("output tensor {:?} byte size overflows u64", out.id))?;
        Ok(BufferExtent {
            buffer: out.residency.buffer,
            bytes,
        })
    });
    execute_placed_graph(&placed, inputs, outputs, &mut request)
}

#[derive(Clone, Copy)]
struct BufferExtent {
    buffer: BufferId,
    bytes: u64,
}

/// An owned ordinary CPU placement, reusable with different input bytes.
pub struct PreparedCpuGraph {
    placed: ComputeGraph,
    reservations: Vec<BufferExtent>,
    input_bytes: Vec<u64>,
    outputs: Vec<BufferExtent>,
}

impl PreparedCpuGraph {
    /// Plan once and check that tensor reservations fit the supplied byte cap.
    ///
    /// The cap ranges from zero through 4 GiB. It covers tensor reservations,
    /// including constants and intermediates. The executor's temporaries and
    /// copies have separate memory costs.
    pub fn prepare(graph: &Graph, max_reservation_bytes: u64) -> Result<Self, String> {
        if max_reservation_bytes > MAX_TOTAL_BUFFER_BYTES {
            return Err(format!(
                "max_reservation_bytes {max_reservation_bytes} exceeds limit of {MAX_TOTAL_BUFFER_BYTES} bytes"
            ));
        }
        // The ordinary MatrixIR validator uses each constant ID as a
        // tensor-table index. Establish these references before planning.
        if graph
            .constants
            .iter()
            .any(|c| graph.tensor(c.tensor.id) != Some(&c.tensor))
        {
            return Err("prepared CPU constant differs from its declared tensor".into());
        }
        let mut placed = plan_cpu_graph(graph)?;
        crate::dispatch::validate_tensor_extents(&placed)?;
        placed
            .validate()
            .map_err(|error| format!("prepared CPU placement is invalid: {error:?}"))?;

        // Match the ordinary allocator's first encounter order. Descriptors
        // unused by the schedule may share a planner address. The active
        // references below must fit that address's one reservation.
        let mut reservations = Vec::new();
        let mut positions = HashMap::new();
        for tensor in &placed.tensors {
            if tensor.residency.executor != CPU_EXECUTOR {
                return Err(format!(
                    "prepared tensor {:?} requires a CPU placement",
                    tensor.id
                ));
            }
            if let Entry::Vacant(entry) = positions.entry(tensor.residency.buffer) {
                let index = reservations.len();
                entry.insert(index);
                reservations.push(BufferExtent {
                    buffer: BufferId(FIRST_BUFFER_ID + index as u64),
                    bytes: tensor_bytes(tensor)?,
                });
            }
        }
        check_total_buffer_bytes(
            reservations.iter().map(|r| Ok(r.bytes)),
            max_reservation_bytes,
        )?;
        let reservation = |residency: Residency| {
            positions
                .get(&residency.buffer)
                .filter(|_| residency.executor == CPU_EXECUTOR)
                .map(|&index| reservations[index])
        };
        let fits = |residency, bytes| reservation(residency).is_some_and(|r| r.bytes >= bytes);
        for step in &placed.ops {
            let consistent = match step {
                PlacedOp::Alloc { residency, bytes } => fits(*residency, *bytes),
                PlacedOp::Free { residency } => reservation(*residency).is_some(),
                PlacedOp::Compute { executor, .. } => *executor == CPU_EXECUTOR,
                PlacedOp::Transfer { .. } => false,
            };
            if !consistent {
                return Err("prepared CPU schedule references an incompatible reservation".into());
            }
        }

        let input_bytes = placed
            .inputs
            .iter()
            .zip(&graph.inputs)
            .map(|(t, original)| {
                if t.id != original.id
                    || t.dtype != original.dtype
                    || t.shape != original.shape
                    || placed.tensor(t.id) != Some(t)
                {
                    return Err("prepared CPU input differs from its declared placement".into());
                }
                let bytes = tensor_bytes(t)?;
                if !fits(t.residency, bytes) {
                    return Err("prepared CPU input exceeds its reservation".into());
                }
                Ok(bytes)
            })
            .collect::<Result<_, String>>()?;
        if placed.outputs.len() != graph.outputs.len() {
            return Err("prepared CPU output count differs from the graph".into());
        }
        let outputs = placed
            .outputs
            .iter()
            .zip(&graph.outputs)
            .map(|(t, id)| {
                if t.id != *id || placed.tensor(t.id) != Some(t) {
                    return Err("prepared CPU output differs from its declared placement".into());
                }
                let bytes = tensor_bytes(t)?;
                let slot = reservation(t.residency)
                    .filter(|slot| slot.bytes >= bytes)
                    .ok_or("prepared CPU output exceeds its reservation")?;
                Ok(BufferExtent {
                    buffer: slot.buffer,
                    bytes,
                })
            })
            .collect::<Result<_, String>>()?;
        for constant in &placed.constants {
            if placed
                .tensor(constant.tensor)
                .is_none_or(|t| t.residency != constant.residency)
                || !fits(constant.residency, constant.bytes.len() as u64)
            {
                return Err("prepared CPU constant differs from its declared placement".into());
            }
        }
        rewrite_residencies(&mut placed, |buffer| {
            positions.get(&buffer).map(|&i| reservations[i].buffer)
        });
        Ok(Self {
            placed,
            reservations,
            input_bytes,
            outputs,
        })
    }

    /// Execute the prepared placement on a fresh CPU executor, returning
    /// the complete ordered output only after all readbacks succeed.
    pub fn run(&self, inputs: &[Vec<u8>]) -> Result<Vec<Vec<u8>>, String> {
        let exec = CpuExecutor::new();
        self.run_with(inputs, |request| exec.handle(request))
    }

    fn run_with(
        &self,
        inputs: &[Vec<u8>],
        mut request: impl FnMut(ExecutorRequest) -> ExecutorResponse,
    ) -> Result<Vec<Vec<u8>>, String> {
        check_input_count(self.input_bytes.len(), inputs.len())?;
        for (i, (&bytes, input)) in self.input_bytes.iter().zip(inputs).enumerate() {
            check_input_bytes(i, bytes, input)?;
        }
        for expected in &self.reservations {
            let actual = allocate(expected.bytes, &mut request)?;
            if actual != expected.buffer {
                return Err(format!(
                    "AllocBuffer returned {actual:?}; expected {:?}",
                    expected.buffer
                ));
            }
        }
        execute_placed_graph(
            &self.placed,
            inputs,
            self.outputs.iter().copied().map(Ok),
            &mut request,
        )
    }
}

fn check_input_count(expected: usize, actual: usize) -> Result<(), String> {
    if expected != actual {
        return Err(format!(
            "input count mismatch: graph declares {expected} inputs, caller provided {actual}"
        ));
    }
    Ok(())
}

fn check_input_bytes(index: usize, expected: u64, input: &[u8]) -> Result<(), String> {
    if input.len() as u64 != expected {
        return Err(format!(
            "graph.inputs[{index}] byte length mismatch: tensor dtype/shape requires {expected} bytes, caller provided {}",
            input.len()
        ));
    }
    Ok(())
}

fn plan_cpu_graph(graph: &Graph) -> Result<ComputeGraph, String> {
    let placed = Runtime::new(crate::profile())
        .plan(graph)
        .map_err(|e| format!("matrix-runtime plan failed: {e:?}"))?;
    if placed.inputs.len() != graph.inputs.len() {
        return Err(format!(
            "planner invariant broken: graph.inputs.len() = {} but placed.inputs.len() = {} \
             (matrix-runtime bug)",
            graph.inputs.len(),
            placed.inputs.len()
        ));
    }
    Ok(placed)
}

fn tensor_bytes(tensor: &PlacedTensor) -> Result<u64, String> {
    tensor
        .shape
        .byte_size(tensor.dtype)
        .ok_or_else(|| format!("tensor {:?} byte size overflows u64", tensor.id))
}

fn check_total_buffer_bytes(
    sizes: impl Iterator<Item = Result<u64, String>>,
    limit: u64,
) -> Result<(), String> {
    let mut total = 0u64;
    for bytes in sizes {
        total = total
            .checked_add(bytes?)
            .ok_or_else(|| "graph total byte size overflows u64".to_string())?;
        if total > limit {
            let bound = if limit == MAX_TOTAL_BUFFER_BYTES {
                "MAX_TOTAL_BUFFER_BYTES"
            } else {
                "max_reservation_bytes"
            };
            return Err(format!(
                "graph total buffer size {total} bytes exceeds limit of {limit} bytes \
                 ({bound}); refusing to allocate"
            ));
        }
    }
    Ok(())
}

fn allocate(
    bytes: u64,
    request: &mut impl FnMut(ExecutorRequest) -> ExecutorResponse,
) -> Result<BufferId, String> {
    match request(ExecutorRequest::AllocBuffer { bytes }) {
        ExecutorResponse::BufferAllocated { buffer } => Ok(buffer),
        other => Err(format!("AllocBuffer failed: {other:?}")),
    }
}

fn rewrite_residencies(placed: &mut ComputeGraph, mapped: impl Fn(BufferId) -> Option<BufferId>) {
    let rewrite = |residency: &mut Residency| {
        if let Some(buffer) = mapped(residency.buffer) {
            residency.buffer = buffer;
        }
    };
    for tensor in placed
        .tensors
        .iter_mut()
        .chain(&mut placed.inputs)
        .chain(&mut placed.outputs)
    {
        rewrite(&mut tensor.residency);
    }
    for constant in &mut placed.constants {
        rewrite(&mut constant.residency);
    }
    for step in &mut placed.ops {
        match step {
            PlacedOp::Compute { .. } => {}
            PlacedOp::Transfer { src, dst, .. } => {
                rewrite(src);
                rewrite(dst);
            }
            PlacedOp::Alloc { residency, .. } | PlacedOp::Free { residency } => rewrite(residency),
        }
    }
}

fn upload(
    buffer: BufferId,
    data: Vec<u8>,
    label: impl std::fmt::Display,
    request: &mut impl FnMut(ExecutorRequest) -> ExecutorResponse,
) -> Result<(), String> {
    match request(ExecutorRequest::UploadBuffer {
        buffer,
        offset: 0,
        data,
    }) {
        ExecutorResponse::BufferUploaded { buffer: actual } if actual == buffer => Ok(()),
        ExecutorResponse::BufferUploaded { buffer: actual } => Err(format!(
            "UploadBuffer ({label}) returned {actual:?}; expected {buffer:?}"
        )),
        other => Err(format!("UploadBuffer ({label}) failed: {other:?}")),
    }
}

fn execute_placed_graph(
    placed: &ComputeGraph,
    inputs: &[Vec<u8>],
    output_extents: impl Iterator<Item = Result<BufferExtent, String>>,
    request: &mut impl FnMut(ExecutorRequest) -> ExecutorResponse,
) -> Result<Vec<Vec<u8>>, String> {
    for constant in &placed.constants {
        upload(
            constant.residency.buffer,
            constant.bytes.clone(),
            "constant",
            request,
        )?;
    }
    for (i, input) in inputs.iter().enumerate() {
        let buffer = placed
            .inputs
            .get(i)
            .ok_or_else(|| format!("internal: placed.inputs[{i}] missing after plan"))?
            .residency
            .buffer;
        upload(buffer, input.clone(), format_args!("input {i}"), request)?;
    }

    let job_id = 1;
    match request(ExecutorRequest::Dispatch {
        job_id,
        graph: placed.clone(),
    }) {
        ExecutorResponse::DispatchDone { job_id: actual, .. } if actual == job_id => {}
        ExecutorResponse::DispatchDone { job_id: actual, .. } => {
            return Err(format!("Dispatch returned job {actual}; expected {job_id}"));
        }
        other => return Err(format!("Dispatch failed: {other:?}")),
    }

    let mut outputs = Vec::with_capacity(placed.outputs.len());
    for output in output_extents {
        let BufferExtent { buffer, bytes } = output?;
        match request(ExecutorRequest::DownloadBuffer {
            buffer,
            offset: 0,
            len: bytes,
        }) {
            ExecutorResponse::BufferData {
                buffer: actual,
                data,
            } if actual == buffer && data.len() as u64 == bytes => {
                outputs.push(data);
            }
            ExecutorResponse::BufferData {
                buffer: actual,
                data,
            } => {
                return Err(format!(
                    "DownloadBuffer returned {actual:?} with {} bytes; expected {buffer:?} with {bytes} bytes",
                    data.len()
                ));
            }
            other => return Err(format!("DownloadBuffer failed: {other:?}")),
        }
    }
    Ok(outputs)
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use matrix_ir::{DType, GraphBuilder, Shape};

    /// Convert an `&[f32]` to little-endian bytes.
    fn f32_bytes(xs: &[f32]) -> Vec<u8> {
        let mut out = Vec::with_capacity(xs.len() * 4);
        for x in xs {
            out.extend_from_slice(&x.to_le_bytes());
        }
        out
    }

    /// Read `&[u8]` (LE) as `Vec<f32>`.
    fn from_f32_bytes(bytes: &[u8]) -> Vec<f32> {
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect()
    }

    /// The headline test: build an Add graph, run it on CPU through
    /// the full plan+alloc+upload+dispatch+download flow, assert the
    /// numerical result.  This is the property that proves the whole
    /// stack works end-to-end.
    #[test]
    fn add_two_vectors_executes_end_to_end() {
        let mut g = GraphBuilder::new();
        let a = g.input(DType::F32, Shape::from(&[3]));
        let b = g.input(DType::F32, Shape::from(&[3]));
        let c = g.add(&a, &b);
        g.output(&c);
        let graph = g.build().expect("graph builds");

        let outputs = run_graph_on_cpu(
            &graph,
            &[f32_bytes(&[1.0, 2.0, 3.0]), f32_bytes(&[10.0, 20.0, 30.0])],
        )
        .expect("execution succeeds");

        assert_eq!(outputs.len(), 1);
        assert_eq!(from_f32_bytes(&outputs[0]), vec![11.0, 22.0, 33.0]);
    }

    /// MatMul is the workhorse op of every NN; if it works the rest
    /// is downstream.  2×2 × 2×2 = 2×2 (small enough to assert by
    /// hand).
    #[test]
    fn matmul_2x2_executes_end_to_end() {
        let mut g = GraphBuilder::new();
        let a = g.input(DType::F32, Shape::from(&[2, 2]));
        let b = g.input(DType::F32, Shape::from(&[2, 2]));
        let c = g.matmul(&a, &b);
        g.output(&c);
        let graph = g.build().expect("graph builds");

        let outputs = run_graph_on_cpu(
            &graph,
            &[
                f32_bytes(&[1.0, 2.0, 3.0, 4.0]), // [[1,2],[3,4]]
                f32_bytes(&[5.0, 6.0, 7.0, 8.0]), // [[5,6],[7,8]]
            ],
        )
        .expect("execution succeeds");

        // [[1,2],[3,4]] × [[5,6],[7,8]] = [[19,22],[43,50]]
        assert_eq!(outputs.len(), 1);
        assert_eq!(from_f32_bytes(&outputs[0]), vec![19.0, 22.0, 43.0, 50.0]);
    }

    /// A small ReLU layer: MatMul → Add → Max(0).  Exercises constants
    /// (the bias and the zero comparison tensor) AND multiple ops, so
    /// it proves the constant upload + op chaining works.
    #[test]
    fn relu_layer_executes_end_to_end() {
        let mut g = GraphBuilder::new();
        // y = max(0, x @ W + b)
        let x = g.input(DType::F32, Shape::from(&[1, 2]));
        let w = g.constant(
            DType::F32,
            Shape::from(&[2, 2]),
            f32_bytes(&[1.0, 0.0, 0.0, 1.0]),
        ); // identity
        let b = g.constant(DType::F32, Shape::from(&[1, 2]), f32_bytes(&[-1.0, -5.0])); // bias
        let zero = g.constant(DType::F32, Shape::from(&[1, 2]), f32_bytes(&[0.0, 0.0]));
        let xw = g.matmul(&x, &w);
        let xwb = g.add(&xw, &b);
        let y = g.max(&xwb, &zero);
        g.output(&y);
        let graph = g.build().expect("graph builds");

        let outputs =
            run_graph_on_cpu(&graph, &[f32_bytes(&[10.0, 3.0])]).expect("execution succeeds");

        // x @ W + b = [10, 3] + [-1, -5] = [9, -2]
        // max(0, [9, -2]) = [9, 0]
        assert_eq!(outputs.len(), 1);
        assert_eq!(from_f32_bytes(&outputs[0]), vec![9.0, 0.0]);
    }

    /// Wrong input count must fail cleanly.
    #[test]
    fn rejects_wrong_input_count() {
        let mut g = GraphBuilder::new();
        let a = g.input(DType::F32, Shape::from(&[2]));
        let b = g.input(DType::F32, Shape::from(&[2]));
        let c = g.add(&a, &b);
        g.output(&c);
        let graph = g.build().unwrap();

        let err = run_graph_on_cpu(&graph, &[f32_bytes(&[1.0, 2.0])])
            .expect_err("must reject 1 input when graph wants 2");
        assert!(err.contains("input count mismatch"), "got: {}", err);
    }

    /// Adversarial graph with a tensor whose byte size exceeds
    /// `MAX_TOTAL_BUFFER_BYTES` must be refused *before* any
    /// `AllocBuffer` call — otherwise a malicious envelope could
    /// crash the process via `handle_alloc_error`.
    ///
    /// We build the smallest possible graph that trips the cap: an
    /// input of shape `[2_000_000_000]` of F32 → 8 GB (exceeds the
    /// 4 GiB cap).  The check should fire long before any real
    /// memory is touched.
    #[test]
    fn rejects_graph_exceeding_total_buffer_cap() {
        let mut g = GraphBuilder::new();
        // 2e9 f32s = 8 GB, > MAX_TOTAL_BUFFER_BYTES (= 4 GiB).
        let a = g.input(DType::F32, Shape::from(&[2_000_000_000]));
        g.output(&a);
        let graph = g
            .build()
            .expect("graph builds — only the runner caps size, not the builder");

        // An empty payload proves the cap fires before input-length validation;
        // the test itself never allocates the declared giant tensor.
        let err =
            run_graph_on_cpu(&graph, &[vec![0u8; 0]]).expect_err("oversized graph must be refused");
        assert!(err.contains("exceeds limit"), "got: {}", err);
    }

    /// More direct cap test: a graph whose *output* tensor is huge.
    /// The pre-flight input-byte-length check passes (the lone input
    /// is small), but the cap-check catches the giant output.
    #[test]
    fn rejects_graph_with_oversized_output() {
        // Build: matmul of [1, 1] x [1, K] where K is huge → output [1, K].
        // Both inputs are tiny, output is K * 4 bytes.
        let mut g = GraphBuilder::new();
        // Pick K such that K * 4 > MAX_TOTAL_BUFFER_BYTES.
        // MAX = 4 GiB = 4 * 1024^3, /4 = 1 GiB elements = 1_073_741_824.
        // K = 1_073_741_825 → output 4 * K ≈ 4 GiB + 4 bytes (just over).
        let k: u32 = 1_073_741_825;
        let a = g.input(DType::F32, Shape::from(&[1, 1]));
        let b = g.input(DType::F32, Shape::from(&[1, k]));
        let c = g.matmul(&a, &b);
        g.output(&c);
        let graph = g.build().expect("graph builds");

        let err = run_graph_on_cpu(&graph, &[f32_bytes(&[1.0]), vec![]])
            .expect_err("oversized intermediate/output must be refused");
        assert!(err.contains("exceeds limit"), "got: {}", err);
    }

    /// Wrong input byte length must fail cleanly.
    #[test]
    fn rejects_wrong_input_byte_length() {
        let mut g = GraphBuilder::new();
        let a = g.input(DType::F32, Shape::from(&[4])); // needs 16 bytes
        g.output(&a);
        let graph = g.build().unwrap();

        let err = run_graph_on_cpu(&graph, &[f32_bytes(&[1.0, 2.0])]) // 8 bytes
            .expect_err("must reject 8 bytes when 16 expected");
        assert!(err.contains("byte length mismatch"), "got: {}", err);
    }
}

#[cfg(test)]
mod prepared_tests;
