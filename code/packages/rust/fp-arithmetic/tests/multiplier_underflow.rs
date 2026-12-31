use fp_arithmetic::{
    bits_msb_to_int, fp_mul, int_to_bits_msb, FloatBits, FloatFormat, PipelinedFPMultiplier, BF16,
    FP16, FP32,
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

fn pack(value: &FloatBits) -> u32 {
    let format = value.fmt;
    (u32::from(value.sign) << (format.total_bits - 1))
        | ((bits_msb_to_int(&value.exponent) as u32) << format.mantissa_bits)
        | bits_msb_to_int(&value.mantissa) as u32
}

fn assert_multipliers(format: FloatFormat, first: u32, second: u32, expected: u32) {
    for (a, b) in [(first, second), (second, first)] {
        let first = unpack(a, format);
        let second = unpack(b, format);
        let name = format.name;
        assert_eq!(
            pack(&fp_mul(&first, &second)),
            expected,
            "direct {name} {a:08x} × {b:08x}",
        );
        let mut pipeline = PipelinedFPMultiplier::new(format);
        pipeline.submit(first, second);
        for _ in 0..4 {
            pipeline.tick();
        }
        assert_eq!(pipeline.results.len(), 1);
        assert_eq!(
            pack(&pipeline.results[0]),
            expected,
            "pipeline {name} {a:08x} × {b:08x}",
        );
    }
}

#[test]
fn fp32_double_rounding_witnesses() {
    assert_multipliers(FP32, 0x3f000000, 0x007fffff, 0x00400000);
    assert_multipliers(FP32, 0x3f000001, 0x00000001, 0x00000001);
    assert_multipliers(FP32, 0x3f7fffff, 0x00800000, 0x00800000);
    assert_multipliers(FP32, 0xbf7fffff, 0x00800000, 0x80800000);
}

#[test]
fn subnormal_ties_at_zero_inside_the_range_and_at_smallest_normal() {
    for format in [FP32, FP16, BF16] {
        let sign = 1 << (format.total_bits - 1);
        let smallest_normal = 1 << format.mantissa_bits;
        let half = ((format.bias - 1) as u32) << format.mantissa_bits;
        let one = (format.bias as u32) << format.mantissa_bits;

        assert_multipliers(format, half - 1, 1, 0);
        assert_multipliers(format, half, 1, 0);
        assert_multipliers(format, half | sign, 1, sign);
        assert_multipliers(format, half + 1, 1, 1);
        assert_multipliers(format, (half + 1) | sign, 1, sign | 1);
        assert_multipliers(format, half, smallest_normal + 1, smallest_normal >> 1);
        assert_multipliers(
            format,
            half,
            smallest_normal + 3,
            (smallest_normal >> 1) + 2,
        );
        assert_multipliers(format, one - 1, smallest_normal, smallest_normal);
        assert_multipliers(format, 1, 1, 0);
        assert_multipliers(format, 1, sign | 1, sign);
    }
}

#[test]
fn generated_fp32_products_around_underflow_match_native() {
    let mut state = 24410u32;
    for first_exp in 0..=140i32 {
        for raw_result_exp in -27..=3 {
            let second_exp = raw_result_exp + FP32.bias - first_exp.max(1);
            if !(1..=254).contains(&second_exp) {
                continue;
            }
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            let a = (state & 0x807fffff) | ((first_exp as u32) << 23);
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            let b = (state & 0x807fffff) | ((second_exp as u32) << 23);
            let expected = (black_box(f32::from_bits(a)) * black_box(f32::from_bits(b))).to_bits();
            assert_multipliers(FP32, a, b, expected);
        }
    }
}
