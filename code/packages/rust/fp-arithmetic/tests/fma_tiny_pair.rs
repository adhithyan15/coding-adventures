use fp_arithmetic::{
    bits_msb_to_int, fp_fma, int_to_bits_msb, FloatBits, FloatFormat, PipelinedFMA, BF16, FP16,
    FP32,
};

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

fn assert_paths(format: FloatFormat, first: u32, second: u32, c: u32, expected: u32) {
    for (a, b) in [(first, second), (second, first)] {
        let [av, bv, cv] = [a, b, c].map(|value| unpack(value, format));
        let name = format.name;
        assert_eq!(
            pack(&fp_fma(&av, &bv, &cv)),
            expected,
            "direct {name} {a:08x} × {b:08x} + {c:08x}",
        );
        let mut pipeline = PipelinedFMA::new(format);
        pipeline.submit(av, bv, cv);
        for _ in 0..6 {
            pipeline.tick();
        }
        assert_eq!(pipeline.results.len(), 1);
        assert_eq!(
            pack(&pipeline.results[0]),
            expected,
            "pipeline {name} {a:08x} × {b:08x} + {c:08x}",
        );
    }
}

#[test]
fn a_tiny_product_preserves_all_addend_categories() {
    for format in [FP32, FP16, BF16] {
        let implicit_bit = 1 << format.mantissa_bits;
        let sign = 1 << (format.total_bits - 1);
        let one = (format.bias as u32) << format.mantissa_bits;
        let infinity = ((1 << format.exponent_bits) - 1) << format.mantissa_bits;
        let largest_subnormal = implicit_bit - 1;
        for c in [
            1,
            implicit_bit,
            one,
            one | 1,
            one | sign | 1,
            infinity - 1,
            infinity,
            sign | infinity,
        ] {
            assert_paths(format, 1, 1, c, c);
            assert_paths(format, largest_subnormal, sign | largest_subnormal, c, c);
        }
    }
}

#[test]
fn nonzero_tiny_products_keep_their_sign_with_either_zero_addend() {
    for format in [FP32, FP16, BF16] {
        let sign = 1 << (format.total_bits - 1);
        for a_sign in [0, sign] {
            for b_sign in [0, sign] {
                for c_sign in [0, sign] {
                    let product_sign = a_sign ^ b_sign;
                    assert_paths(format, a_sign | 1, b_sign | 1, c_sign, product_sign);
                    // The special case for an exact zero product still depends
                    // on both the product and addend signs.
                    assert_paths(format, a_sign, b_sign | 1, c_sign, product_sign & c_sign);
                }
            }
        }
    }
}

#[test]
fn short_and_full_width_subnormal_products_keep_sampled_nonzero_addends() {
    let mut seed = 24410u32;
    for format in [FP32, FP16, BF16] {
        let fraction_mask = (1 << format.mantissa_bits) - 1;
        let sign = 1 << (format.total_bits - 1);
        let infinity = ((1 << format.exponent_bits) - 1) << format.mantissa_bits;
        for n in 0..768 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let a = 1 + seed % fraction_mask;
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let b = 1 + seed % fraction_mask;
            let (a, b) = if n % 2 == 0 {
                (1 + a % 7, 1 + b % 7)
            } else {
                (a, b)
            };
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let c = (1 + seed % (infinity - 1)) | if n % 3 == 0 { sign } else { 0 };
            assert_paths(format, a, sign | b, c, c);
        }
    }
}

#[test]
fn nearby_normal_multiplicands_keep_fused_cancellation() {
    assert_paths(FP32, 0x3f800001, 0x3f7ffffe, 0xbf800000, 0xa8800000);
    assert_paths(FP32, 0x3f800001, 0x3f800001, 0xbf800002, 0x28800000);
    assert_paths(FP32, 0x7f7fffff, 0x40000000, 0xff7fffff, 0x7f7fffff);
}

#[test]
fn zero_addend_rounds_the_full_tiny_product_to_even() {
    for format in [FP32, FP16, BF16] {
        let sign = 1 << (format.total_bits - 1);
        let least_normal = 1 << format.mantissa_bits;
        let half = (format.bias as u32 - 1) << format.mantissa_bits;
        let before_one = ((format.bias as u32) << format.mantissa_bits) - 1;
        let cases = [
            (half - 1, 1, 0),
            (half, 1, 0),
            (half + 1, 1, 1),
            (half, 3, 2),
            (half, 5, 2),
            (half, least_normal - 1, least_normal / 2),
            (before_one, least_normal, least_normal),
        ];
        for (left, right, magnitude) in cases {
            for addend in [0, sign] {
                assert_paths(format, left, right, addend, magnitude);
                assert_paths(format, left | sign, right, addend, magnitude | sign);
                assert_paths(format, left | sign, right | sign, addend, magnitude);
            }
        }
        assert_paths(format, half, sign, 0, 0);
        assert_paths(format, half, sign, sign, sign);
    }
}

#[test]
fn custom_format_keeps_its_existing_zero_addend_path() {
    let custom = FloatFormat {
        name: "test-e2m1-bias0",
        total_bits: 4,
        exponent_bits: 2,
        mantissa_bits: 1,
        bias: 0,
    };
    assert_paths(custom, 1, 1, 0, 0);
}
