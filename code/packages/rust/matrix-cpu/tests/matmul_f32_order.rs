use std::hint::black_box;

use matrix_cpu::run_graph_on_cpu;
use matrix_ir::{DType, GraphBuilder, Shape};

fn matmul(m: usize, k: usize, n: usize, a: &[f32], b: &[f32]) -> Vec<f32> {
    let mut builder = GraphBuilder::new();
    let lhs = builder.input(DType::F32, Shape::from(&[m as u32, k as u32]));
    let rhs = builder.input(DType::F32, Shape::from(&[k as u32, n as u32]));
    let result = builder.matmul(&lhs, &rhs);
    builder.output(&result);
    let graph = builder.build().unwrap();
    let inputs = [a, b].map(|values| values.iter().flat_map(|x| x.to_le_bytes()).collect());
    let output = run_graph_on_cpu(&graph, &inputs).unwrap().remove(0);
    let (words, remainder) = output.as_chunks::<4>();
    assert!(remainder.is_empty());
    words.iter().map(|&word| f32::from_le_bytes(word)).collect()
}

#[test]
fn f32_matmul_uses_ascending_k_and_separate_rounded_operations() {
    for n in [1, 3, 4, 5, 9] {
        let ordered = matmul(
            1,
            3,
            n,
            &[16_777_216.0, 1.0, -16_777_216.0],
            &vec![1.0; 3 * n],
        );
        let reversed = matmul(
            1,
            3,
            n,
            &[-16_777_216.0, 1.0, 16_777_216.0],
            &vec![1.0; 3 * n],
        );
        assert_eq!(
            ordered.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            vec![0; n]
        );
        assert_eq!(reversed, vec![1.0; n]);

        let mut rhs = vec![1.0; n];
        rhs.extend(std::iter::repeat_n(1.0 - f32::EPSILON, n));
        let left = 1.0 + f32::EPSILON;
        let fused = left.mul_add(rhs[n], -1.0);
        assert_ne!(fused.to_bits(), 0);
        let separate = matmul(1, 2, n, &[-1.0, left], &rhs);
        assert_eq!(
            separate.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            vec![0; n]
        );
    }
}

#[test]
fn f32_matmul_preserves_subnormal_signs_and_empty_shape_semantics() {
    for n in [1, 3, 4, 7] {
        let smallest = f32::from_bits(1);
        let result = matmul(4, 1, n, &[smallest, -smallest, 0.0, -0.0], &vec![1.0; n]);
        let mut expected = Vec::new();
        for bits in [1, 0x8000_0001, 0, 0] {
            expected.extend(std::iter::repeat_n(bits, n));
        }
        assert_eq!(
            result.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            expected
        );

        let empty_inner = matmul(2, 0, n, &[], &[]);
        assert_eq!(
            empty_inner.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            vec![0; 2 * n]
        );
        assert!(matmul(0, 2, n, &[], &vec![1.0; 2 * n]).is_empty());
        assert!(matmul(2, n, 0, &vec![1.0; 2 * n], &[]).is_empty());
    }
    assert!(matmul(0, 0, 0, &[], &[]).is_empty());
}

#[test]
fn f32_matmul_generated_graphs_match_an_independent_scalar_oracle() {
    let mut state = 0x931d_3695u32;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    const SPECIAL: [u32; 13] = [
        0,
        0x8000_0000,
        1,
        0x8000_0001,
        0x007f_ffff,
        0x0080_0000,
        0x7f80_0000,
        0xff80_0000,
        0x7fc0_0042,
        0x7f80_0001,
        0x7f7f_ffff,
        0xff7f_ffff,
        0x4b80_0000,
    ];
    let mut nan_count = 0;
    for case in 0..512 {
        let (m, k, n) = (
            1 + next() as usize % 9,
            1 + next() as usize % 23,
            1 + next() as usize % 19,
        );
        let mut data = |elements| {
            (0..elements)
                .map(|_| {
                    let bits = next();
                    if case % 3 == 0 && bits.is_multiple_of(3) {
                        f32::from_bits(SPECIAL[(bits as usize / 3) % SPECIAL.len()])
                    } else {
                        f32::from_bits((bits & 0x807f_ffff) | 0x3e80_0000)
                    }
                })
                .collect::<Vec<_>>()
        };
        let a = data(m * k);
        let b = data(k * n);
        let observed = matmul(m, k, n, &a, &b);
        assert_eq!(observed.len(), m * n);
        for (lane, actual) in observed.into_iter().enumerate() {
            let row = lane / n;
            let col = lane % n;
            let expected = (0..k).fold(0.0f32, |sum, index| {
                let rounded = black_box(a[row * k + index] * b[index * n + col]);
                black_box(sum + rounded)
            });
            if expected.is_nan() {
                nan_count += 1;
                assert!(actual.is_nan(), "case {case}, lane {lane}");
            } else {
                assert_eq!(
                    actual.to_bits(),
                    expected.to_bits(),
                    "case {case}, lane {lane}"
                );
            }
        }
    }
    assert!(nan_count > 0);
}
