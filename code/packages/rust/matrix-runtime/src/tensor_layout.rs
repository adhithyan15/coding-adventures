//! Row-major byte layout shared by CPU execution and target preparation.
//!
//! Low-level layout routines assume compatible shapes, representable
//! element and byte counts, and enough bytes in the logical input prefix.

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

/// Compose multidim coordinates into a flat row-major index.
pub fn ravel(coords: &[usize], strides: &[usize]) -> usize {
    coords.iter().zip(strides.iter()).map(|(c, s)| c * s).sum()
}

/// Helper: decompose flat index using precomputed strides.
// Explicit `if divisor == 0` guard is intentional (and clearer than checked_div here); allow the 1.97 manual_checked_ops lint.
#[allow(clippy::manual_checked_ops)]
pub fn unravel_with_strides(flat: usize, strides: &[usize], rank: usize) -> Vec<usize> {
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

/// Broadcast the logical prefix of an encoded tensor without decoding its words.
pub fn broadcast_bytes(
    input: &[u8],
    in_dims: &[u32],
    target_dims: &[u32],
    elem_bytes: usize,
) -> Vec<u8> {
    let mut output = vec![0; numel(target_dims) * elem_bytes];
    broadcast_into(input, in_dims, target_dims, elem_bytes, &mut output);
    output
}

/// Fill a pre-sized buffer so target preparation can first reserve its exact
/// byte budget, while CPU execution keeps its existing owned-result API.
pub(crate) fn broadcast_into(
    input: &[u8],
    in_dims: &[u32],
    target_dims: &[u32],
    elem_bytes: usize,
    output: &mut [u8],
) {
    let source_strides = row_major_strides(in_dims);
    let target_strides = row_major_strides(target_dims);
    for flat in 0..numel(target_dims) {
        let mut remainder = flat;
        let mut source = 0;
        // Unravel the target coordinate and ravel the projected source
        // coordinate in one pass without allocating per-element vectors.
        for ((&dimension, &source_stride), &target_stride) in
            in_dims.iter().zip(&source_strides).zip(&target_strides)
        {
            if let Some(coordinate) = remainder.checked_div(target_stride) {
                remainder %= target_stride;
                if dimension != 1 {
                    source += coordinate * source_stride;
                }
            }
        }
        output[flat * elem_bytes..(flat + 1) * elem_bytes]
            .copy_from_slice(&input[source * elem_bytes..(source + 1) * elem_bytes]);
    }
}
