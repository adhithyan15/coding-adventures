//! Byte-level references for the layout evaluators.

use crate::eval::{broadcast_bytes, concat_bytes, slice_bytes};

fn coordinates(mut flat: usize, dims: &[u32]) -> Vec<usize> {
    let mut result = vec![0; dims.len()];
    for (axis, &dim) in dims.iter().enumerate().rev() {
        result[axis] = flat % dim as usize;
        flat /= dim as usize;
    }
    result
}

fn elements(dims: &[u32]) -> usize {
    dims.iter().map(|&dim| dim as usize).product()
}

fn scalar_bytes<'a>(
    buffer: &'a [u8],
    dims: &[u32],
    coords: &[usize],
    elem_bytes: usize,
) -> &'a [u8] {
    let index = dims
        .iter()
        .zip(coords)
        .fold(0, |index, (&dim, &coord)| index * dim as usize + coord);
    let offset = index * elem_bytes;
    &buffer[offset..offset + elem_bytes]
}

fn reference_slice(
    input: &[u8],
    dims: &[u32],
    axis: usize,
    start: u32,
    end: u32,
    step: u32,
    elem_bytes: usize,
) -> (Vec<u8>, Vec<u32>) {
    let selected: Vec<_> = (start..end).step_by(step as usize).collect();
    let mut shape = dims.to_vec();
    shape[axis] = selected.len() as u32;
    let mut output = Vec::new();
    for flat in 0..elements(&shape) {
        let mut coord = coordinates(flat, &shape);
        coord[axis] = selected[coord[axis]] as usize;
        output.extend_from_slice(scalar_bytes(input, dims, &coord, elem_bytes));
    }
    (output, shape)
}

fn reference_concat(
    inputs: &[(&[u8], &[u32])],
    axis: usize,
    elem_bytes: usize,
) -> (Vec<u8>, Vec<u32>) {
    let mut shape = inputs[0].1.to_vec();
    shape[axis] = inputs.iter().map(|(_, dims)| dims[axis]).sum();
    let mut output = Vec::new();
    for flat in 0..elements(&shape) {
        let mut coord = coordinates(flat, &shape);
        let (source, dims) = inputs
            .iter()
            .find(|(_, dims)| {
                if coord[axis] < dims[axis] as usize {
                    return true;
                }
                coord[axis] -= dims[axis] as usize;
                false
            })
            .unwrap();
        output.extend_from_slice(scalar_bytes(source, dims, &coord, elem_bytes));
    }
    (output, shape)
}

fn reference_broadcast(input: &[u8], dims: &[u32], shape: &[u32], elem_bytes: usize) -> Vec<u8> {
    let mut output = Vec::new();
    for flat in 0..elements(shape) {
        let mut coord = coordinates(flat, shape);
        for (&dim, index) in dims.iter().zip(&mut coord) {
            if dim == 1 {
                *index = 0;
            }
        }
        output.extend_from_slice(scalar_bytes(input, dims, &coord, elem_bytes));
    }
    output
}

struct Generator(u64);

impl Generator {
    fn next(&mut self, limit: u32) -> u32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((value ^ (value >> 31)) % u64::from(limit)) as u32
    }

    fn bytes(&mut self, dims: &[u32], elem_bytes: usize) -> Vec<u8> {
        (0..elements(dims) * elem_bytes)
            .map(|_| self.next(256) as u8)
            .collect()
    }
}

pub fn exercise_layouts(seed: u64) {
    let mut random = Generator(seed);
    let elem_bytes = [1, 4, 8][random.next(3) as usize];

    let rank = random.next(6);
    let target: Vec<_> = (0..rank).map(|_| random.next(5)).collect();
    let source: Vec<_> = target
        .iter()
        .map(|&dim| if random.next(3) == 0 { 1 } else { dim })
        .collect();
    let input = random.bytes(&source, elem_bytes);
    assert_eq!(
        broadcast_bytes(&input, &source, &target, elem_bytes),
        reference_broadcast(&input, &source, &target, elem_bytes),
        "broadcast seed {seed}"
    );

    let rank = rank + 1;
    let dims: Vec<_> = (0..rank).map(|_| random.next(6)).collect();
    let axis = random.next(rank) as usize;
    let start = random.next(dims[axis] + 1);
    let end = start + random.next(dims[axis] + 1 - start);
    let step = [1, 1, 2, 3, u32::MAX][random.next(5) as usize];
    let input = random.bytes(&dims, elem_bytes);
    assert_eq!(
        slice_bytes(&input, &dims, axis as u32, start, end, step, elem_bytes),
        reference_slice(&input, &dims, axis, start, end, step, elem_bytes),
        "slice seed {seed}"
    );

    let operand_count = 2 + random.next(5);
    let concat_dims: Vec<_> = (0..operand_count)
        .map(|_| {
            let mut shape = dims.clone();
            shape[axis] = random.next(5);
            shape
        })
        .collect();
    let concat_bytes_in: Vec<_> = concat_dims
        .iter()
        .map(|shape| random.bytes(shape, elem_bytes))
        .collect();
    let borrowed: Vec<_> = concat_bytes_in
        .iter()
        .zip(&concat_dims)
        .map(|(bytes, dims)| (bytes.as_slice(), dims.as_slice()))
        .collect();
    assert_eq!(
        concat_bytes(&borrowed, axis as u32, elem_bytes),
        reference_concat(&borrowed, axis, elem_bytes),
        "concat seed {seed}"
    );
}

#[test]
fn layouts_match_independent_byte_oracle() {
    for seed in 0..4_096 {
        exercise_layouts(seed);
    }
}

#[test]
fn layouts_preserve_nan_payloads_and_signed_zero() {
    let values = [0x8000_0000u32, 0x7f81_0102, 0x7fc0_23a4, 0xffcc_000d];
    let bytes: Vec<_> = values.into_iter().flat_map(u32::to_le_bytes).collect();
    assert_eq!(
        broadcast_bytes(&bytes, &[1, 4], &[3, 4], 4),
        bytes.repeat(3)
    );
    assert_eq!(broadcast_bytes(&bytes[..4], &[], &[], 4), bytes[..4]);
    assert_eq!(
        slice_bytes(&bytes, &[2, 2], 1, 1, 2, u32::MAX, 4),
        ([&bytes[4..8], &bytes[12..16]].concat(), vec![2, 1])
    );
    assert_eq!(
        concat_bytes(
            &[
                (&bytes[..8], &[1, 2]),
                (&[], &[0, 2]),
                (&bytes[8..], &[1, 2])
            ],
            0,
            4,
        ),
        (bytes, vec![2, 2])
    );
}

#[test]
fn zero_size_shape_short_circuits_before_suffix_product() {
    let shape = [0, u32::MAX, u32::MAX, u32::MAX];
    assert_eq!(broadcast_bytes(&[], &shape, &shape, 8), Vec::<u8>::new());
    assert_eq!(
        slice_bytes(&[], &shape, 1, 0, 1, 1, 8),
        (vec![], vec![0, 1, u32::MAX, u32::MAX])
    );
    assert_eq!(
        concat_bytes(&[(&[], &shape), (&[], &shape)], 0, 8),
        (vec![], shape.to_vec())
    );
}
