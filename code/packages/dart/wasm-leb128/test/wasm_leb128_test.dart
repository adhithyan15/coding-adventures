import 'package:coding_adventures_wasm_leb128/wasm_leb128.dart';
import 'package:test/test.dart';

void main() {
  test('encodes and decodes unsigned values', () {
    final encoded = encodeUnsigned(624485);
    expect(encoded, [0xe5, 0x8e, 0x26]);

    final decoded = decodeUnsigned(encoded);
    expect(decoded.value, 624485);
    expect(decoded.bytesRead, 3);
  });

  test('encodes and decodes signed values', () {
    final encoded = encodeSigned(-2);
    expect(encoded, [0x7e]);

    final decoded = decodeSigned(encoded, bitWidth: 32);
    expect(decoded.value, -2);
    expect(decoded.bytesRead, 1);
  });

  test('throws on unterminated encoding', () {
    expect(
      () => decodeUnsigned([0x80, 0x80]),
      throwsA(isA<Leb128Exception>()),
    );
  });

  test('bounded_unsigned_non_minimal_is_not_malformed', () {
    // Value 2, padded out to the full 5-byte budget for a 32-bit field.
    final d = decodeUnsignedBounded(
        [0x82, 0x80, 0x80, 0x80, 0x00], bitWidth: 32);
    expect((d.value, d.bytesRead), (2, 5));
  });

  test('bounded_unsigned_overlong_is_rejected', () {
    try {
      decodeUnsignedBounded([0x82, 0x80, 0x80, 0x80, 0x80, 0x00],
          bitWidth: 32);
      fail('expected Leb128Exception');
    } on Leb128Exception catch (e) {
      expect(e.message, contains('too long'));
    }
  });

  test('bounded_signed_overlong_is_rejected', () {
    // -1 padded to 6 bytes — one past the 5-byte i32 budget.
    try {
      decodeSignedBounded([0xff, 0xff, 0xff, 0xff, 0xff, 0x7f],
          bitWidth: 32);
      fail('expected Leb128Exception');
    } on Leb128Exception catch (e) {
      expect(e.message, contains('too long'));
    }
  });

  test('bounded_unsigned_out_of_range_is_rejected', () {
    try {
      decodeUnsignedBounded([0x80, 0x80, 0x80, 0x80, 0x10],
          bitWidth: 32);
      fail('expected Leb128Exception');
    } on Leb128Exception catch (e) {
      expect(e.message, contains('too large'));
    }
  });

  test('decode_unsigned_rejects_value_one_bit_past_u64_max', () {
    // Platform divergence: u64::MAX itself has no Dart int spelling, so
    // it is rejected here (the reference accepts it); the load-bearing
    // half — 2^64 rejected, never wrapped — matches exactly.
    expect(
        () => decodeUnsignedBounded(
            [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01],
            bitWidth: 64),
        throwsA(isA<Leb128Exception>()));
    try {
      decodeUnsignedBounded(
          [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x02],
          bitWidth: 64);
      fail('expected Leb128Exception');
    } on Leb128Exception catch (e) {
      expect(e.message, contains('too large'));
    }
  });

  test('decode_signed_rejects_inconsistent_sign_extension_past_i64', () {
    final ok = decodeSignedBounded(
        [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f],
        bitWidth: 64);
    expect(ok.value, -1);
    try {
      decodeSignedBounded(
          [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01],
          bitWidth: 64);
      fail('expected Leb128Exception');
    } on Leb128Exception catch (e) {
      expect(e.message, contains('too large'));
    }
  });

  test('bounded_signed_out_of_range_positive_with_negative_padding', () {
    try {
      decodeSignedBounded([0x80, 0x80, 0x80, 0x80, 0x70],
          bitWidth: 32);
      fail('expected Leb128Exception');
    } on Leb128Exception catch (e) {
      expect(e.message, contains('too large'));
    }
  });

  test('bounded_signed_out_of_range_negative_with_positive_padding', () {
    try {
      decodeSignedBounded([0xff, 0xff, 0xff, 0xff, 0x0f],
          bitWidth: 32);
      fail('expected Leb128Exception');
    } on Leb128Exception catch (e) {
      expect(e.message, contains('too large'));
    }
  });

  test('bounded_decode_truncated_stream_is_rejected', () {
    try {
      decodeUnsignedBounded([0x80, 0x80], bitWidth: 32);
      fail('expected Leb128Exception');
    } on Leb128Exception catch (e) {
      expect(e.message, contains('unterminated'));
    }
  });

  test('bounded_unsigned_seven_bit_width_rejects_any_continuation', () {
    final d = decodeUnsignedBounded([0x7f], bitWidth: 7);
    expect((d.value, d.bytesRead), (127, 1));
    try {
      decodeUnsignedBounded([0x80, 0x00], bitWidth: 7);
      fail('expected Leb128Exception');
    } on Leb128Exception catch (e) {
      expect(e.message, contains('too long'));
    }
  });

  test('bounded_signed_returns_fully_sign_extended_i64', () {
    expect(decodeSignedBounded([0x7f], bitWidth: 7).value, -1);
    expect(decodeSignedBounded([0x3f], bitWidth: 7).value, 63);
    expect(decodeSignedBounded([0x40], bitWidth: 7).value, -64);
  });

  test('error_display', () {
    const err = Leb128Exception('test error', 42);
    final s = err.toString();
    expect(s, contains('42'));
    expect(s, contains('test error'));
    expect(s, 'LEB128 error at offset 42: test error');
  });

  test('error_equality', () {
    expect(const Leb128Exception('msg', 1),
        const Leb128Exception('msg', 1));
    expect(const Leb128Exception('msg', 1).hashCode,
        const Leb128Exception('msg', 1).hashCode);
    expect(const Leb128Exception('msg', 1),
        isNot(const Leb128Exception('msg', 2)));
  });

  test('legacy_decoder_error_arms', () {
    // Byte-budget overflow on both legacy decoders.
    expect(() => decodeUnsigned([0x80, 0x80, 0x80, 0x80, 0x80, 0x00],
        maxBytes: 5), throwsA(isA<Leb128Exception>()));
    expect(
        () => decodeSigned([0x80, 0x80, 0x80, 0x80, 0x80, 0x00],
            maxBytes: 5),
        throwsA(isA<Leb128Exception>()));
    // Unterminated signed sequence.
    expect(() => decodeSigned([0x80, 0x80]),
        throwsA(isA<Leb128Exception>()));
    // Offset out of bounds on the bounded entry points.
    expect(() => decodeUnsignedBounded([0x00], offset: 5),
        throwsA(isA<Leb128Exception>()));
    expect(() => decodeSignedBounded([0x00], offset: 5),
        throwsA(isA<Leb128Exception>()));
    // Unsigned encoding rejects negatives; signed multi-byte round-trips.
    expect(() => encodeUnsigned(-1), throwsA(isA<Leb128Exception>()));
    expect(decodeSigned(encodeSigned(-123456)).value, -123456);
    expect(decodeSigned(encodeSigned(624485)).value, 624485);
  });

  test('bounded_unsigned_rejects_width_above_64', () {
    final input = [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01];
    for (final w in [65, 66, 70, 71, 128, 1 << 16, 0xffffffff - 1, 0xffffffff]) {
      try {
        decodeUnsignedBounded(input, bitWidth: w);
        fail('expected Leb128Exception for width $w');
      } on Leb128Exception catch (e) {
        expect(e.message, contains('max_bits'), reason: 'width $w');
        expect(e.offset, 0);
      }
    }
  });

  test('bounded_signed_rejects_width_above_64', () {
    final input = [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f];
    for (final w in [65, 66, 70, 71, 128, 1 << 16, 0xffffffff - 1, 0xffffffff]) {
      try {
        decodeSignedBounded(input, bitWidth: w);
        fail('expected Leb128Exception for width $w');
      } on Leb128Exception catch (e) {
        expect(e.message, contains('max_bits'), reason: 'width $w');
        expect(e.offset, 0);
      }
    }
  });

  test('width_check_precedes_input_checks', () {
    expect(() => decodeUnsignedBounded([], bitWidth: 65),
        throwsA(predicate((e) => e is Leb128Exception && e.message.contains('max_bits'))));
    expect(() => decodeSignedBounded([0], offset: 9, bitWidth: 0xffffffff),
        throwsA(predicate((e) => e is Leb128Exception && e.message.contains('max_bits'))));
  });

  test('nine_ff_then_7f_is_not_silently_truncated_to_u64_max', () {
    final input = [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f];
    for (var w = 66; w <= 70; w++) {
      expect(() => decodeUnsignedBounded(input, bitWidth: w),
          throwsA(isA<Leb128Exception>()),
          reason: 'width $w');
      expect(() => decodeSignedBounded(input, bitWidth: w),
          throwsA(isA<Leb128Exception>()),
          reason: 'width $w');
    }
  });

  test('eleven_byte_input_at_width_71_does_not_shift_out_of_range', () {
    final input = [0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x01];
    for (final w in [71, 77, 128]) {
      expect(() => decodeUnsignedBounded(input, bitWidth: w),
          throwsA(isA<Leb128Exception>()),
          reason: 'width $w');
      expect(() => decodeSignedBounded(input, bitWidth: w),
          throwsA(isA<Leb128Exception>()),
          reason: 'width $w');
    }
  });

  test('widths_zero_through_64_keep_their_behaviour', () {
    expect(decodeUnsignedBounded([0x05], bitWidth: 64).value, 5);
    expect(decodeSignedBounded([0x7f], bitWidth: 64).value, -1);
    expect(decodeUnsignedBounded([0x00], bitWidth: 0).value, 0);
    expect(() => decodeUnsignedBounded([0x01], bitWidth: 0),
        throwsA(isA<Leb128Exception>()));
  });
}
