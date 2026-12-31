use fp_arithmetic::{
    bits_msb_to_int, fp_add, int_to_bits_msb, FloatBits, FloatFormat, PipelinedFPAdder, BF16, FP16,
    FP32,
};
use std::hint::black_box;

fn unpack(word: u32, format: FloatFormat) -> FloatBits {
    let exponent_mask = (1 << format.exponent_bits) - 1;
    let fraction_mask = (1 << format.mantissa_bits) - 1;
    FloatBits {
        sign: (word >> (format.total_bits - 1)) as u8,
        exponent: int_to_bits_msb(
            u64::from((word >> format.mantissa_bits) & exponent_mask),
            format.exponent_bits,
        ),
        mantissa: int_to_bits_msb(u64::from(word & fraction_mask), format.mantissa_bits),
        fmt: format,
    }
}

fn pack(bits: &FloatBits) -> u32 {
    (u32::from(bits.sign) << (bits.fmt.total_bits - 1))
        | ((bits_msb_to_int(&bits.exponent) as u32) << bits.fmt.mantissa_bits)
        | bits_msb_to_int(&bits.mantissa) as u32
}

fn assert_adders(format: FloatFormat, first: u32, second: u32, expected: u32) {
    for (a, b) in [(first, second), (second, first)] {
        let first = unpack(a, format);
        let second = unpack(b, format);
        let name = format.name;
        assert_eq!(
            pack(&fp_add(&first, &second)),
            expected,
            "direct {name} {a:08x} + {b:08x}",
        );

        let mut pipeline = PipelinedFPAdder::new(format);
        pipeline.submit(first, second);
        for _ in 0..5 {
            pipeline.tick();
        }
        assert_eq!(pipeline.results.len(), 1);
        assert_eq!(
            pack(&pipeline.results[0]),
            expected,
            "pipeline {name} {a:08x} + {b:08x}",
        );
    }
}

#[test]
fn fp32_large_shift_cannot_wrap_or_panic() {
    assert_adders(FP32, 0x2b9d9ee4, 0xf10efc9f, 0xf10efc9f);
    assert_adders(FP32, 0x00000001, 0x7f7fffff, 0x7f7fffff);
    assert_adders(FP32, 0x00000000, 0x80000000, 0x00000000);
    assert_adders(FP32, 0x80000000, 0x80000000, 0x80000000);
}

#[test]
fn fp32_generated_exponent_gaps_match_native_addition() {
    // Start before the 27-bit alignment cutover and end at the widest
    // effective exponent gap. Include all four sign pairs and both orders.
    let mut state = 0x139f_add1_u32;
    for gap in 24..=253 {
        for signs in [
            (0, 0),
            (0, 0x80000000),
            (0x80000000, 0),
            (0x80000000, 0x80000000),
        ] {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            let small_exp = 1 + state % (254 - gap);
            let small = signs.0 | (small_exp << 23) | (state & 0x7fffff);
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            let large = signs.1 | ((small_exp + gap) << 23) | (state & 0x7fffff);
            let expected =
                (black_box(f32::from_bits(small)) + black_box(f32::from_bits(large))).to_bits();
            assert_adders(FP32, small, large, expected);
        }
    }
}

#[test]
fn bf16_wide_alignment_and_fp16_rounding_boundaries() {
    // BF16: +/-2^-64 beside 1, exactly at the former overflowing host shift.
    assert_adders(BF16, 0x1f80, 0x3f80, 0x3f80);
    assert_adders(BF16, 0x9f80, 0x3f80, 0x3f80);
    assert_adders(BF16, 0x8001, 0x7f7f, 0x7f7f);

    // FP16: ties at even/odd 1.x mantissas, and an exponent gap above 14 bits.
    assert_adders(FP16, 0x1000, 0x3c00, 0x3c00);
    assert_adders(FP16, 0x1000, 0x3c01, 0x3c02);
    assert_adders(FP16, 0x0001, 0x7bff, 0x7bff);
}

#[test]
fn fp32_gradual_underflow_and_normal_transition() {
    assert_adders(FP32, 0x80000001, 0x00800000, 0x007fffff);
    assert_adders(FP32, 0x807fffff, 0x00800000, 0x00000001);
    assert_adders(FP32, 0x007fffff, 0x80800000, 0x80000001);
    assert_adders(FP32, 0x00000001, 0x00000001, 0x00000002);
    assert_adders(FP32, 0x80000001, 0x80000001, 0x80000002);
    assert_adders(FP32, 0x007fffff, 0x00000001, 0x00800000);
    assert_adders(FP32, 0x807fffff, 0x80000001, 0x80800000);
    assert_adders(FP32, 0x80000001, 0x00000001, 0x00000000);
}

#[test]
fn every_reduced_format_subnormal_magnitude_is_preserved() {
    for format in [FP16, BF16] {
        let normal = 1 << format.mantissa_bits;
        let sign = 1 << (format.total_bits - 1);
        for units in 1..normal {
            // Effective exponent 1 on both sides: the raw magnitudes are
            // integer multiples of the same least-subnormal quantum.
            assert_adders(format, normal, sign | (normal - units), units);
            assert_adders(format, sign | normal, normal - units, sign | units);
            assert_adders(format, 1, units - 1, units);

            // First value at effective exponent 2; the other uses exponent 1.
            // The second operand is still in one-quantum units, and its
            // distance to the first value is exactly the expected result.
            let next_exponent = 2 * normal;
            assert_adders(format, next_exponent, sign | (next_exponent - units), units);
        }
        assert_adders(format, normal - 1, 1, normal);
        assert_adders(format, sign | (normal - 1), sign | 1, sign | normal);
    }
}

#[test]
fn cancellation_into_subnormals_from_each_reachable_binade() {
    for format in [FP32, FP16, BF16] {
        let sign = 1 << (format.total_bits - 1);
        for exponent in 2..=format.mantissa_bits + 2 {
            let low_edge = exponent << format.mantissa_bits;

            // The distance from the preceding float is half the quantum
            // above the exponent boundary. The final case is smallest normal.
            let below_units = 1 << (exponent - 2);
            assert_adders(format, low_edge, sign | (low_edge - 1), below_units);
            assert_adders(format, sign | low_edge, low_edge - 1, sign | below_units);

            // Inside the binade the adjacent spacing is twice as large.
            // The upper-end result is still in the preceding effective binade
            // of the *result*, below the raw field-2 encoding.
            let above_units = 2 * below_units;
            assert_adders(format, low_edge + 1, sign | low_edge, above_units);
        }
    }
}
