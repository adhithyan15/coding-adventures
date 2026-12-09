/// Mirror tests for
/// `coding_adventures_tls13_compatibility_change_cipher_spec`:
/// the reference
/// `tls13-compatibility-change-cipher-spec/tests/tls13_compatibility_change_cipher_spec.rs`
/// suite, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_compatibility_change_cipher_spec/tls13_compatibility_change_cipher_spec.dart';
import 'package:test/test.dart';

void main() {
  test('canonical_body_matches_rfc_8446', () {
    expect(compatibilityChangeCipherSpecBodyLength, 1);

    final message =
        decodeCompatibilityChangeCipherSpec(Uint8List.fromList([1]));
    expect(message.wireValue, 1);
    expect(message.toString(), 'CompatibilityChangeCipherSpec');
  });

  test('exact_decoder_rejects_truncation_and_trailing_bytes', () {
    for (final body in [
      <int>[],
      [1, 0],
      [1, 1, 1],
    ]) {
      try {
        decodeCompatibilityChangeCipherSpec(Uint8List.fromList(body));
        fail('expected an error');
      } on CompatibilityChangeCipherSpecError catch (e) {
        expect(e.kind, const InvalidBodyLength());
      }
    }
  });

  test('every_noncanonical_single_octet_fails_closed', () {
    for (var value = 0; value <= 255; value++) {
      if (value == 1) {
        continue;
      }
      try {
        decodeCompatibilityChangeCipherSpec(Uint8List.fromList([value]));
        fail('expected an error');
      } on CompatibilityChangeCipherSpecError catch (e) {
        expect(e.kind, const InvalidBody());
      }
    }
  });

  test('encoder_emits_canonical_body_and_leaves_extra_capacity_untouched', () {
    final message =
        decodeCompatibilityChangeCipherSpec(Uint8List.fromList([1]));
    final output = Uint8List.fromList(List<int>.filled(3, 0xa5));

    final used = encodeCompatibilityChangeCipherSpec(message, output);

    expect(used, compatibilityChangeCipherSpecBodyLength);
    expect(output, orderedEquals([1, 0xa5, 0xa5]));
    expect(
        decodeCompatibilityChangeCipherSpec(
                Uint8List.sublistView(output, 0, used))
            .wireValue,
        1);
  });

  test('empty_output_fails_before_any_write', () {
    final message =
        decodeCompatibilityChangeCipherSpec(Uint8List.fromList([1]));
    final storage = Uint8List.fromList([0xa5]);

    try {
      encodeCompatibilityChangeCipherSpec(
          message, Uint8List.sublistView(storage, 0, 0));
      fail('expected an error');
    } on CompatibilityChangeCipherSpecError catch (e) {
      expect(e.kind, const OutputTooSmall());
    }
    expect(storage, orderedEquals([0xa5]));
  });

  test('errors_are_stable_and_retain_no_input_payload', () {
    try {
      decodeCompatibilityChangeCipherSpec(Uint8List.fromList([255]));
      fail('expected an error');
    } on CompatibilityChangeCipherSpecError catch (e) {
      expect(e.toString(),
          'TLS 1.3 compatibility ChangeCipherSpec error InvalidBody');
    }

    try {
      decodeCompatibilityChangeCipherSpec(Uint8List(0));
      fail('expected an error');
    } on CompatibilityChangeCipherSpecError catch (e) {
      expect(e.toString(),
          'TLS 1.3 compatibility ChangeCipherSpec error InvalidBodyLength');
    }
  });
}
