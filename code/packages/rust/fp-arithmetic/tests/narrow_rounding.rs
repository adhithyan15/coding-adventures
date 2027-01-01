use fp_arithmetic::{float_to_bits, fp_convert, FloatBits, FloatFormat, BF16, FP16, FP32};

const SIGN: u16 = 0x8000;

fn infinity_word(format: FloatFormat) -> u16 {
    ((1 << format.exponent_bits) - 1) << format.mantissa_bits
}

fn power_of_two(exponent: i32) -> f64 {
    f64::from_bits(((1023 + exponent) as u64) << 52)
}

fn lattice_value(word: u16, format: FloatFormat) -> f64 {
    let leading = 1 << format.mantissa_bits;
    let suffix = word & (leading - 1);
    let stored_exponent = i32::from(word >> format.mantissa_bits);
    let fraction_width = format.mantissa_bits as i32;
    if stored_exponent == 0 {
        f64::from(suffix) * power_of_two(1 - format.bias - fraction_width)
    } else {
        f64::from(leading + suffix) * power_of_two(stored_exponent - format.bias - fraction_width)
    }
}

fn midpoint(lower: u16, format: FloatFormat) -> f64 {
    // At the overflow boundary, treat the infinity word as the virtual
    // next finite lattice point in an unbounded exponent range.
    (lattice_value(lower, format) + lattice_value(lower + 1, format)) * 0.5
}

fn assert_word(encoded: FloatBits, format: FloatFormat, input: f64, expected: u16) {
    let input_bits = input.to_bits();
    assert_eq!(encoded.fmt, format);
    assert_eq!(encoded.exponent.len(), format.exponent_bits as usize);
    assert_eq!(encoded.mantissa.len(), format.mantissa_bits as usize);
    assert!(encoded.sign <= 1);
    let word = encoded.exponent.into_iter().chain(encoded.mantissa).fold(
        u16::from(encoded.sign),
        |prefix, bit| {
            assert!(bit <= 1);
            (prefix << 1) | u16::from(bit)
        },
    );
    assert_eq!(
        word, expected,
        "{} input {input_bits:016x} ({input:e}): got {word:04x}, expected {expected:04x}",
        format.name
    );
}

fn signed_inputs(magnitude: f64, expected: u16) -> [(f64, u16); 2] {
    [(magnitude, expected), (-magnitude, expected | SIGN)]
}

fn check_nearest_even_boundary(lower: u16, format: FloatFormat) {
    let center = midpoint(lower, format);
    let center_bits = center.to_bits();
    let even = lower + (lower & 1);
    for (magnitude, expected) in [
        (f64::from_bits(center_bits - 1), lower),
        (center, even),
        (f64::from_bits(center_bits + 1), lower + 1),
    ] {
        for (input, expected) in signed_inputs(magnitude, expected) {
            assert_word(float_to_bits(input, format), format, input, expected);
        }
    }
}

#[test]
fn rounds_normal_binary64_midpoints_without_a_binary32_intermediate() {
    for (format, one) in [(FP16, 0x3c00), (BF16, 0x3f80)] {
        check_nearest_even_boundary(one, format);
        check_nearest_even_boundary(one + 1, format);
    }
}

#[test]
fn fp16_rounds_every_adjacent_magnitude_boundary() {
    // Bounded rounding-model witness: the scaled significand is three
    // quarters of the minimum subnormal. Truncation returns zero.
    let input = f64::from_bits(0x3e68_0000_0000_0000);
    for (value, expected) in signed_inputs(input, 1) {
        assert_word(float_to_bits(value, FP16), FP16, value, expected);
    }
    for lower in 0..infinity_word(FP16) {
        check_nearest_even_boundary(lower, FP16);
    }
}

#[test]
fn bf16_rounds_every_adjacent_magnitude_boundary() {
    for lower in 0..infinity_word(BF16) {
        check_nearest_even_boundary(lower, BF16);
    }
}

#[test]
fn every_finite_narrow_word_round_trips_through_its_exact_magnitude() {
    for format in [FP16, BF16] {
        for word in 0..infinity_word(format) {
            for (input, expected) in signed_inputs(lattice_value(word, format), word) {
                assert_word(float_to_bits(input, format), format, input, expected);
            }
        }
    }
}

#[test]
fn extremes_keep_the_sign_and_nan_is_canonical() {
    for (format, quiet_nan) in [(FP16, 0x7e00), (BF16, 0x7fc0)] {
        for (magnitude, expected) in [
            (0.0, 0),
            (f64::from_bits(1), 0),
            (f64::MIN_POSITIVE, 0),
            (f64::MAX, infinity_word(format)),
            (f64::INFINITY, infinity_word(format)),
        ] {
            for (input, expected) in signed_inputs(magnitude, expected) {
                assert_word(float_to_bits(input, format), format, input, expected);
            }
        }
        for payload in [0x7ff0_0000_0000_0001, 0xfff8_0000_0000_0042] {
            let input = f64::from_bits(payload);
            assert_word(float_to_bits(input, format), format, input, quiet_nan);
        }
    }
}

#[test]
fn converts_actual_binary32_inputs_around_narrow_midpoints() {
    for (format, one) in [(FP16, 0x3c00), (BF16, 0x3f80)] {
        let largest_subnormal = (1 << format.mantissa_bits) - 1;
        for lower in [0, 1, largest_subnormal, one, infinity_word(format) - 1] {
            let center = midpoint(lower, format);
            let input32 = center as f32;
            assert_eq!(f64::from(input32), center);
            let bits = input32.to_bits();
            for (word, expected) in [
                (bits - 1, lower),
                (bits, lower + (lower & 1)),
                (bits + 1, lower + 1),
            ] {
                let magnitude = f64::from(f32::from_bits(word));
                for (input, expected) in signed_inputs(magnitude, expected) {
                    let source = float_to_bits(input, FP32);
                    assert_word(fp_convert(&source, format), format, input, expected);
                }
            }
        }
    }
}
