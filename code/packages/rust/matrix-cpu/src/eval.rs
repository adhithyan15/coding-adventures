//! Per-op evaluation kernels.
//!
//! Each function takes a slice of input bytes (already in dtype-encoded
//! little-endian) and produces a slice of output bytes.  Float-typed
//! ops use IEEE-754 standard semantics; integer ops use saturating or
//! wrapping arithmetic per the spec MX01 contract.
//!
//! ## Layout convention
//!
//! Tensors are dtype-encoded little-endian.  For an N-element f32
//! tensor the buffer is `4*N` bytes; for a u8 tensor it's `N` bytes;
//! for an i32 tensor it's `4*N` bytes.  This matches the matrix-ir
//! constant layout (spec MX01 §"Constants").

use matrix_ir::DType;

/// Helper: read N f32 values from bytes.
pub fn read_f32_vec(bytes: &[u8], n: usize) -> Vec<f32> {
    debug_assert_eq!(bytes.len(), n * 4, "f32 buffer wrong size");
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let off = i * 4;
        let arr: [u8; 4] = bytes[off..off + 4].try_into().unwrap();
        out.push(f32::from_le_bytes(arr));
    }
    out
}

/// Helper: write N f32 values into bytes.
pub fn write_f32_vec(out: &mut [u8], values: &[f32]) {
    debug_assert_eq!(out.len(), values.len() * 4);
    for (i, &v) in values.iter().enumerate() {
        let off = i * 4;
        out[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
}

/// Helper: read N f64 values from bytes (8 bytes each, little-endian).
pub fn read_f64_vec(bytes: &[u8], n: usize) -> Vec<f64> {
    debug_assert_eq!(bytes.len(), n * 8, "f64 buffer wrong size");
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let off = i * 8;
        let arr: [u8; 8] = bytes[off..off + 8].try_into().unwrap();
        out.push(f64::from_le_bytes(arr));
    }
    out
}

/// Helper: write N f64 values into bytes.
pub fn write_f64_vec(out: &mut [u8], values: &[f64]) {
    debug_assert_eq!(out.len(), values.len() * 8);
    for (i, &v) in values.iter().enumerate() {
        let off = i * 8;
        out[off..off + 8].copy_from_slice(&v.to_le_bytes());
    }
}

/// Helper: read N i32 values from bytes.
pub fn read_i32_vec(bytes: &[u8], n: usize) -> Vec<i32> {
    debug_assert_eq!(bytes.len(), n * 4, "i32 buffer wrong size");
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let off = i * 4;
        let arr: [u8; 4] = bytes[off..off + 4].try_into().unwrap();
        out.push(i32::from_le_bytes(arr));
    }
    out
}

/// Helper: write N i32 values into bytes.
pub fn write_i32_vec(out: &mut [u8], values: &[i32]) {
    debug_assert_eq!(out.len(), values.len() * 4);
    for (i, &v) in values.iter().enumerate() {
        let off = i * 4;
        out[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
}

/// Bytes-per-element.  Mirrors `DType::size_bytes`; duplicated so this
/// file is self-contained.
pub fn dtype_size(d: DType) -> usize {
    d.size_bytes()
}

// ──────────────────────────── Elementwise unary ────────────────────────────

/// Apply a per-element f32 function to the input bytes, writing the
/// result into `output`.
pub fn unary_f32(input: &[u8], output: &mut [u8], n: usize, f: impl Fn(f32) -> f32) {
    let xs = read_f32_vec(input, n);
    let ys: Vec<f32> = xs.iter().map(|&x| f(x)).collect();
    write_f32_vec(output, &ys);
}

/// Apply a per-element f64 function to the input bytes.
pub fn unary_f64(input: &[u8], output: &mut [u8], n: usize, f: impl Fn(f64) -> f64) {
    let xs = read_f64_vec(input, n);
    let ys: Vec<f64> = xs.iter().map(|&x| f(x)).collect();
    write_f64_vec(output, &ys);
}

/// Apply a per-element i32 function.
pub fn unary_i32(input: &[u8], output: &mut [u8], n: usize, f: impl Fn(i32) -> i32) {
    let xs = read_i32_vec(input, n);
    let ys: Vec<i32> = xs.iter().map(|&x| f(x)).collect();
    write_i32_vec(output, &ys);
}

/// Apply a per-element u8 function.
pub fn unary_u8(input: &[u8], output: &mut [u8], f: impl Fn(u8) -> u8) {
    for (i, &x) in input.iter().enumerate() {
        output[i] = f(x);
    }
}

// ──────────────────────────── Elementwise binary ────────────────────────────

pub fn binary_f32(
    lhs: &[u8],
    rhs: &[u8],
    output: &mut [u8],
    n: usize,
    f: impl Fn(f32, f32) -> f32,
) {
    let xs = read_f32_vec(lhs, n);
    let ys = read_f32_vec(rhs, n);
    let zs: Vec<f32> = xs.iter().zip(ys.iter()).map(|(&a, &b)| f(a, b)).collect();
    write_f32_vec(output, &zs);
}

pub fn binary_f64(
    lhs: &[u8],
    rhs: &[u8],
    output: &mut [u8],
    n: usize,
    f: impl Fn(f64, f64) -> f64,
) {
    let xs = read_f64_vec(lhs, n);
    let ys = read_f64_vec(rhs, n);
    let zs: Vec<f64> = xs.iter().zip(ys.iter()).map(|(&a, &b)| f(a, b)).collect();
    write_f64_vec(output, &zs);
}

pub fn binary_i32(
    lhs: &[u8],
    rhs: &[u8],
    output: &mut [u8],
    n: usize,
    f: impl Fn(i32, i32) -> i32,
) {
    let xs = read_i32_vec(lhs, n);
    let ys = read_i32_vec(rhs, n);
    let zs: Vec<i32> = xs.iter().zip(ys.iter()).map(|(&a, &b)| f(a, b)).collect();
    write_i32_vec(output, &zs);
}

pub fn binary_u8(lhs: &[u8], rhs: &[u8], output: &mut [u8], f: impl Fn(u8, u8) -> u8) {
    for i in 0..lhs.len() {
        output[i] = f(lhs[i], rhs[i]);
    }
}

// ──────────────────────────── MatMul ────────────────────────────

/// f32 matmul: `c[m,n] = a[m,k] × b[k,n]` (row-major).
pub fn matmul_f32(a: &[u8], b: &[u8], c: &mut [u8], m: usize, k: usize, n: usize) {
    let av = read_f32_vec(a, m * k);
    let bv = read_f32_vec(b, k * n);
    let mut cv = vec![0.0f32; m * n];
    // Wider rows reuse each left operand across contiguous output columns.
    // Each output still starts at +0 and visits the inner axis in order.
    if n < 4 {
        for i in 0..m {
            for j in 0..n {
                let mut acc = 0.0f32;
                for kk in 0..k {
                    acc += av[i * k + kk] * bv[kk * n + j];
                }
                cv[i * n + j] = acc;
            }
        }
    } else if k != 0 {
        for (a_row, c_row) in av.chunks_exact(k).zip(cv.chunks_exact_mut(n)) {
            for (&left, b_row) in a_row.iter().zip(bv.chunks_exact(n)) {
                for (out, &right) in c_row.iter_mut().zip(b_row) {
                    *out += left * right;
                }
            }
        }
    }
    write_f32_vec(c, &cv);
}

/// f64 matmul: `c[m,n] = a[m,k] × b[k,n]` (row-major), accumulating in f64.
pub fn matmul_f64(a: &[u8], b: &[u8], c: &mut [u8], m: usize, k: usize, n: usize) {
    let av = read_f64_vec(a, m * k);
    let bv = read_f64_vec(b, k * n);
    let mut cv = vec![0.0f64; m * n];
    for i in 0..m {
        for j in 0..n {
            let mut acc = 0.0f64;
            for kk in 0..k {
                acc += av[i * k + kk] * bv[kk * n + j];
            }
            cv[i * n + j] = acc;
        }
    }
    write_f64_vec(c, &cv);
}

pub fn matmul_i32(a: &[u8], b: &[u8], c: &mut [u8], m: usize, k: usize, n: usize) {
    let av = read_i32_vec(a, m * k);
    let bv = read_i32_vec(b, k * n);
    let mut cv = vec![0i32; m * n];
    for i in 0..m {
        for j in 0..n {
            let mut acc = 0i32;
            for kk in 0..k {
                acc = acc.wrapping_add(av[i * k + kk].wrapping_mul(bv[kk * n + j]));
            }
            cv[i * n + j] = acc;
        }
    }
    write_i32_vec(c, &cv);
}

pub fn matmul_u8(a: &[u8], b: &[u8], c: &mut [u8], m: usize, k: usize, n: usize) {
    for i in 0..m {
        for j in 0..n {
            let mut acc: u8 = 0;
            for kk in 0..k {
                acc = acc.wrapping_add(a[i * k + kk].wrapping_mul(b[kk * n + j]));
            }
            c[i * n + j] = acc;
        }
    }
}

// ──────────────────────────── Reduction helpers ────────────────────────────

/// Compute strides for a row-major shape.  `dims = [d0, d1, ..., dr-1]` →
/// `strides = [d1*d2*...*dr-1, d2*...*dr-1, ..., 1]`.
pub fn row_major_strides(dims: &[u32]) -> Vec<usize> {
    let r = dims.len();
    if r == 0 {
        return Vec::new();
    }
    let mut strides = vec![0usize; r];
    strides[r - 1] = 1;
    for i in (0..r - 1).rev() {
        strides[i] = strides[i + 1] * dims[i + 1] as usize;
    }
    strides
}

/// Total number of elements in a shape.
pub fn numel(dims: &[u32]) -> usize {
    dims.iter().map(|&d| d as usize).product()
}

/// Decompose a flat index into multidim coordinates per `dims`.
// Public index-decomposition helper in this internal module; kept as part of the
// eval API surface even though current call sites use `unravel_with_strides`.
#[allow(dead_code)]
pub fn unravel(mut flat: usize, dims: &[u32]) -> Vec<usize> {
    let r = dims.len();
    let mut coords = vec![0usize; r];
    for i in (0..r).rev() {
        let d = dims[i] as usize;
        coords[i] = flat % d;
        flat /= d;
    }
    coords
}

/// Compose multidim coordinates into a flat row-major index.
pub fn ravel(coords: &[usize], strides: &[usize]) -> usize {
    coords.iter().zip(strides.iter()).map(|(c, s)| c * s).sum()
}

/// Reduce f32 along the given axes using `fold` (initialized at `init`).
/// Returns the reduced bytes and the output shape.
// `flat` is the flat input index consumed by `unravel_with_strides`; the range
// loop reflects the stride arithmetic, so iterating by value would obscure it.
#[allow(clippy::needless_range_loop)]
pub fn reduce_f32(
    input: &[u8],
    in_dims: &[u32],
    axes: &[u32],
    keep_dims: bool,
    init: f32,
    fold: impl Fn(f32, f32) -> f32,
) -> (Vec<u8>, Vec<u32>) {
    let rank = in_dims.len();
    let n_in = numel(in_dims);
    let xs = read_f32_vec(input, n_in);

    // Compute output shape.
    let reduce_all = axes.is_empty();
    let mut out_dims: Vec<u32> = Vec::new();
    if reduce_all {
        if keep_dims {
            out_dims = vec![1; rank];
        }
    } else {
        for (i, &d) in in_dims.iter().enumerate() {
            let i = i as u32;
            if axes.contains(&i) {
                if keep_dims {
                    out_dims.push(1);
                }
            } else {
                out_dims.push(d);
            }
        }
    }
    let n_out = numel(&out_dims).max(1);
    let mut acc = vec![init; n_out];

    if fold_f32_single_axis(&xs, in_dims, axes, &mut acc, &fold) {
        let mut out = vec![0u8; n_out * 4];
        write_f32_vec(&mut out, &acc);
        return (out, out_dims);
    }

    let in_strides = row_major_strides(in_dims);
    let out_strides = row_major_strides(&out_dims);

    for flat in 0..n_in {
        let in_coords = unravel_with_strides(flat, &in_strides, rank);
        // Map input coords → output coords.
        let out_coords: Vec<usize> = if reduce_all {
            if keep_dims {
                vec![0; rank]
            } else {
                Vec::new()
            }
        } else {
            let mut oc = Vec::new();
            for (i, &c) in in_coords.iter().enumerate() {
                let i = i as u32;
                if axes.contains(&i) {
                    if keep_dims {
                        oc.push(0);
                    }
                } else {
                    oc.push(c);
                }
            }
            oc
        };
        let out_flat = ravel(&out_coords, &out_strides);
        acc[out_flat] = fold(acc[out_flat], xs[flat]);
    }

    let mut out = vec![0u8; n_out * 4];
    write_f32_vec(&mut out, &acc);
    (out, out_dims)
}

/// Fold a single explicit axis without allocating input/output coordinates.
///
/// Input is laid out as [outer, axis, inner]. Each stripe contributes to
/// the same contiguous inner lanes, in the original row-major input order.
fn fold_f32_single_axis(
    values: &[f32],
    dims: &[u32],
    axes: &[u32],
    acc: &mut [f32],
    fold: &impl Fn(f32, f32) -> f32,
) -> bool {
    let [axis] = axes else {
        return false;
    };
    let axis = *axis as usize;
    let Some(&axis_len) = dims.get(axis) else {
        return false;
    };
    if values.is_empty() {
        return true;
    }

    let lanes = numel(&dims[axis + 1..]);
    let group_size = axis_len as usize * lanes;
    for (group, target) in values
        .chunks_exact(group_size)
        .zip(acc.chunks_exact_mut(lanes))
    {
        for stripe in group.chunks_exact(lanes) {
            for (accumulator, &value) in target.iter_mut().zip(stripe) {
                *accumulator = fold(*accumulator, value);
            }
        }
    }
    true
}

/// Reduce f64 along the given axes using `fold` (initialized at `init`).
/// Returns the reduced bytes and the output shape. Mirrors [`reduce_f32`].
// `flat` is the flat input index consumed by `unravel_with_strides`; the range
// loop reflects the stride arithmetic, so iterating by value would obscure it.
#[allow(clippy::needless_range_loop)]
pub fn reduce_f64(
    input: &[u8],
    in_dims: &[u32],
    axes: &[u32],
    keep_dims: bool,
    init: f64,
    fold: impl Fn(f64, f64) -> f64,
) -> (Vec<u8>, Vec<u32>) {
    let rank = in_dims.len();
    let n_in = numel(in_dims);
    let xs = read_f64_vec(input, n_in);

    let reduce_all = axes.is_empty();
    let mut out_dims: Vec<u32> = Vec::new();
    if reduce_all {
        if keep_dims {
            out_dims = vec![1; rank];
        }
    } else {
        for (i, &d) in in_dims.iter().enumerate() {
            let i = i as u32;
            if axes.contains(&i) {
                if keep_dims {
                    out_dims.push(1);
                }
            } else {
                out_dims.push(d);
            }
        }
    }
    let n_out = numel(&out_dims).max(1);
    let mut acc = vec![init; n_out];

    let in_strides = row_major_strides(in_dims);
    let out_strides = row_major_strides(&out_dims);

    for flat in 0..n_in {
        let in_coords = unravel_with_strides(flat, &in_strides, rank);
        let out_coords: Vec<usize> = if reduce_all {
            if keep_dims {
                vec![0; rank]
            } else {
                Vec::new()
            }
        } else {
            let mut oc = Vec::new();
            for (i, &c) in in_coords.iter().enumerate() {
                let i = i as u32;
                if axes.contains(&i) {
                    if keep_dims {
                        oc.push(0);
                    }
                } else {
                    oc.push(c);
                }
            }
            oc
        };
        let out_flat = ravel(&out_coords, &out_strides);
        acc[out_flat] = fold(acc[out_flat], xs[flat]);
    }

    let mut out = vec![0u8; n_out * 8];
    write_f64_vec(&mut out, &acc);
    (out, out_dims)
}

// `flat` is the flat input index consumed by `unravel_with_strides`; the range
// loop reflects the stride arithmetic, so iterating by value would obscure it.
#[allow(clippy::needless_range_loop)]
pub fn reduce_i32(
    input: &[u8],
    in_dims: &[u32],
    axes: &[u32],
    keep_dims: bool,
    init: i32,
    fold: impl Fn(i32, i32) -> i32,
) -> (Vec<u8>, Vec<u32>) {
    let rank = in_dims.len();
    let n_in = numel(in_dims);
    let xs = read_i32_vec(input, n_in);
    let reduce_all = axes.is_empty();
    let mut out_dims: Vec<u32> = Vec::new();
    if reduce_all {
        if keep_dims {
            out_dims = vec![1; rank];
        }
    } else {
        for (i, &d) in in_dims.iter().enumerate() {
            let i = i as u32;
            if axes.contains(&i) {
                if keep_dims {
                    out_dims.push(1);
                }
            } else {
                out_dims.push(d);
            }
        }
    }
    let n_out = numel(&out_dims).max(1);
    let mut acc = vec![init; n_out];
    let in_strides = row_major_strides(in_dims);
    let out_strides = row_major_strides(&out_dims);
    for flat in 0..n_in {
        let in_coords = unravel_with_strides(flat, &in_strides, rank);
        let out_coords: Vec<usize> = if reduce_all {
            if keep_dims {
                vec![0; rank]
            } else {
                Vec::new()
            }
        } else {
            let mut oc = Vec::new();
            for (i, &c) in in_coords.iter().enumerate() {
                let i = i as u32;
                if axes.contains(&i) {
                    if keep_dims {
                        oc.push(0);
                    }
                } else {
                    oc.push(c);
                }
            }
            oc
        };
        let out_flat = ravel(&out_coords, &out_strides);
        acc[out_flat] = fold(acc[out_flat], xs[flat]);
    }
    let mut out = vec![0u8; n_out * 4];
    write_i32_vec(&mut out, &acc);
    (out, out_dims)
}

// `flat` is the flat input index consumed by `unravel_with_strides`; the range
// loop reflects the stride arithmetic, so iterating by value would obscure it.
#[allow(clippy::needless_range_loop)]
pub fn reduce_u8(
    input: &[u8],
    in_dims: &[u32],
    axes: &[u32],
    keep_dims: bool,
    init: u8,
    fold: impl Fn(u8, u8) -> u8,
) -> (Vec<u8>, Vec<u32>) {
    let rank = in_dims.len();
    let n_in = numel(in_dims);
    let reduce_all = axes.is_empty();
    let mut out_dims: Vec<u32> = Vec::new();
    if reduce_all {
        if keep_dims {
            out_dims = vec![1; rank];
        }
    } else {
        for (i, &d) in in_dims.iter().enumerate() {
            let i = i as u32;
            if axes.contains(&i) {
                if keep_dims {
                    out_dims.push(1);
                }
            } else {
                out_dims.push(d);
            }
        }
    }
    let n_out = numel(&out_dims).max(1);
    let mut acc = vec![init; n_out];
    let in_strides = row_major_strides(in_dims);
    let out_strides = row_major_strides(&out_dims);
    for flat in 0..n_in {
        let in_coords = unravel_with_strides(flat, &in_strides, rank);
        let out_coords: Vec<usize> = if reduce_all {
            if keep_dims {
                vec![0; rank]
            } else {
                Vec::new()
            }
        } else {
            let mut oc = Vec::new();
            for (i, &c) in in_coords.iter().enumerate() {
                let i = i as u32;
                if axes.contains(&i) {
                    if keep_dims {
                        oc.push(0);
                    }
                } else {
                    oc.push(c);
                }
            }
            oc
        };
        let out_flat = ravel(&out_coords, &out_strides);
        acc[out_flat] = fold(acc[out_flat], input[flat]);
    }
    (acc, out_dims)
}

/// Helper: decompose flat index using precomputed strides.
// Explicit `if divisor == 0` guard is intentional (and clearer than checked_div here); allow the 1.97 manual_checked_ops lint.
#[allow(clippy::manual_checked_ops)]
fn unravel_with_strides(flat: usize, strides: &[usize], rank: usize) -> Vec<usize> {
    let mut coords = vec![0usize; rank];
    let mut remainder = flat;
    for i in 0..rank {
        if strides[i] == 0 {
            coords[i] = 0;
        } else {
            coords[i] = remainder / strides[i];
            remainder %= strides[i];
        }
    }
    coords
}

// ──────────────────────────── Transpose ────────────────────────────

pub fn transpose_bytes(
    input: &[u8],
    in_dims: &[u32],
    perm: &[u32],
    elem_bytes: usize,
) -> (Vec<u8>, Vec<u32>) {
    if let Some(result) = transpose_trailing_pair(input, in_dims, perm, elem_bytes) {
        return result;
    }

    let n = numel(in_dims);
    let mut out = vec![0u8; n * elem_bytes];
    let in_strides = row_major_strides(in_dims);
    let out_dims: Vec<u32> = perm.iter().map(|&p| in_dims[p as usize]).collect();
    let out_strides = row_major_strides(&out_dims);
    for flat_in in 0..n {
        let in_coords = unravel_with_strides(flat_in, &in_strides, in_dims.len());
        let out_coords: Vec<usize> = perm.iter().map(|&p| in_coords[p as usize]).collect();
        let flat_out = ravel(&out_coords, &out_strides);
        out[flat_out * elem_bytes..(flat_out + 1) * elem_bytes]
            .copy_from_slice(&input[flat_in * elem_bytes..(flat_in + 1) * elem_bytes]);
    }
    (out, out_dims)
}

/// A raw placed request need not pass MatrixIR's permutation validation.
/// Recognize only an identity prefix followed by a swap of the final pair.
fn transpose_trailing_pair(
    input: &[u8],
    dims: &[u32],
    perm: &[u32],
    elem_bytes: usize,
) -> Option<(Vec<u8>, Vec<u32>)> {
    let [.., rows, cols] = dims else {
        return None;
    };
    let split = dims.len() - 2;
    let (prefix, [last, penultimate]) = perm.split_at_checked(split)? else {
        return None;
    };
    if *last as usize != split + 1
        || *penultimate as usize != split
        || !prefix
            .iter()
            .enumerate()
            .all(|(axis, &source)| axis == source as usize)
    {
        return None;
    }

    let bytes = numel(dims) * elem_bytes;
    let input = input.get(..bytes)?;
    let mut out_dims = dims.to_vec();
    out_dims.swap(split, split + 1);
    let mut out = vec![0u8; bytes];
    if bytes == 0 {
        return Some((out, out_dims));
    }

    let (rows, cols) = (*rows as usize, *cols as usize);
    let plane_bytes = rows * cols * elem_bytes;
    for (source, target) in input
        .chunks_exact(plane_bytes)
        .zip(out.chunks_exact_mut(plane_bytes))
    {
        if elem_bytes == 4 {
            transpose_four_byte_plane(source, target, rows, cols);
        } else {
            for_each_transpose_index(rows, cols, |read, write| {
                let read = read * elem_bytes;
                let write = write * elem_bytes;
                target[write..write + elem_bytes]
                    .copy_from_slice(&source[read..read + elem_bytes]);
            });
        }
    }
    Some((out, out_dims))
}

fn transpose_four_byte_plane(source: &[u8], target: &mut [u8], rows: usize, cols: usize) {
    // Both slices contain exactly one plane. Using byte arrays keeps every
    // word opaque and requires no alignment or endian conversion.
    let (source, _) = source.as_chunks::<4>();
    let (target, _) = target.as_chunks_mut::<4>();
    for_each_transpose_index(rows, cols, |read, write| target[write] = source[read]);
}

fn for_each_transpose_index(rows: usize, cols: usize, mut copy_word: impl FnMut(usize, usize)) {
    // Tiles bound the active source and destination rows.
    const TILE: usize = 32;
    for row_tile in (0..rows).step_by(TILE) {
        for col_tile in (0..cols).step_by(TILE) {
            for row in row_tile..(row_tile + TILE).min(rows) {
                for col in col_tile..(col_tile + TILE).min(cols) {
                    copy_word(row * cols + col, col * rows + row);
                }
            }
        }
    }
}

// ──────────────────────────── Broadcast ────────────────────────────

/// Expand a validated equal-rank broadcast by copying contiguous byte blocks.
pub fn broadcast_bytes(
    input: &[u8],
    in_dims: &[u32],
    target_dims: &[u32],
    elem_bytes: usize,
) -> Vec<u8> {
    if target_dims.contains(&0) || elem_bytes == 0 {
        return Vec::new();
    }

    let output_bytes = numel(target_dims) * elem_bytes;
    let Some(last_expanded) = in_dims
        .iter()
        .zip(target_dims)
        .rposition(|(input, target)| input != target)
    else {
        return input[..output_bytes].to_vec();
    };

    // The unchanged suffix is contiguous in both layouts. Only the prefix
    // needs an index calculation. Many broadcasts repeat one complete row.
    let (in_prefix, suffix) = in_dims.split_at(last_expanded + 1);
    let target_prefix = &target_dims[..in_prefix.len()];
    let block_bytes = numel(suffix) * elem_bytes;
    let block_count = output_bytes / block_bytes;
    if in_prefix.iter().all(|&dim| dim == 1) {
        return input[..block_bytes].repeat(block_count);
    }

    let mut out = Vec::with_capacity(output_bytes);
    for block in 0..block_count {
        let mut remaining = block;
        let mut source_block = 0;
        let mut source_stride = 1;
        for (&input_dim, &target_dim) in in_prefix.iter().zip(target_prefix).rev() {
            let target_dim = target_dim as usize;
            if input_dim != 1 {
                source_block += (remaining % target_dim) * source_stride;
                source_stride *= input_dim as usize;
            }
            remaining /= target_dim;
        }
        let start = source_block * block_bytes;
        out.extend_from_slice(&input[start..start + block_bytes]);
    }
    out
}

// ──────────────────────────── Slice ────────────────────────────
//
// MX01 V2 op: take a contiguous-stride slice along one axis.  Output
// shape matches input on every other axis; the sliced axis has
// `ceil((end - start) / step)` elements.

/// Slice `input` along `axis` with `start`, `end`, `step`.  Returns
/// `(out_bytes, out_dims)`.  The validator has already checked the
/// parameters; this function trusts its inputs.
pub fn slice_bytes(
    input: &[u8],
    in_dims: &[u32],
    axis: u32,
    start: u32,
    end: u32,
    step: u32,
    elem_bytes: usize,
) -> (Vec<u8>, Vec<u32>) {
    let span = end - start;
    let new_dim = span.div_ceil(step);
    let mut out_dims = in_dims.to_vec();
    out_dims[axis as usize] = new_dim;
    let n_out = numel(&out_dims);
    let mut out = vec![0u8; n_out * elem_bytes];
    let in_strides = row_major_strides(in_dims);
    let out_strides = row_major_strides(&out_dims);
    for flat_out in 0..n_out {
        // Decompose the output linear index into per-axis coords using
        // the output dims.
        let out_coords = unravel_with_strides(flat_out, &out_strides, out_dims.len());
        // Reconstruct the input coords: same on every axis except the
        // sliced one, where in_coord = start + out_coord * step.
        let mut in_coords = out_coords.clone();
        in_coords[axis as usize] = start as usize + out_coords[axis as usize] * step as usize;
        let flat_in = ravel(&in_coords, &in_strides);
        out[flat_out * elem_bytes..(flat_out + 1) * elem_bytes]
            .copy_from_slice(&input[flat_in * elem_bytes..(flat_in + 1) * elem_bytes]);
    }
    (out, out_dims)
}

// ──────────────────────────── Concat ────────────────────────────
//
// MX01 V2 op: concatenate two or more inputs along one axis.  All
// inputs share dtype and shape on every axis except the concat axis;
// the output's dim on that axis is the sum of input dims.
//
// We walk the output index space.  For each output element, decide
// which input it belongs to (by checking the axis offset against
// running input sizes) and read the corresponding input byte.

/// Concatenate `inputs` (each with its dims) along `axis`.  All
/// inputs must agree on dtype and on every non-axis dim — the
/// validator has already enforced that.
pub fn concat_bytes(
    inputs: &[(&[u8], &[u32])],
    axis: u32,
    elem_bytes: usize,
) -> (Vec<u8>, Vec<u32>) {
    assert!(!inputs.is_empty(), "concat_bytes called with no inputs");
    let first_dims = inputs[0].1;
    let rank = first_dims.len();
    let mut out_dims: Vec<u32> = first_dims.to_vec();
    let mut axis_total: u32 = 0;
    for (_, dims) in inputs.iter() {
        axis_total += dims[axis as usize];
    }
    out_dims[axis as usize] = axis_total;

    let n_out = numel(&out_dims);
    let mut out = vec![0u8; n_out * elem_bytes];
    let out_strides = row_major_strides(&out_dims);

    // Per-input strides + cumulative axis offset.
    let mut input_offsets: Vec<u32> = Vec::with_capacity(inputs.len());
    let mut cum: u32 = 0;
    for (_, dims) in inputs.iter() {
        input_offsets.push(cum);
        cum += dims[axis as usize];
    }
    let input_strides: Vec<Vec<usize>> = inputs.iter().map(|(_, d)| row_major_strides(d)).collect();

    for flat_out in 0..n_out {
        let out_coords = unravel_with_strides(flat_out, &out_strides, rank);
        let axis_coord = out_coords[axis as usize] as u32;
        // Find which input this output element comes from.
        let mut chosen = 0usize;
        for (i, &off) in input_offsets.iter().enumerate() {
            let end = off + inputs[i].1[axis as usize];
            if axis_coord < end {
                chosen = i;
                break;
            }
            chosen = i; // keep advancing — last hit wins for axis_coord == axis_total
        }
        let local_axis = axis_coord - input_offsets[chosen];
        let mut in_coords = out_coords.clone();
        in_coords[axis as usize] = local_axis as usize;
        let flat_in = ravel(&in_coords, &input_strides[chosen]);
        let src = inputs[chosen].0;
        out[flat_out * elem_bytes..(flat_out + 1) * elem_bytes]
            .copy_from_slice(&src[flat_in * elem_bytes..(flat_in + 1) * elem_bytes]);
    }
    (out, out_dims)
}

// ──────────────────────────── Cast ────────────────────────────

pub fn cast(input: &[u8], src: DType, dst: DType, n: usize) -> Vec<u8> {
    let mut out = vec![0u8; n * dtype_size(dst)];
    match (src, dst) {
        (DType::F32, DType::F32) => out.copy_from_slice(input),
        (DType::U8, DType::U8) => out.copy_from_slice(input),
        (DType::I32, DType::I32) => out.copy_from_slice(input),
        (DType::F32, DType::I32) => {
            let xs = read_f32_vec(input, n);
            let ys: Vec<i32> = xs.iter().map(|&x| x as i32).collect();
            write_i32_vec(&mut out, &ys);
        }
        (DType::F32, DType::U8) => {
            let xs = read_f32_vec(input, n);
            for (i, &x) in xs.iter().enumerate() {
                let v = if x < 0.0 {
                    0u8
                } else if x > 255.0 {
                    255u8
                } else {
                    x as u8
                };
                out[i] = v;
            }
        }
        (DType::I32, DType::F32) => {
            let xs = read_i32_vec(input, n);
            let ys: Vec<f32> = xs.iter().map(|&x| x as f32).collect();
            write_f32_vec(&mut out, &ys);
        }
        (DType::I32, DType::U8) => {
            let xs = read_i32_vec(input, n);
            for (i, &x) in xs.iter().enumerate() {
                let v = x.clamp(0, 255) as u8;
                out[i] = v;
            }
        }
        (DType::U8, DType::F32) => {
            let xs: Vec<f32> = input.iter().map(|&x| x as f32).collect();
            write_f32_vec(&mut out, &xs);
        }
        (DType::U8, DType::I32) => {
            let xs: Vec<i32> = input.iter().map(|&x| x as i32).collect();
            write_i32_vec(&mut out, &xs);
        }
        // f64 conversions (MX12).
        (DType::F64, DType::F64) => out.copy_from_slice(input),
        (DType::F64, DType::F32) => {
            let xs = read_f64_vec(input, n);
            let ys: Vec<f32> = xs.iter().map(|&x| x as f32).collect();
            write_f32_vec(&mut out, &ys);
        }
        (DType::F32, DType::F64) => {
            let xs = read_f32_vec(input, n);
            let ys: Vec<f64> = xs.iter().map(|&x| x as f64).collect();
            write_f64_vec(&mut out, &ys);
        }
        (DType::F64, DType::I32) => {
            let xs = read_f64_vec(input, n);
            let ys: Vec<i32> = xs.iter().map(|&x| x as i32).collect();
            write_i32_vec(&mut out, &ys);
        }
        (DType::I32, DType::F64) => {
            let xs = read_i32_vec(input, n);
            let ys: Vec<f64> = xs.iter().map(|&x| x as f64).collect();
            write_f64_vec(&mut out, &ys);
        }
        (DType::F64, DType::U8) => {
            let xs = read_f64_vec(input, n);
            for (i, &x) in xs.iter().enumerate() {
                out[i] = if x < 0.0 {
                    0u8
                } else if x > 255.0 {
                    255u8
                } else {
                    x as u8
                };
            }
        }
        (DType::U8, DType::F64) => {
            let xs: Vec<f64> = input.iter().map(|&x| x as f64).collect();
            write_f64_vec(&mut out, &xs);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f32_round_trip() {
        let mut buf = vec![0u8; 12];
        write_f32_vec(&mut buf, &[1.0, 2.0, 3.0]);
        let r = read_f32_vec(&buf, 3);
        assert_eq!(r, vec![1.0, 2.0, 3.0]);
    }

    #[test]
    fn matmul_2x2() {
        // [[1,2],[3,4]] × [[5,6],[7,8]] = [[19,22],[43,50]]
        let a = [1.0f32, 2.0, 3.0, 4.0];
        let b = [5.0f32, 6.0, 7.0, 8.0];
        let mut a_b = vec![0u8; 16];
        let mut b_b = vec![0u8; 16];
        write_f32_vec(&mut a_b, &a);
        write_f32_vec(&mut b_b, &b);
        let mut c_b = vec![0u8; 16];
        matmul_f32(&a_b, &b_b, &mut c_b, 2, 2, 2);
        let c = read_f32_vec(&c_b, 4);
        assert_eq!(c, vec![19.0, 22.0, 43.0, 50.0]);
    }

    #[test]
    fn matmul_f32_preserves_each_dot_order() {
        let values = [16_777_216.0f32, 1.0, -16_777_216.0, -0.0, 0.25, -3.0];
        for (rows, inner, columns) in [(2, 3, 1), (2, 3, 4), (3, 5, 7), (2, 0, 4)] {
            let left: Vec<_> = (0..rows * inner)
                .map(|i| values[i % values.len()])
                .collect();
            let right: Vec<_> = (0..inner * columns)
                .map(|i| if i % 3 == 0 { -1.0f32 } else { 1.0 })
                .collect();
            let left_bytes: Vec<_> = left.iter().flat_map(|v| v.to_le_bytes()).collect();
            let right_bytes: Vec<_> = right.iter().flat_map(|v| v.to_le_bytes()).collect();
            let mut expected = Vec::new();
            for row in 0..rows {
                for column in 0..columns {
                    let mut dot = 0.0f32;
                    for index in 0..inner {
                        dot += left[row * inner + index] * right[index * columns + column];
                    }
                    expected.extend_from_slice(&dot.to_le_bytes());
                }
            }
            let mut actual = vec![0xff; expected.len()];
            matmul_f32(&left_bytes, &right_bytes, &mut actual, rows, inner, columns);
            assert_eq!(actual, expected, "shape {rows}×{inner}×{columns}");
        }
    }

    #[test]
    fn transpose_2x3_to_3x2() {
        // [[0,1,2],[3,4,5]] → [[0,3],[1,4],[2,5]]
        let xs: [f32; 6] = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0];
        let mut input = vec![0u8; 24];
        write_f32_vec(&mut input, &xs);
        let (out, out_dims) = transpose_bytes(&input, &[2, 3], &[1, 0], 4);
        assert_eq!(out_dims, vec![3, 2]);
        let r = read_f32_vec(&out, 6);
        assert_eq!(r, vec![0.0, 3.0, 1.0, 4.0, 2.0, 5.0]);
    }

    #[test]
    fn reduce_sum_along_axis() {
        // [[1,2],[3,4]] reduce sum axis=0 → [4, 6]
        let xs = [1.0f32, 2.0, 3.0, 4.0];
        let mut input = vec![0u8; 16];
        write_f32_vec(&mut input, &xs);
        let (out, out_dims) = reduce_f32(&input, &[2, 2], &[0], false, 0.0, |a, b| a + b);
        assert_eq!(out_dims, vec![2]);
        let r = read_f32_vec(&out, 2);
        assert_eq!(r, vec![4.0, 6.0]);
    }

    #[test]
    fn cast_f32_to_i32_truncates() {
        let xs = [1.7f32, -2.3, 3.9];
        let mut input = vec![0u8; 12];
        write_f32_vec(&mut input, &xs);
        let out = cast(&input, DType::F32, DType::I32, 3);
        let r = read_i32_vec(&out, 3);
        assert_eq!(r, vec![1, -2, 3]);
    }

    #[test]
    fn cast_f32_to_u8_clamps() {
        let xs = [-10.0f32, 100.5, 300.0];
        let mut input = vec![0u8; 12];
        write_f32_vec(&mut input, &xs);
        let out = cast(&input, DType::F32, DType::U8, 3);
        assert_eq!(out, vec![0u8, 100u8, 255u8]);
    }

    #[test]
    fn broadcast_1x3_to_2x3() {
        let xs = [1.0f32, 2.0, 3.0];
        let mut input = vec![0u8; 12];
        write_f32_vec(&mut input, &xs);
        let out = broadcast_bytes(&input, &[1, 3], &[2, 3], 4);
        let r = read_f32_vec(&out, 6);
        assert_eq!(r, vec![1.0, 2.0, 3.0, 1.0, 2.0, 3.0]);
    }

    #[test]
    fn broadcast_repeats_blocks_across_separated_axes() {
        let input: Vec<u8> = (0..16).collect();
        let mut expected = Vec::new();
        for _ in 0..2 {
            for row in 0..2 {
                for _ in 0..3 {
                    expected.extend_from_slice(&input[row * 8..(row + 1) * 8]);
                }
            }
        }
        assert_eq!(
            broadcast_bytes(&input, &[1, 2, 1, 4], &[2, 2, 3, 4], 2),
            expected
        );
        assert_eq!(broadcast_bytes(&input, &[2, 4], &[2, 4], 2), input);
        assert!(broadcast_bytes(&[], &[0, 1], &[0, 4], 2).is_empty());
        assert_eq!(broadcast_bytes(&input[..2], &[], &[], 2), input[..2]);
    }

    // ── Slice tests (MX01 Phase 3a / DSP01 prerequisite) ────────

    #[test]
    fn slice_axis0_step1_contiguous_range() {
        // Input [4]: [10, 20, 30, 40] → slice axis 0, 1..3, step 1 → [20, 30].
        let xs = [10.0f32, 20.0, 30.0, 40.0];
        let mut input = vec![0u8; 16];
        write_f32_vec(&mut input, &xs);
        let (out, dims) = slice_bytes(&input, &[4], 0, 1, 3, 1, 4);
        assert_eq!(dims, vec![2]);
        assert_eq!(read_f32_vec(&out, 2), vec![20.0, 30.0]);
    }

    #[test]
    fn slice_step2_picks_even_indices() {
        // The "extract even-indexed elements" pattern that FFT
        // butterflies need.
        let xs = [0.0f32, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0];
        let mut input = vec![0u8; 32];
        write_f32_vec(&mut input, &xs);
        let (out, dims) = slice_bytes(&input, &[8], 0, 0, 8, 2, 4);
        assert_eq!(dims, vec![4]);
        assert_eq!(read_f32_vec(&out, 4), vec![0.0, 2.0, 4.0, 6.0]);
    }

    #[test]
    fn slice_step2_offset_picks_odd_indices() {
        // Odd-indexed extraction: start=1, end=8, step=2 → [1, 3, 5, 7].
        let xs = [0.0f32, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0];
        let mut input = vec![0u8; 32];
        write_f32_vec(&mut input, &xs);
        let (out, dims) = slice_bytes(&input, &[8], 0, 1, 8, 2, 4);
        assert_eq!(dims, vec![4]);
        assert_eq!(read_f32_vec(&out, 4), vec![1.0, 3.0, 5.0, 7.0]);
    }

    #[test]
    fn slice_inner_axis_of_2d_tensor() {
        // 2x3 tensor; slice axis 1 (inner), pick middle column.
        // Input:
        //   [[1, 2, 3],
        //    [4, 5, 6]]
        // After slice axis=1, 1..2 → [[2], [4 + 1 = 5]] = [[2], [5]]
        let xs = [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0];
        let mut input = vec![0u8; 24];
        write_f32_vec(&mut input, &xs);
        let (out, dims) = slice_bytes(&input, &[2, 3], 1, 1, 2, 1, 4);
        assert_eq!(dims, vec![2, 1]);
        assert_eq!(read_f32_vec(&out, 2), vec![2.0, 5.0]);
    }

    #[test]
    fn slice_empty_range_yields_empty_axis() {
        // start == end → zero-width slice on that axis.
        let xs = [1.0f32, 2.0, 3.0, 4.0];
        let mut input = vec![0u8; 16];
        write_f32_vec(&mut input, &xs);
        let (out, dims) = slice_bytes(&input, &[4], 0, 2, 2, 1, 4);
        assert_eq!(dims, vec![0]);
        assert!(out.is_empty());
    }

    // ── Concat tests (MX01 Phase 3b.i / DSP01 FFT prerequisite) ──

    #[test]
    fn concat_two_1d_tensors_axis0() {
        let xs1 = [1.0f32, 2.0, 3.0];
        let xs2 = [10.0f32, 20.0];
        let mut a = vec![0u8; 12];
        let mut b = vec![0u8; 8];
        write_f32_vec(&mut a, &xs1);
        write_f32_vec(&mut b, &xs2);
        let (out, dims) = concat_bytes(&[(&a, &[3]), (&b, &[2])], 0, 4);
        assert_eq!(dims, vec![5]);
        assert_eq!(read_f32_vec(&out, 5), vec![1.0, 2.0, 3.0, 10.0, 20.0]);
    }

    #[test]
    fn concat_three_1d_tensors_axis0() {
        let xs1 = [1.0f32];
        let xs2 = [2.0f32, 3.0];
        let xs3 = [4.0f32, 5.0, 6.0];
        let mut a = vec![0u8; 4];
        let mut b = vec![0u8; 8];
        let mut c = vec![0u8; 12];
        write_f32_vec(&mut a, &xs1);
        write_f32_vec(&mut b, &xs2);
        write_f32_vec(&mut c, &xs3);
        let (out, dims) = concat_bytes(&[(&a, &[1]), (&b, &[2]), (&c, &[3])], 0, 4);
        assert_eq!(dims, vec![6]);
        assert_eq!(read_f32_vec(&out, 6), vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
    }

    #[test]
    fn concat_2d_axis0_stacks_rows() {
        // [[1,2,3]] ++ [[4,5,6], [7,8,9]] along axis 0 → 3x3.
        let a_data = [1.0f32, 2.0, 3.0];
        let b_data = [4.0f32, 5.0, 6.0, 7.0, 8.0, 9.0];
        let mut a = vec![0u8; 12];
        let mut b = vec![0u8; 24];
        write_f32_vec(&mut a, &a_data);
        write_f32_vec(&mut b, &b_data);
        let (out, dims) = concat_bytes(&[(&a, &[1, 3]), (&b, &[2, 3])], 0, 4);
        assert_eq!(dims, vec![3, 3]);
        assert_eq!(
            read_f32_vec(&out, 9),
            vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0]
        );
    }

    #[test]
    fn concat_2d_axis1_interleaves_columns() {
        // [[1,2], [3,4]] ++ [[5,6,7], [8,9,10]] along axis 1 → 2x5.
        let a_data = [1.0f32, 2.0, 3.0, 4.0];
        let b_data = [5.0f32, 6.0, 7.0, 8.0, 9.0, 10.0];
        let mut a = vec![0u8; 16];
        let mut b = vec![0u8; 24];
        write_f32_vec(&mut a, &a_data);
        write_f32_vec(&mut b, &b_data);
        let (out, dims) = concat_bytes(&[(&a, &[2, 2]), (&b, &[2, 3])], 1, 4);
        assert_eq!(dims, vec![2, 5]);
        assert_eq!(
            read_f32_vec(&out, 10),
            vec![1.0, 2.0, 5.0, 6.0, 7.0, 3.0, 4.0, 8.0, 9.0, 10.0]
        );
    }

    #[test]
    fn concat_then_slice_round_trips_pairs() {
        // The FFT pattern: produce a tensor by concat'ing two halves,
        // then slice it back into halves and verify each matches.
        let even = [0.0f32, 2.0, 4.0, 6.0];
        let odd = [1.0f32, 3.0, 5.0, 7.0];
        let mut e = vec![0u8; 16];
        let mut o = vec![0u8; 16];
        write_f32_vec(&mut e, &even);
        write_f32_vec(&mut o, &odd);
        let (concat, dims) = concat_bytes(&[(&e, &[4]), (&o, &[4])], 0, 4);
        assert_eq!(dims, vec![8]);
        // Slice the first half back.
        let (re_even, _) = slice_bytes(&concat, &dims, 0, 0, 4, 1, 4);
        assert_eq!(read_f32_vec(&re_even, 4), vec![0.0, 2.0, 4.0, 6.0]);
        let (re_odd, _) = slice_bytes(&concat, &dims, 0, 4, 8, 1, 4);
        assert_eq!(read_f32_vec(&re_odd, 4), vec![1.0, 3.0, 5.0, 7.0]);
    }
}

#[cfg(test)]
#[path = "eval_layout_tests.rs"]
mod layout_tests;

#[cfg(test)]
#[path = "eval_transpose_words_tests.rs"]
mod eval_transpose_words_tests;
