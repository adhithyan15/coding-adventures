/// Mirror tests for `coding_adventures_tls13_key_share_entry`:
/// the reference
/// `tls13-key-share-entry/tests/tls13_key_share_entry.rs`
/// suite, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_key_share_entry/tls13_key_share_entry.dart';
import 'package:test/test.dart';

void main() {
  test('encodes_and_decodes_one_exact_entry_prefix', () {
    final limits = KeyShareLimits(32);
    final keyExchange = Uint8List.fromList(List<int>.filled(32, 0x5a));
    final entry = KeyShareEntry(0x001d, keyExchange, limits);

    expect(entry.group, 0x001d);
    expect(entry.keyExchange, orderedEquals(keyExchange));
    expect(entry.encodedLength, 36);

    final output = Uint8List.fromList(List<int>.filled(38, 0xa5));
    expect(entry.encode(output), 36);
    expect(output.sublist(0, 4), orderedEquals([0x00, 0x1d, 0x00, 0x20]));
    expect(output.sublist(4, 36), orderedEquals(keyExchange));
    expect(output.sublist(36), orderedEquals([0xa5, 0xa5]));

    final (decoded, remainder) = KeyShareEntry.decodePrefix(output, limits);
    expect(decoded, entry);
    expect(remainder, orderedEquals([0xa5, 0xa5]));
  });

  test('preserves_unknown_and_reserved_group_identifiers', () {
    final limits = KeyShareLimits(8);
    final keyExchange = Uint8List.fromList([1, 2, 3]);
    final entry = KeyShareEntry(0x0a0a, keyExchange, limits);
    final encoded = Uint8List(7);

    expect(entry.encode(encoded), 7);
    expect(encoded, orderedEquals([0x0a, 0x0a, 0x00, 0x03, 1, 2, 3]));
    final (decoded, remainder) = KeyShareEntry.decodePrefix(encoded, limits);
    expect(decoded.group, 0x0a0a);
    expect(decoded.keyExchange, orderedEquals(keyExchange));
    expect(remainder.isEmpty, isTrue);
  });

  test('validates_limits_and_payload_lengths', () {
    expect(() => KeyShareLimits(0),
        throwsA(const InvalidMaximumKeyExchangeLength()));
    expect(() => KeyShareLimits(maxKeyExchangeLength + 1),
        throwsA(const InvalidMaximumKeyExchangeLength()));

    final limits = KeyShareLimits(3);
    expect(limits.maxKeyExchangeLength, 3);
    expect(() => KeyShareEntry(0x001d, Uint8List(0), limits),
        throwsA(const EmptyKeyExchange()));
    expect(
        () => KeyShareEntry(0x001d, Uint8List.fromList([1, 2, 3, 4]), limits),
        throwsA(const KeyExchangeTooLong()));
  });

  test('encoding_capacity_failure_is_atomic', () {
    final entry =
        KeyShareEntry(0x001d, Uint8List.fromList([1, 2, 3]), KeyShareLimits(3));
    final output = Uint8List.fromList(List<int>.filled(6, 0x6c));

    expect(() => entry.encode(output), throwsA(const OutputTooSmall()));
    expect(output, orderedEquals(List<int>.filled(6, 0x6c)));
  });

  test('decoding_rejects_malformed_and_over_policy_entries', () {
    final limits = KeyShareLimits(3);
    final cases = [
      ([0x00, 0x1d, 0x00], const TruncatedHeader()),
      ([0x00, 0x1d, 0x00, 0x00], const EmptyKeyExchange()),
      ([0x00, 0x1d, 0x00, 0x04], const KeyExchangeTooLong()),
      ([0x00, 0x1d, 0x00, 0x03, 1, 2], const TruncatedKeyExchange()),
    ];
    for (final (input, expected) in cases) {
      expect(
          () => KeyShareEntry.decodePrefix(Uint8List.fromList(input), limits),
          throwsA(expected));
    }
  });

  test('accepts_the_wire_format_maximum', () {
    final limits = KeyShareLimits(maxKeyExchangeLength);
    final keyExchange =
        Uint8List.fromList(List<int>.filled(maxKeyExchangeLength, 0x3c));
    final entry = KeyShareEntry(0xffff, keyExchange, limits);
    expect(
        entry.encodedLength, keyShareEntryHeaderLength + maxKeyExchangeLength);
    expect(entry.encodedLength, maxEncodedKeyShareEntryLength);

    final output = Uint8List(maxEncodedKeyShareEntryLength);
    expect(entry.encode(output), output.length);
    expect(output.sublist(0, 4), orderedEquals([0xff, 0xff, 0xff, 0xff]));
    expect(output.sublist(4), orderedEquals(keyExchange));
  });

  test('diagnostics_omit_group_and_key_bytes', () {
    final entry = KeyShareEntry(0x0a0a,
        Uint8List.fromList([0xde, 0xad, 0xbe, 0xef]), KeyShareLimits(4));
    final debug = entry.toString();

    expect(debug.contains('[OPAQUE GROUP ID]'), isTrue);
    expect(debug.contains('[OPAQUE PUBLIC KEY DATA]'), isTrue);
    expect(debug.contains('2570'), isFalse);
    expect(debug.contains('222'), isFalse);
    expect(debug.contains('173'), isFalse);

    final errors = [
      const InvalidMaximumKeyExchangeLength(),
      const EmptyKeyExchange(),
      const KeyExchangeTooLong(),
      const OutputTooSmall(),
      const TruncatedHeader(),
      const TruncatedKeyExchange(),
    ];
    for (final error in errors) {
      expect(error.toString().contains('0x'), isFalse);
    }
  });
}
