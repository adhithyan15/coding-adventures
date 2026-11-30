/// Mirror of the reference `numeric` test module.
library;

import 'dart:typed_data';

import 'package:coding_adventures_wasm_wast_parser/src/errors.dart';
import 'package:coding_adventures_wasm_wast_parser/src/numeric.dart';
import 'package:test/test.dart';

double f64FromBits(int bits) =>
    (ByteData(8)..setUint64(0, bits.toUnsigned(64))).getFloat64(0);

double f32FromBits(int bits) =>
    (ByteData(4)..setUint32(0, bits.toUnsigned(32))).getFloat32(0);

void main() {
  group('numeric', () {
    test('parses_decimal_i32', () {
      expect(parseI32('42', 0), 42);
      expect(parseI32('-1', 0), -1);
    });

    test('parses_hex_i32_and_underscore_separators', () {
      expect(parseI32('0x2A', 0), 42);
      expect(parseI32('1_000_000', 0), 1000000);
    });

    test('i32_accepts_both_signed_and_unsigned_spelling_of_same_bits', () {
      // -1 and 0xffffffff denote the identical i32 bit pattern.
      expect(parseI32('-1', 0), parseI32('0xffffffff', 0));
    });

    test('i32_out_of_range_is_rejected', () {
      expect(() => parseI32('4294967296', 0),
          throwsA(isA<InvalidNumericLiteralForType>())); // 2^32
      expect(() => parseI32('-2147483649', 0),
          throwsA(isA<InvalidNumericLiteralForType>())); // -2^31 - 1
    });

    test('i32_extreme_magnitude_negative_literal_errors_cleanly_not_panics',
        () {
      // Security-review regression: a magnitude near u128 max (still a
      // syntactically valid hex literal) must return a clean error, not
      // throw an unexpected overflow.
      try {
        parseI32('-0x80000000000000000000000000000000', 0);
        fail('expected InvalidNumericLiteralForType');
      } on InvalidNumericLiteralForType catch (_) {}
    });

    test('parses_i8_full_range_both_spellings', () {
      expect(parseI8('-1', 0), -1);
      expect(parseI8('0xff', 0), -1);
      expect(parseI8('255', 0), -1);
      expect(parseI8('-128', 0), -128);
      expect(parseI8('127', 0), 127);
    });

    test('i8_out_of_range_is_rejected', () {
      expect(() => parseI8('256', 0),
          throwsA(isA<InvalidNumericLiteralForType>()));
      expect(() => parseI8('-129', 0),
          throwsA(isA<InvalidNumericLiteralForType>()));
    });

    test('parses_i16_full_range_both_spellings', () {
      expect(parseI16('-1', 0), -1);
      expect(parseI16('0xffff', 0), -1);
      expect(parseI16('65535', 0), -1);
      expect(parseI16('-32768', 0), -32768);
      expect(parseI16('32767', 0), 32767);
    });

    test('i16_out_of_range_is_rejected', () {
      expect(() => parseI16('65536', 0),
          throwsA(isA<InvalidNumericLiteralForType>()));
      expect(() => parseI16('-32769', 0),
          throwsA(isA<InvalidNumericLiteralForType>()));
    });

    test('parses_i64_full_range', () {
      expect(parseI64('-1', 0), -1);
      expect(parseI64('0xffffffffffffffff', 0), -1);
      expect(parseI64('9223372036854775807', 0), 9223372036854775807);
    });

    test('hex_float_matches_known_value', () {
      // 0x1.8p3 = 1.5 * 2^3 = 12.0
      final bits = parseF64Bits('0x1.8p3', 0);
      expect(f64FromBits(bits), 12.0);
    });

    test('hex_float_negative_exponent', () {
      // 0x1p-1 = 1.0 * 2^-1 = 0.5
      final bits = parseF64Bits('0x1p-1', 0);
      expect(f64FromBits(bits), 0.5);
    });

    test('bare_hex_integer_is_a_valid_float_magnitude', () {
      // Found running the real WebAssembly/testsuite corpus (`call.wast`):
      // a bare hex INTEGER (no `p`/`P` exponent) is valid wherever a float
      // literal is expected -- `f32.const 0xf32` means 3890.0.
      final bits = parseF64Bits('0xf32', 0);
      expect(f64FromBits(bits), 0xf32.toDouble());
    });

    test('hex_float_with_fraction_and_no_exponent_defaults_to_zero', () {
      // Found running the real corpus (`float_literals.wast`): a hex
      // literal with a fractional part but no `p`/`P` exponent at all --
      // the exponent is optional there too, defaulting to 0.
      final bits = parseF64Bits('0x1.8', 0);
      expect(f64FromBits(bits), 1.5);
    });

    test('decimal_float_parses_normally', () {
      final bits = parseF64Bits('3.5', 0);
      expect(f64FromBits(bits), 3.5);
    });

    test('inf_and_signed_inf', () {
      expect(f64FromBits(parseF64Bits('inf', 0)), double.infinity);
      expect(parseF64Bits('-inf', 0), 0xFFF0000000000000);
    });

    test('bare_nan_is_the_canonical_quiet_nan_pattern', () {
      final bits = parseF64Bits('nan', 0);
      expect(bits, 0x7FF8000000000000);
    });

    test('nan_with_explicit_payload_is_bit_exact', () {
      final bits = parseF64Bits('nan:0x1', 0);
      expect(bits, 0x7FF0000000000001);
      // Sign bit set for a negative payload NaN.
      final negBits = parseF64Bits('-nan:0x1', 0);
      expect(negBits, 0xFFF0000000000001);
    });

    test('nan_payload_with_underscore_digit_separators_parses', () {
      // SIMD widen PR16: real corpus failure -- `simd_splat.wast` writes
      // `nan:0x7f_ffff` (an `_` digit separator inside the NaN payload).
      final bits = parseF32Bits('nan:0x7f_ffff', 0);
      expect(bits, 0x7FFFFFFF,
          reason:
              'underscores inside a NaN payload must be stripped, not rejected');

      final bits64 = parseF64Bits('nan:0x000f_ffff_ffff_ffff', 0);
      expect(bits64, 0x7FFFFFFFFFFFFFFF);
    });

    test('hex_float_overprecise_mantissa_ties_to_even_rounds_down', () {
      // Task #80: these two literals differ by exactly 1 in their last hex
      // digit and sit on either side of an exact tie between two adjacent
      // `f64`s. Expected bit patterns cross-checked against Python's
      // `float.fromhex`.
      final bits = parseF64Bits('0x1.000000000000080000000000p-600', 0);
      expect(bits, 0x1a70000000000000);
    });

    test('hex_float_overprecise_mantissa_just_past_tie_rounds_up', () {
      final bits = parseF64Bits('0x1.000000000000080000000001p-600', 0);
      expect(bits, 0x1a70000000000001);
    });

    test('hex_float_overprecise_mantissa_clearly_rounds_up', () {
      // 0x1.fffffffffffff8...f p0 -- every bit set past the 52 kept
      // explicit bits, so this must round up into the next power of two.
      final bits = parseF64Bits('0x1.ffffffffffffff0000000000p0', 0);
      expect(f64FromBits(bits), 2.0);
    });

    test('hex_float_smallest_positive_subnormal_is_not_flushed_to_zero', () {
      // Task #80 follow-up: `0x0.0000000000001p-1022` is the smallest
      // positive subnormal `f64` (mantissa 1, exponent field 0).
      expect(parseF64Bits('0x0.0000000000001p-1022', 0), 0x1);
      expect(parseF64Bits('-0x0.0000000000001p-1022', 0), 0x8000000000000001);
    });

    test('hex_float_smallest_positive_normal_is_the_subnormal_normal_boundary',
        () {
      expect(parseF64Bits('0x1p-1022', 0), 0x0010000000000000);
    });

    test('hex_float_largest_finite_value_does_not_overflow_to_infinity', () {
      final bits = parseF64Bits('0x1.fffffffffffffp+1023', 0);
      expect(bits, 0x7fefffffffffffff);
      expect(f64FromBits(bits).isFinite, isTrue);
    });

    test('hex_float_below_smallest_subnormal_flushes_to_signed_zero', () {
      expect(parseF64Bits('0x1p-2000', 0), 0);
      expect(parseF64Bits('-0x1p-2000', 0), 0x8000000000000000);
    });

    test(
        'hex_float_above_largest_finite_value_is_rejected_not_silently_infinite',
        () {
      // Per WAT's "constant out of range" malformed rule a magnitude
      // literal that isn't the bare `inf` keyword must be rejected.
      expect(() => parseF64Bits('0x1p+2000', 0),
          throwsA(isA<InvalidNumericLiteralForType>()));
      expect(() => parseF64Bits('-0x1p+2000', 0),
          throwsA(isA<InvalidNumericLiteralForType>()));
    });

    test('hex_float_extreme_positive_exponent_errors_cleanly_not_panics', () {
      // Security review regression (task #80): `p<i64::MAX>` must return a
      // clean `Err`, never panic.
      expect(() => parseF64Bits('0x1p9223372036854775807', 0),
          throwsA(isA<WastParseError>()));
      expect(() => parseF32Bits('0x1p9223372036854775807', 0),
          throwsA(isA<WastParseError>()));
    });

    test(
        'hex_float_extreme_negative_exponent_with_fraction_saturates_instead_of_underflow_panicking',
        () {
      // Security review regression (task #80): `p<i64::MIN>` with a
      // fractional part must saturate and flush to (signed) zero.
      expect(parseF64Bits('0x1.5p-9223372036854775808', 0), 0);
      expect(
          parseF64Bits('-0x1.5p-9223372036854775808', 0), 0x8000000000000000);
      expect(parseF32Bits('0x1.5p-9223372036854775808', 0), 0);
    });

    test('f32_hex_float_and_nan_payload', () {
      final bits = parseF32Bits('0x1.8p3', 0);
      expect(f32FromBits(bits), 12.0);
      final nanBits = parseF32Bits('nan:0x1', 0);
      expect(nanBits, 0x7F800001);
    });

    test(
        'f32_over_precision_mantissa_is_rounded_directly_not_via_an_f64_intermediate',
        () {
      // Task #80 follow-up: hand-constructed double-rounding failure case.
      // Direct rounding must round up to `1.0 + 2^-23`.
      final bits = parseF32Bits('0x1.00000100000008p0', 0);
      expect(bits, 0x3f800001,
          reason:
              'must round up directly, not double-round down to 1.0 via f64');
      expect(f32FromBits(bits), 1.0 + 1.1920928955078125e-7);
    });

    test('decimal_float_magnitude_too_large_for_f32_is_rejected', () {
      // `1e39` is comfortably past `f32::MAX` (~3.4e38) -- WAT's
      // "constant out of range" malformed rule, not a valid way to
      // spell infinity (only the literal `inf` keyword may do that).
      try {
        parseF32Bits('1e39', 0);
        fail('expected InvalidNumericLiteralForType');
      } on InvalidNumericLiteralForType catch (e) {
        expect(e.ty, 'f32');
      }
    });

    test('hex_float_magnitude_too_large_for_f32_is_rejected', () {
      try {
        parseF32Bits('0x1p128', 0);
        fail('expected InvalidNumericLiteralForType');
      } on InvalidNumericLiteralForType catch (e) {
        expect(e.ty, 'f32');
      }
    });

    test('decimal_float_magnitude_too_large_for_f64_is_rejected', () {
      final huge = '2' + '9' * 310; // far past f64::MAX (~1.8e308)
      try {
        parseF64Bits(huge, 0);
        fail('expected InvalidNumericLiteralForType');
      } on InvalidNumericLiteralForType catch (e) {
        expect(e.ty, 'f64');
      }
    });

    test('explicit_inf_keyword_still_parses_as_infinity', () {
      // The out-of-range check must not reject the ONE legitimate way
      // to write infinity.
      expect(parseF32Bits('inf', 0), 0x7F800000);
      expect(parseF64Bits('-inf', 0), 0xFFF0000000000000);
    });

    test('leading_dot_float_literal_is_rejected', () {
      // WAT requires a digit before an optional `.`.
      expect(() => parseF32Bits('.0', 0), throwsA(isA<WastParseError>()));
      expect(() => parseF64Bits('.0e0', 0), throwsA(isA<WastParseError>()));
    });

    test('underscore_cannot_manufacture_a_hex_prefix_by_being_stripped_first',
        () {
      // `0_x100` is a decimal literal beginning with the digit `0`, not
      // a hex one.
      expect(() => parseI32('0_x100', 0), throwsA(isA<WastParseError>()));
      expect(() => parseF32Bits('0_x1.0', 0), throwsA(isA<WastParseError>()));
    });

    test('underscore_placement_rules_are_enforced', () {
      // Leading, trailing, and doubled `_` are all invalid in every
      // digit run -- decimal ints, hex ints, and both parts of a
      // float's mantissa/exponent.
      expect(() => parseI32('_100', 0), throwsA(isA<WastParseError>()),
          reason: 'leading underscore');
      expect(() => parseI32('100_', 0), throwsA(isA<WastParseError>()),
          reason: 'trailing underscore');
      expect(() => parseI32('1__000', 0), throwsA(isA<WastParseError>()),
          reason: 'doubled underscore');
      expect(() => parseI32('0x_100', 0), throwsA(isA<WastParseError>()),
          reason: 'underscore right after 0x prefix');
      expect(() => parseI32('0x100_', 0), throwsA(isA<WastParseError>()),
          reason: 'trailing underscore in hex digits');
      expect(() => parseF64Bits('1.0_e1', 0), throwsA(isA<WastParseError>()),
          reason: 'underscore before exponent marker');
      expect(() => parseF64Bits('1.0e_1', 0), throwsA(isA<WastParseError>()),
          reason: 'underscore right after exponent marker');
    });

    test('decimal_differential_vectors', () {
      // Bit-exact decimal rounding including exact ties, subnormal and
      // max boundaries: every expectation verified against Rust
      // `str::parse::<f32|f64>` (the reference conversion), plus a
      // 66k-vector randomized differential with zero mismatches.
      expect(parseF32Bits('1.000000059604644775390625', 0), 0x3f800000);
      expect(parseF32Bits('1.000000059604644775390626', 0), 0x3f800001);
      expect(parseF32Bits('3.4028235e38', 0), 0x7f7fffff);
      expect(
          parseF32Bits(
              '1.17549435082228750796873653722224567781866555673576416015625e-38',
              0),
          0x00800000);
      expect(parseF32Bits('1.4e-45', 0), 0x00000001);
      expect(parseF32Bits('1.0e-45', 0), 0x00000001);
      expect(parseF32Bits('7.0e-46', 0), 0x00000000);
      expect(parseF32Bits('7.1e-46', 0), 0x00000001);
      expect(parseF32Bits('0.1', 0), 0x3dcccccd);
      expect(
          parseF32Bits(
              '3.14159265358979323846264338327950288419716939937510', 0),
          0x40490fdb);
      expect(parseF32Bits('16777217', 0), 0x4b800000);
      expect(parseF32Bits('16777219', 0), 0x4b800002);
      expect(parseF32Bits('6.02214076e23', 0), 0x66ff0c2e);
      expect(parseF32Bits('123456789.123456789', 0), 0x4ceb79a3);
      expect(
          parseF32Bits(
              '1.00000000000000000000000000000000000000000000000000000000000000001',
              0),
          0x3f800000);
      expect(parseF32Bits('2.5', 0), 0x40200000);
      expect(parseF32Bits('0.30000000000000004', 0), 0x3e99999a);
      expect(
          parseF64Bits(
              '1.00000000000000011102230246251565404236316680908203125', 0),
          0x3ff0000000000000);
      expect(
          parseF64Bits(
              '1.00000000000000011102230246251565404236316680908203126', 0),
          0x3ff0000000000001);
      expect(parseF64Bits('1.7976931348623157e308', 0), 0x7fefffffffffffff);
      expect(parseF64Bits('2.2250738585072014e-308', 0), 0x0010000000000000);
      expect(parseF64Bits('5e-324', 0), 0x0000000000000001);
      expect(parseF64Bits('4.9e-324', 0), 0x0000000000000001);
      expect(parseF64Bits('2.5e-324', 0), 0x0000000000000001);
      expect(parseF64Bits('2.4e-324', 0), 0x0000000000000000);
      expect(parseF64Bits('0.1', 0), 0x3fb999999999999a);
      expect(
          parseF64Bits(
              '3.14159265358979323846264338327950288419716939937510', 0),
          0x400921fb54442d18);
      expect(parseF64Bits('9007199254740993', 0), 0x4340000000000000);
      expect(parseF64Bits('9007199254740995', 0), 0x4340000000000002);
      expect(parseF64Bits('1e300', 0), 0x7e37e43c8800759c);
      expect(parseF64Bits('123.456e-100', 0), 0x2b9b00bf8837920f);
      expect(
          parseF64Bits(
              '2.47032822920623272000000000000000000000000000000000000000000000001e-324',
              0),
          0x0000000000000000);
    });

    test('valid_underscore_separated_literals_are_unaffected', () {
      // The stricter placement checks must not reject anything that was
      // correctly accepted before.
      expect(parseI32('1_000_000', 0), 1000000);
      expect(parseU32('0xffff_ffff', 0), 0xffffffff);
      expect(parseU64('0x1_0000_0000_0000', 0), BigInt.from(0x1000000000000));
      expect(f64FromBits(parseF64Bits('1_2.5_0e1_0', 0)), 12.50e10);
    });
  });
}
