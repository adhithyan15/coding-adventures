import 'dart:io';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';
import 'package:coding_adventures_wasm_leb128/wasm_leb128.dart';

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('wasm_leb128/encodes-and-decodes-unsigned-values', (_) {
      final encoded = encodeUnsigned(624485);
      expect(encoded.toList()).toEqual([0xe5, 0x8e, 0x26]);

      final decoded = decodeUnsigned(encoded);
      expect(decoded.value).toEqual(624485);
      expect(decoded.bytesRead).toEqual(3);

      return const Pass();
    })
    ..add('wasm_leb128/encodes-and-decodes-signed-values', (_) {
      final encoded = encodeSigned(-2);
      expect(encoded.toList()).toEqual([0x7e]);

      final decoded = decodeSigned(encoded, bitWidth: 32);
      expect(decoded.value).toEqual(-2);
      expect(decoded.bytesRead).toEqual(1);

      return const Pass();
    })
    ..add('wasm_leb128/throws-on-unterminated-encoding', (_) {
      expect(() => decodeUnsigned([0x80, 0x80])).toThrow(Leb128Exception);

      return const Pass();
    })
    ..add('wasm_leb128/bounded_unsigned_non_minimal_is_not_malformed', (_) {
      // Value 2, padded out to the full 5-byte budget for a 32-bit field.
      final d =
          decodeUnsignedBounded([0x82, 0x80, 0x80, 0x80, 0x00], bitWidth: 32);
      expect((d.value, d.bytesRead) == (2, 5)).toBeTruthy();

      return const Pass();
    })
    ..add('wasm_leb128/bounded_unsigned_overlong_is_rejected', (_) {
      try {
        decodeUnsignedBounded([0x82, 0x80, 0x80, 0x80, 0x80, 0x00],
            bitWidth: 32);
        throw BootstrapAssertionError('expected Leb128Exception');
      } on Leb128Exception catch (e) {
        expect(e.message).toContain('too long');
      }

      return const Pass();
    })
    ..add('wasm_leb128/bounded_signed_overlong_is_rejected', (_) {
      // -1 padded to 6 bytes — one past the 5-byte i32 budget.
      try {
        decodeSignedBounded([0xff, 0xff, 0xff, 0xff, 0xff, 0x7f], bitWidth: 32);
        throw BootstrapAssertionError('expected Leb128Exception');
      } on Leb128Exception catch (e) {
        expect(e.message).toContain('too long');
      }

      return const Pass();
    })
    ..add('wasm_leb128/bounded_unsigned_out_of_range_is_rejected', (_) {
      try {
        decodeUnsignedBounded([0x80, 0x80, 0x80, 0x80, 0x10], bitWidth: 32);
        throw BootstrapAssertionError('expected Leb128Exception');
      } on Leb128Exception catch (e) {
        expect(e.message).toContain('too large');
      }

      return const Pass();
    })
    ..add('wasm_leb128/decode_unsigned_rejects_value_one_bit_past_u64_max',
        (_) {
      // Platform divergence: u64::MAX itself has no Dart int spelling, so
      // it is rejected here (the reference accepts it); the load-bearing
      // half — 2^64 rejected, never wrapped — matches exactly.
      expect(() => decodeUnsignedBounded(
          [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01],
          bitWidth: 64)).toThrow(Leb128Exception);
      try {
        decodeUnsignedBounded(
            [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x02],
            bitWidth: 64);
        throw BootstrapAssertionError('expected Leb128Exception');
      } on Leb128Exception catch (e) {
        expect(e.message).toContain('too large');
      }

      return const Pass();
    })
    ..add(
        'wasm_leb128/decode_signed_rejects_inconsistent_sign_extension_past_i64',
        (_) {
      final ok = decodeSignedBounded(
          [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f],
          bitWidth: 64);
      expect(ok.value).toEqual(-1);
      try {
        decodeSignedBounded(
            [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01],
            bitWidth: 64);
        throw BootstrapAssertionError('expected Leb128Exception');
      } on Leb128Exception catch (e) {
        expect(e.message).toContain('too large');
      }

      return const Pass();
    })
    ..add(
        'wasm_leb128/bounded_signed_out_of_range_positive_with_negative_padding',
        (_) {
      try {
        decodeSignedBounded([0x80, 0x80, 0x80, 0x80, 0x70], bitWidth: 32);
        throw BootstrapAssertionError('expected Leb128Exception');
      } on Leb128Exception catch (e) {
        expect(e.message).toContain('too large');
      }

      return const Pass();
    })
    ..add(
        'wasm_leb128/bounded_signed_out_of_range_negative_with_positive_padding',
        (_) {
      try {
        decodeSignedBounded([0xff, 0xff, 0xff, 0xff, 0x0f], bitWidth: 32);
        throw BootstrapAssertionError('expected Leb128Exception');
      } on Leb128Exception catch (e) {
        expect(e.message).toContain('too large');
      }

      return const Pass();
    })
    ..add('wasm_leb128/bounded_decode_truncated_stream_is_rejected', (_) {
      try {
        decodeUnsignedBounded([0x80, 0x80], bitWidth: 32);
        throw BootstrapAssertionError('expected Leb128Exception');
      } on Leb128Exception catch (e) {
        expect(e.message).toContain('unterminated');
      }

      return const Pass();
    })
    ..add(
        'wasm_leb128/bounded_unsigned_seven_bit_width_rejects_any_continuation',
        (_) {
      final d = decodeUnsignedBounded([0x7f], bitWidth: 7);
      expect((d.value, d.bytesRead) == (127, 1)).toBeTruthy();
      try {
        decodeUnsignedBounded([0x80, 0x00], bitWidth: 7);
        throw BootstrapAssertionError('expected Leb128Exception');
      } on Leb128Exception catch (e) {
        expect(e.message).toContain('too long');
      }

      return const Pass();
    })
    ..add('wasm_leb128/bounded_signed_returns_fully_sign_extended_i64', (_) {
      expect(decodeSignedBounded([0x7f], bitWidth: 7).value).toEqual(-1);
      expect(decodeSignedBounded([0x3f], bitWidth: 7).value).toEqual(63);
      expect(decodeSignedBounded([0x40], bitWidth: 7).value).toEqual(-64);

      return const Pass();
    })
    ..add('wasm_leb128/error_display', (_) {
      const err = Leb128Exception('test error', 42);
      final s = err.toString();
      expect(s).toContain('42');
      expect(s).toContain('test error');
      expect(s).toEqual('LEB128 error at offset 42: test error');

      return const Pass();
    })
    ..add('wasm_leb128/error_equality', (_) {
      expect(const Leb128Exception('msg', 1) == const Leb128Exception('msg', 1))
          .toBeTruthy();
      expect(const Leb128Exception('msg', 1).hashCode ==
              const Leb128Exception('msg', 1).hashCode)
          .toBeTruthy();
      expect(const Leb128Exception('msg', 1) == const Leb128Exception('msg', 2))
          .toBeFalsy();

      return const Pass();
    })
    ..add('wasm_leb128/legacy_decoder_error_arms', (_) {
      // Byte-budget overflow on both legacy decoders.
      expect(() =>
              decodeUnsigned([0x80, 0x80, 0x80, 0x80, 0x80, 0x00], maxBytes: 5))
          .toThrow(Leb128Exception);
      expect(() =>
              decodeSigned([0x80, 0x80, 0x80, 0x80, 0x80, 0x00], maxBytes: 5))
          .toThrow(Leb128Exception);
      // Unterminated signed sequence.
      expect(() => decodeSigned([0x80, 0x80])).toThrow(Leb128Exception);
      // Offset out of bounds on the bounded entry points.
      expect(() => decodeUnsignedBounded([0x00], offset: 5))
          .toThrow(Leb128Exception);
      expect(() => decodeSignedBounded([0x00], offset: 5))
          .toThrow(Leb128Exception);
      // Unsigned encoding rejects negatives; signed multi-byte round-trips.
      expect(() => encodeUnsigned(-1)).toThrow(Leb128Exception);
      expect(decodeSigned(encodeSigned(-123456)).value).toEqual(-123456);
      expect(decodeSigned(encodeSigned(624485)).value).toEqual(624485);

      return const Pass();
    })
    ..add('wasm_leb128/bounded_unsigned_rejects_width_above_64', (_) {
      final input = [
        0xff,
        0xff,
        0xff,
        0xff,
        0xff,
        0xff,
        0xff,
        0xff,
        0xff,
        0x01
      ];
      for (final w in [
        65,
        66,
        70,
        71,
        128,
        1 << 16,
        0xffffffff - 1,
        0xffffffff
      ]) {
        try {
          decodeUnsignedBounded(input, bitWidth: w);
          throw BootstrapAssertionError(
              'expected Leb128Exception for width $w');
        } on Leb128Exception catch (e) {
          expect(e.message).toContain('max_bits');
          expect(e.offset).toEqual(0);
        }
      }

      return const Pass();
    })
    ..add('wasm_leb128/bounded_signed_rejects_width_above_64', (_) {
      final input = [
        0xff,
        0xff,
        0xff,
        0xff,
        0xff,
        0xff,
        0xff,
        0xff,
        0xff,
        0x7f
      ];
      for (final w in [
        65,
        66,
        70,
        71,
        128,
        1 << 16,
        0xffffffff - 1,
        0xffffffff
      ]) {
        try {
          decodeSignedBounded(input, bitWidth: w);
          throw BootstrapAssertionError(
              'expected Leb128Exception for width $w');
        } on Leb128Exception catch (e) {
          expect(e.message).toContain('max_bits');
          expect(e.offset).toEqual(0);
        }
      }

      return const Pass();
    })
    ..add('wasm_leb128/width_check_precedes_input_checks', (_) {
      try {
        (() => decodeUnsignedBounded([], bitWidth: 65))();
        expect(false).toBeTruthy();
      } catch (e) {
        expect(((e) =>
                e is Leb128Exception && e.message.contains('max_bits'))(e))
            .toBeTruthy();
      }
      try {
        (() => decodeSignedBounded([0], offset: 9, bitWidth: 0xffffffff))();
        expect(false).toBeTruthy();
      } catch (e) {
        expect(((e) =>
                e is Leb128Exception && e.message.contains('max_bits'))(e))
            .toBeTruthy();
      }

      return const Pass();
    })
    ..add('wasm_leb128/nine_ff_then_7f_is_not_silently_truncated_to_u64_max',
        (_) {
      final input = [
        0xff,
        0xff,
        0xff,
        0xff,
        0xff,
        0xff,
        0xff,
        0xff,
        0xff,
        0x7f
      ];
      for (var w = 66; w <= 70; w++) {
        expect(() => decodeUnsignedBounded(input, bitWidth: w))
            .toThrow(Leb128Exception);
        expect(() => decodeSignedBounded(input, bitWidth: w))
            .toThrow(Leb128Exception);
      }

      return const Pass();
    })
    ..add(
        'wasm_leb128/eleven_byte_input_at_width_71_does_not_shift_out_of_range',
        (_) {
      final input = [
        0x80,
        0x80,
        0x80,
        0x80,
        0x80,
        0x80,
        0x80,
        0x80,
        0x80,
        0x80,
        0x01
      ];
      for (final w in [71, 77, 128]) {
        expect(() => decodeUnsignedBounded(input, bitWidth: w))
            .toThrow(Leb128Exception);
        expect(() => decodeSignedBounded(input, bitWidth: w))
            .toThrow(Leb128Exception);
      }

      return const Pass();
    })
    ..add('wasm_leb128/widths_zero_through_64_keep_their_behaviour', (_) {
      expect(decodeUnsignedBounded([0x05], bitWidth: 64).value).toEqual(5);
      expect(decodeSignedBounded([0x7f], bitWidth: 64).value).toEqual(-1);
      expect(decodeUnsignedBounded([0x00], bitWidth: 0).value).toEqual(0);
      expect(() => decodeUnsignedBounded([0x01], bitWidth: 0))
          .toThrow(Leb128Exception);

      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
