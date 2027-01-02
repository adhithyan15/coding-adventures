use matrix_cpu::{ordered_square_mean_f32_le, OrderedSquareMeanError, SquareMeanOperation};

fn packet(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

fn mean(words: &[u32]) -> Result<u32, OrderedSquareMeanError> {
    ordered_square_mean_f32_le(&packet(words)).map(u32::from_le_bytes)
}

#[test]
fn zero_and_constant_rows_include_both_signs() {
    for count in [128, 144] {
        let zeros = [0, 0x8000_0000].repeat(count / 2);
        assert_eq!(mean(&zeros), Ok(0));
        assert_eq!(mean(&vec![0xc000_0000; count]), Ok(0x4080_0000));
        assert_eq!(mean(&vec![0x4f00_0000; count]), Ok(0x5e80_0000));
    }
}

#[test]
fn underflow_and_ties_are_rounded_at_each_operation() {
    // The square of 2^-75 is a midpoint. Its next word squares just above it.
    for count in [128, 144] {
        assert_eq!(mean(&vec![0x1a00_0000; count]), Ok(0));
        assert_eq!(mean(&vec![0x1a00_0001; count]), Ok(1));
        let mut row = vec![0; count];
        row[..count / 2].fill(0x1a00_0001);
        assert_eq!(mean(&row), Ok(0));
        row[count / 2] = 0x1a00_0001;
        assert_eq!(mean(&row), Ok(1));

        // The square is min-normal and the quotient is subnormal.
        row.fill(0);
        row[count - 1] = 0x2000_0000;
        let expected = if count == 128 {
            0x0001_0000
        } else {
            0x0000_e38e
        };
        assert_eq!(mean(&row), Ok(expected));
    }
}

#[test]
fn separate_square_and_ascending_fold_are_observable() {
    let mut fma_witness = [0; 144];
    fma_witness[..2].copy_from_slice(&[0x3f80_0000, 0x3f00_0005]);
    assert_eq!(mean(&fma_witness), Ok(0x3c0e_38e5));
    let first = f32::from_bits(fma_witness[0]);
    let second = f32::from_bits(fma_witness[1]);
    assert_eq!(
        (second.mul_add(second, first) / 144.0).to_bits(),
        0x3c0e_38e6
    );

    let mut order_witness = [0x3f80_0000; 144];
    order_witness[0] = 0x4580_0000;
    assert_eq!(mean(&order_witness), Ok(0x47e3_8e39));
    order_witness.reverse();
    assert_eq!(mean(&order_witness), Ok(0x47e3_8eb9));
}

#[test]
fn validates_extent_and_reports_the_first_invalid_operation() {
    for bytes in [0, 511, 513, 572, 575, 577, 1024] {
        assert_eq!(
            ordered_square_mean_f32_le(&vec![0; bytes]),
            Err(OrderedSquareMeanError::UnsupportedExtent { bytes })
        );
    }
    for word in [0x7f80_0000, 0xff80_0000, 0x7f80_0001, 0xffc0_3849] {
        let mut row = [0; 128];
        row[31] = word;
        row[32] = 0x7f7f_ffff;
        assert_eq!(
            mean(&row),
            Err(OrderedSquareMeanError::NonFinite { index: 31, word })
        );
    }
    let mut row = [0; 144];
    row[7] = 0x5f80_0000; // The square of 2^64 exceeds F32.
    row[8] = 0x7f80_0000;
    assert_eq!(
        mean(&row),
        Err(OrderedSquareMeanError::Overflow {
            index: 7,
            operation: SquareMeanOperation::Square,
        })
    );
    row[7..12].fill(0x5f00_0000); // Four exact 2^126 terms overflow the sum.
    assert_eq!(
        mean(&row),
        Err(OrderedSquareMeanError::Overflow {
            index: 10,
            operation: SquareMeanOperation::Sum,
        })
    );
}

#[test]
fn accepts_misaligned_little_endian_input_without_modifying_it() {
    let bytes = packet(&[0xc000_0000; 144]);
    let mut padded = vec![0xba];
    padded.extend(&bytes);
    padded.push(0x17);
    assert_eq!(
        ordered_square_mean_f32_le(&padded[1..577]),
        Ok(0x4080_0000u32.to_le_bytes())
    );
    assert_eq!(padded[0], 0xba);
    assert_eq!(&padded[1..577], bytes.as_slice());
    assert_eq!(padded[577], 0x17);
}

#[test]
fn typed_errors_offer_actionable_diagnostics() {
    assert_eq!(
        OrderedSquareMeanError::UnsupportedExtent { bytes: 7 }.to_string(),
        "ordered square mean needs 512 or 576 bytes, got 7"
    );
    assert_eq!(
        OrderedSquareMeanError::NonFinite {
            index: 4,
            word: 0x7f80_0001,
        }
        .to_string(),
        "non-finite F32 word 0x7f800001 at index 4"
    );
    assert_eq!(
        OrderedSquareMeanError::Overflow {
            index: 4,
            operation: SquareMeanOperation::Square,
        }
        .to_string(),
        "ordered square mean Square overflow at index 4"
    );
}

fn native_reference(words: &[u32]) -> Result<u32, OrderedSquareMeanError> {
    let mut total = 0.0f32;
    for (index, &word) in words.iter().enumerate() {
        let value = f32::from_bits(word);
        if !value.is_finite() {
            return Err(OrderedSquareMeanError::NonFinite { index, word });
        }
        let squared = std::hint::black_box(value * value);
        if !squared.is_finite() {
            return Err(OrderedSquareMeanError::Overflow {
                index,
                operation: SquareMeanOperation::Square,
            });
        }
        total += squared;
        if !total.is_finite() {
            return Err(OrderedSquareMeanError::Overflow {
                index,
                operation: SquareMeanOperation::Sum,
            });
        }
    }
    Ok((total / words.len() as f32).to_bits())
}

#[test]
fn deterministic_generated_words_match_separately_rounded_native_reference() {
    let mut seed = 0x8243_1129u32;
    for count in [128, 144] {
        for round in 0..512 {
            let mut row = Vec::with_capacity(count);
            for index in 0..count {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let exponent = match round % 5 {
                    0 => 41 + seed % 22,
                    1 => 50 + seed % 141,
                    2 => 105 + seed % 38,
                    3 => 225 - (index as u32 % 65),
                    _ => (seed >> 17) & 0xff,
                };
                row.push((seed & 0x807f_ffff) | (exponent << 23));
            }
            assert_eq!(
                mean(&row),
                native_reference(&row),
                "{count} words, case {round}"
            );
        }
    }
}
