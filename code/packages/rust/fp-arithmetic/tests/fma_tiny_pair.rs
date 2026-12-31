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

#[test]
fn nonzero_addends_keep_the_fractional_product_until_the_quantum_round() {
    for format in [FP32, FP16, BF16] {
        let half = ((format.bias - 1) as u32) << format.mantissa_bits;
        let sign = 1 << (format.total_bits - 1);
        let min_normal = 1 << format.mantissa_bits;
        assert_paths(format, half - 1, 1, 1, 1);
        assert_paths(format, half, 1, 1, 2);
        assert_paths(format, half + 1, 1, 1, 2);
        assert_paths(format, half, 1, 2, 2);
        assert_paths(format, half | sign, 1, min_normal, min_normal);
        assert_paths(format, half, 1, min_normal | sign, min_normal | sign);
        assert_paths(format, half, 1, min_normal - 1, min_normal);
        assert_paths(format, half | sign, 1, 1 | sign, 2 | sign);
    }
}

#[test]
fn tiny_high_cancellation_keeps_exact_alignment_and_the_result_sign() {
    assert_paths(FP32, 0xa0c2_ff71, 0x2233_43f9, 0x0388_8c65, 0x9e);
    assert_paths(FP16, 0xa01f, 0x2a7f, 0x0eb3, 0x0007);
    assert_paths(BF16, 0xa07a, 0x2187, 0x0284, 0x0003);
    // The old alignment produced exact-looking zero while the true residual
    // was negative and had magnitude less than half a subnormal quantum.
    assert_paths(FP16, 0xa9d2, 0x002c, 0x0002, 0x8000);
    for format in [FP32, FP16, BF16] {
        let one = (format.bias as u32) << format.mantissa_bits;
        let sign = 1 << (format.total_bits - 1);
        assert_paths(format, one, one, one | sign, 0);
    }
}

#[test]
fn nonzero_tiny_route_preserves_noncanonical_formats_and_pipeline_cadence() {
    let custom = FloatFormat {
        name: "custom",
        ..FP32
    };
    assert_paths(custom, 0x3f00_0001, 1, 1, 1);
    for format in [FP32, FP16, BF16] {
        let half = ((format.bias - 1) as u32) << format.mantissa_bits;
        let one = (format.bias as u32) << format.mantissa_bits;
        let infinity = ((1 << format.exponent_bits) - 1) << format.mantissa_bits;
        let largest_subnormal = (1 << format.mantissa_bits) - 1;
        let sequence = [
            [half + 1, 1, 1],
            [one, one, one],
            [infinity, 0, one],
            [half, 1, largest_subnormal],
        ];
        let mut pipeline = PipelinedFMA::new(format);
        let mut direct = Vec::new();
        for tick in 1u32..=9 {
            if let Some(words) = sequence.get((tick - 1) as usize) {
                let [a, b, c] = words.map(|word| unpack(word, format));
                direct.push(fp_fma(&a, &b, &c));
                pipeline.submit(a, b, c);
            }
            pipeline.tick();
            assert_eq!(pipeline.results, direct[..tick.saturating_sub(5) as usize]);
        }
    }
}

#[test]
fn twice_smallest_normal_requires_close_cancellation_to_enter_the_tiny_path() {
    for format in [FP32, FP16, BF16] {
        let two = ((format.bias + 1) as u32) << format.mantissa_bits;
        let sign = 1 << (format.total_bits - 1);
        let min_normal = 1 << format.mantissa_bits;
        // Highest bits differ by one. At the exact normal boundary the old
        // path is retained, while the adjacent subtractand leaves one quantum.
        assert_paths(format, two, min_normal, min_normal | sign, min_normal);
        assert_paths(format, two, min_normal, (2 * min_normal - 1) | sign, 1);
        // Highest bits differ by two. Even the greatest such subtractand
        // leaves a normal result and cannot take the tiny path.
        assert_paths(
            format,
            two,
            min_normal,
            (min_normal - 1) | sign,
            min_normal + 1,
        );
    }
}
