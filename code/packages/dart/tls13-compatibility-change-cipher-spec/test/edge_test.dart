/// Edge tests: exact diagnostics, value semantics, the
/// reference doctest, and exact-fit encoding.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_compatibility_change_cipher_spec/tls13_compatibility_change_cipher_spec.dart';
import 'package:test/test.dart';

void main() {
  test('error_message_text', () {
    expect(
        const CompatibilityChangeCipherSpecError(InvalidBodyLength())
            .toString(),
        'TLS 1.3 compatibility ChangeCipherSpec error InvalidBodyLength');
    expect(const CompatibilityChangeCipherSpecError(InvalidBody()).toString(),
        'TLS 1.3 compatibility ChangeCipherSpec error InvalidBody');
    expect(
        const CompatibilityChangeCipherSpecError(OutputTooSmall()).toString(),
        'TLS 1.3 compatibility ChangeCipherSpec error OutputTooSmall');
  });

  test('kind_error_and_value_semantics', () {
    expect(const InvalidBodyLength(), const InvalidBodyLength());
    expect(const InvalidBody(), const InvalidBody());
    expect(const OutputTooSmall(), const OutputTooSmall());
    expect(const InvalidBodyLength(), isNot(const InvalidBody()));
    expect(const InvalidBody(), isNot(const OutputTooSmall()));
    expect(
        const InvalidBodyLength().hashCode, const InvalidBodyLength().hashCode);
    expect(const InvalidBody().hashCode, const InvalidBody().hashCode);
    expect(const OutputTooSmall().hashCode, const OutputTooSmall().hashCode);
    expect(const CompatibilityChangeCipherSpecError(InvalidBody()),
        const CompatibilityChangeCipherSpecError(InvalidBody()));
    expect(const CompatibilityChangeCipherSpecError(InvalidBody()).hashCode,
        const CompatibilityChangeCipherSpecError(InvalidBody()).hashCode);
    expect(const CompatibilityChangeCipherSpecError(InvalidBody()),
        isNot(const CompatibilityChangeCipherSpecError(OutputTooSmall())));

    final first = decodeCompatibilityChangeCipherSpec(Uint8List.fromList([1]));
    final second = decodeCompatibilityChangeCipherSpec(Uint8List.fromList([1]));
    expect(first, second);
    expect(first.hashCode, second.hashCode);
    expect(first.wireValue, 1);
    expect(first == 'message', isFalse);
  });

  test('reference_doctest', () {
    final message =
        decodeCompatibilityChangeCipherSpec(Uint8List.fromList([1]));
    final output = Uint8List.fromList([0xa5, 0xa5]);
    final used = encodeCompatibilityChangeCipherSpec(message, output);
    expect(output.sublist(0, used), orderedEquals([1]));
    expect(output[used], 0xa5);
  });

  test('exact_fit_encoding', () {
    final message =
        decodeCompatibilityChangeCipherSpec(Uint8List.fromList([1]));
    final output = Uint8List(1);
    expect(encodeCompatibilityChangeCipherSpec(message, output), 1);
    expect(output, orderedEquals([1]));
    expect(compatibilityChangeCipherSpecBodyLength, 1);
  });
}
