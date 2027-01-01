use super::{accumulate_f32_row_pairs, matmul_f32, paired_f32_rows};

fn encoded(words: &[f32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

fn row_reference(a: &[u8], b: &[u8], m: usize, k: usize, n: usize) -> Vec<u8> {
    let mut output = vec![0; m * n * 4];
    for row in 0..m {
        let input_row = &a[row * k * 4..(row + 1) * k * 4];
        let output_row = &mut output[row * n * 4..(row + 1) * n * 4];
        matmul_f32(input_row, b, output_row, 1, k, n);
    }
    output
}

#[test]
fn paired_schedule_admits_only_the_profiled_closed_envelope() {
    for (k, n) in [(336, 1344), (1344, 336)] {
        for (rows, expected) in [
            (0, 0),
            (39, 0),
            (40, 40),
            (41, 40),
            (159, 158),
            (160, 160),
            (161, 0),
        ] {
            assert_eq!(paired_f32_rows(rows, k, n), expected);
        }
        for (outside_k, outside_n) in [(k - 1, n), (k + 1, n), (k, n - 1), (k, n + 1)] {
            assert_eq!(paired_f32_rows(40, outside_k, outside_n), 0);
        }
    }
    for (k, n) in [(0, 1344), (336, 0), (2, 3), (usize::MAX, usize::MAX)] {
        assert_eq!(paired_f32_rows(40, k, n), 0);
    }
}

#[test]
fn paired_product_and_odd_tail_match_existing_row_implementation() {
    let m = 41;
    for (k, n) in [(336, 1344), (1344, 336)] {
        let left = encoded(
            &(0..m * k)
                .map(|i| (((i * 2677 + i / k * 3) % 8191) as f32 - 4093.0) / 2048.0)
                .collect::<Vec<_>>(),
        );
        let right = encoded(
            &(0..k * n)
                .map(|i| (((i * 1051 + i / n * 13) % 16381) as f32 - 8192.0) / 4096.0)
                .collect::<Vec<_>>(),
        );
        let expected = row_reference(&left, &right, m, k, n);
        let mut output = vec![0xa5; m * n * 4];
        matmul_f32(&left, &right, &mut output, m, k, n);
        assert_eq!(output, expected);
    }
}

#[test]
fn paired_rows_keep_separate_multiplication_and_ascending_inner_order() {
    let up = f32::from_bits(0x3f80_0001);
    let down = f32::from_bits(0x3f7f_ffff);
    let lhs = [16_777_216.0, 1.0, -16_777_216.0].repeat(2);
    let mut c = [0.0; 8];
    accumulate_f32_row_pairs(&lhs, &[1.0; 12], &mut c, 3, 4);
    assert_eq!(c.map(f32::to_bits), [0; 8]);
    // Moving the second term after cancellation would preserve it.
    assert_eq!((lhs[0] + lhs[2]) + lhs[1], 1.0);

    let two_term_rhs = [1.0, 1.0, 1.0, 1.0, down, down, down, down];
    let two_term_lhs = [-1.0, up, -1.0, up];
    c.fill(0.0);
    accumulate_f32_row_pairs(&two_term_lhs, &two_term_rhs, &mut c, 2, 4);
    assert_eq!(c.map(f32::to_bits), [0; 8]);
    assert_ne!(up.mul_add(down, -1.0).to_bits(), c[0].to_bits());
}

#[test]
fn paired_nonfinite_and_finite_edges_match_the_contract() {
    let lhs_words = [
        0.0,
        -0.0,
        f32::from_bits(1),
        f32::from_bits(0x8000_0001),
        f32::MAX,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::from_bits(0x7fc0_0123),
    ];
    let rhs = [
        1.0,
        -1.0,
        0.0,
        -0.0,
        0.5,
        f32::INFINITY,
        f32::from_bits(0xffc0_4567),
        2.0,
    ];
    let m = lhs_words.len();
    let n = rhs.len();
    let expected = row_reference(&encoded(&lhs_words), &encoded(&rhs), m, 1, n);
    let mut c = vec![0.0; m * n];
    accumulate_f32_row_pairs(&lhs_words, &rhs, &mut c, 1, n);
    let (words, _) = expected.as_chunks::<4>();
    for (actual, expected_word) in c.into_iter().zip(words) {
        let expected = f32::from_le_bytes(*expected_word);
        if expected.is_nan() {
            assert!(actual.is_nan());
        } else {
            assert_eq!(actual.to_bits(), expected.to_bits());
        }
    }
}

#[test]
fn zero_and_short_operand_keep_preexisting_output_behavior() {
    let mut output = [0xa5; 16];
    matmul_f32(&[], &[], &mut output, 2, 0, 2);
    assert_eq!(output, [0; 16]);
    matmul_f32(&[], &encoded(&[1.0, 2.0]), &mut [], 0, 1, 2);
    matmul_f32(&encoded(&[1.0, 2.0]), &[], &mut [], 2, 1, 0);

    output.fill(0xa5);
    let bad = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        matmul_f32(&[0; 15], &[0; 16], &mut output, 2, 2, 2);
    }));
    assert!(bad.is_err());
    assert_eq!(output, [0xa5; 16]);
}
