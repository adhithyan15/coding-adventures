use super::{fold_f32_single_axis, reduce_f32, transpose_bytes, transpose_trailing_pair};

#[test]
fn trailing_pair_matches_independent_plane_order_across_tile_edges() {
    for (planes, rows, cols) in [(0u32, 2, 3), (2, 0, 5), (2, 2, 3), (2, 33, 35)] {
        let shape = [planes, rows, cols];
        let input: Vec<_> = (0..planes * rows * cols)
            .flat_map(|index| (index ^ 0x8000_0000).to_le_bytes())
            .collect();
        let mut want = Vec::new();
        for plane in 0..planes {
            for col in 0..cols {
                for row in 0..rows {
                    let index = ((plane * rows + row) * cols + col) as usize * 4;
                    want.extend_from_slice(&input[index..index + 4]);
                }
            }
        }
        let expected = (want, vec![planes, cols, rows]);
        assert_eq!(
            transpose_trailing_pair(&input, &shape, &[0, 2, 1], 4),
            Some(expected.clone())
        );
        assert_eq!(transpose_bytes(&input, &shape, &[0, 2, 1], 4), expected);
    }
}

#[test]
fn transpose_guard_retains_raw_and_generic_layout_paths() {
    let input = [1, 2, 3, 4];
    for permutation in [&[][..], &[0], &[0, 0], &[0, 1], &[2, 0], &[2, 1, 0]] {
        assert_eq!(
            transpose_trailing_pair(&input, &[2, 2], permutation, 1),
            None
        );
    }
    assert_eq!(
        transpose_trailing_pair(&input[..3], &[2, 2], &[1, 0], 1),
        None
    );
    assert_eq!(
        transpose_bytes(&input, &[2, 2], &[0, 0], 1),
        (vec![2, 0, 0, 4], vec![2, 2])
    );
    assert_eq!(
        transpose_bytes(&[0, 1, 2, 3, 4, 5], &[2, 1, 3], &[2, 0, 1], 1),
        (vec![0, 3, 1, 4, 2, 5], vec![3, 2, 1])
    );
}

#[test]
fn single_explicit_axis_folds_in_original_input_order() {
    let input = [16_777_216.0, -0.0, 1.0, -0.0, -16_777_216.0, -0.0];
    let seen = std::cell::RefCell::new(Vec::new());
    let mut result = [-0.0, -0.0];
    let record = |acc: f32, current: f32| {
        seen.borrow_mut().push(current.to_bits());
        acc + current
    };
    assert!(fold_f32_single_axis(
        &input,
        &[1, 3, 2],
        &[1],
        &mut result,
        &record
    ));
    assert_eq!(seen.into_inner(), input.map(f32::to_bits));
    assert_eq!(
        result.map(f32::to_bits),
        [0.0f32.to_bits(), (-0.0f32).to_bits()]
    );

    let raw: Vec<_> = input.into_iter().flat_map(f32::to_le_bytes).collect();
    let (actual, shape) = reduce_f32(&raw, &[1, 3, 2], &[1], true, -0.0, |a, b| a + b);
    assert_eq!(shape, [1, 1, 2]);
    assert_eq!(
        actual,
        [0.0f32.to_le_bytes(), (-0.0f32).to_le_bytes()].concat()
    );
}

#[test]
fn only_an_in_range_single_axis_selects_the_f32_kernel() {
    let fold = |a: f32, b: f32| a + b;
    let mut actual = [-0.0f32; 2];
    for axes in [&[][..], &[0, 1], &[1, 1], &[2], &[u32::MAX]] {
        assert!(!fold_f32_single_axis(
            &[1.0; 4],
            &[2, 2],
            axes,
            &mut actual,
            &fold
        ));
        assert_eq!(actual.map(f32::to_bits), [(-0.0f32).to_bits(); 2]);
    }
    assert!(fold_f32_single_axis(&[], &[0, 2], &[0], &mut actual, &fold));
    assert_eq!(actual.map(f32::to_bits), [(-0.0f32).to_bits(); 2]);
}
