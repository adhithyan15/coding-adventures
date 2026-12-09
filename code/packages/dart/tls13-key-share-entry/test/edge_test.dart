/// Edge tests: exact diagnostics, value semantics, limit/group
/// edges, and borrow pinning.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_key_share_entry/tls13_key_share_entry.dart';
import 'package:test/test.dart';

void main() {
  test('error_message_text', () {
    expect(const InvalidMaximumKeyExchangeLength().toString(),
        'invalid maximum TLS key-share payload length');
    expect(const EmptyKeyExchange().toString(), 'empty TLS key-share payload');
    expect(const KeyExchangeTooLong().toString(),
        'TLS key-share payload exceeds the configured limit');
    expect(const OutputTooSmall().toString(),
        'output is too small for the TLS key-share entry');
    expect(const TruncatedHeader().toString(),
        'truncated TLS key-share entry header');
    expect(const TruncatedKeyExchange().toString(),
        'truncated TLS key-share payload');
  });

  test('limits_entry_and_error_value_semantics', () {
    expect(KeyShareLimits(32), KeyShareLimits(32));
    expect(KeyShareLimits(32).hashCode, KeyShareLimits(32).hashCode);
    expect(KeyShareLimits(32), isNot(KeyShareLimits(31)));
    expect(KeyShareLimits(32) == 'limits', isFalse);
    expect(KeyShareLimits(32).toString(),
        'KeyShareLimits { max_key_exchange_length: 32 }');

    final limits = KeyShareLimits(8);
    final first = KeyShareEntry(0x001d, Uint8List.fromList([1, 2, 3]), limits);
    final second = KeyShareEntry(0x001d, Uint8List.fromList([1, 2, 3]), limits);
    expect(first, second);
    expect(first.hashCode, second.hashCode);
    expect(
        first.toString(),
        'KeyShareEntry { group: "[OPAQUE GROUP ID]", '
        'key_exchange_length: 3, key_exchange: "[OPAQUE PUBLIC KEY DATA]", '
        '.. }');
    expect(first,
        isNot(KeyShareEntry(0x001e, Uint8List.fromList([1, 2, 3]), limits)));
    expect(first,
        isNot(KeyShareEntry(0x001d, Uint8List.fromList([1, 2, 4]), limits)));
    expect(first,
        isNot(KeyShareEntry(0x001d, Uint8List.fromList([1, 2]), limits)));
    expect(first == 'entry', isFalse);

    expect(const InvalidMaximumKeyExchangeLength(),
        const InvalidMaximumKeyExchangeLength());
    expect(const EmptyKeyExchange(), const EmptyKeyExchange());
    expect(const KeyExchangeTooLong(), const KeyExchangeTooLong());
    expect(const OutputTooSmall(), const OutputTooSmall());
    expect(const TruncatedHeader(), const TruncatedHeader());
    expect(const TruncatedKeyExchange(), const TruncatedKeyExchange());
    expect(const EmptyKeyExchange(), isNot(const KeyExchangeTooLong()));
    expect(const TruncatedHeader(), isNot(const TruncatedKeyExchange()));
    expect(const InvalidMaximumKeyExchangeLength().hashCode,
        const InvalidMaximumKeyExchangeLength().hashCode);
    expect(
        const EmptyKeyExchange().hashCode, const EmptyKeyExchange().hashCode);
    expect(const KeyExchangeTooLong().hashCode,
        const KeyExchangeTooLong().hashCode);
    expect(const OutputTooSmall().hashCode, const OutputTooSmall().hashCode);
    expect(const TruncatedHeader().hashCode, const TruncatedHeader().hashCode);
    expect(const TruncatedKeyExchange().hashCode,
        const TruncatedKeyExchange().hashCode);
  });

  test('limit_edges', () {
    expect(keyShareEntryHeaderLength, 4);
    expect(maxKeyExchangeLength, 65535);
    expect(maxEncodedKeyShareEntryLength, 65539);
    expect(() => KeyShareLimits(-1),
        throwsA(const InvalidMaximumKeyExchangeLength()));
    expect(KeyShareLimits(1).maxKeyExchangeLength, 1);
    expect(KeyShareLimits(65535).maxKeyExchangeLength, 65535);
  });

  test('group_edges', () {
    final limits = KeyShareLimits(8);
    for (final group in [-1, 65536, 100000]) {
      expect(() => KeyShareEntry(group, Uint8List.fromList([1]), limits),
          throwsArgumentError);
    }
    for (final group in [0, 1, 0x001d, 65535]) {
      final entry = KeyShareEntry(group, Uint8List.fromList([1]), limits);
      expect(entry.group, group);
    }
  });

  test('truncation_boundaries', () {
    final limits = KeyShareLimits(8);
    // Three bytes never reach the length checks.
    expect(
        () => KeyShareEntry.decodePrefix(
            Uint8List.fromList([0x00, 0x1d, 0x00]), limits),
        throwsA(const TruncatedHeader()));
    // Declared length is validated before availability, even with
    // no payload bytes present at all.
    expect(
        () => KeyShareEntry.decodePrefix(
            Uint8List.fromList([0x00, 0x1d, 0xff, 0xff]), limits),
        throwsA(const KeyExchangeTooLong()));
    // An exact four-byte header with an empty declaration.
    expect(
        () => KeyShareEntry.decodePrefix(
            Uint8List.fromList([0x00, 0x1d, 0x00, 0x00]), limits),
        throwsA(const EmptyKeyExchange()));
  });

  test('views_borrow_their_inputs', () {
    final limits = KeyShareLimits(8);
    final input = Uint8List.fromList([0x00, 0x1d, 0x00, 0x02, 0xaa, 0xbb]);
    final (decoded, remainder) = KeyShareEntry.decodePrefix(input, limits);
    expect(remainder.isEmpty, isTrue);
    input[4] = 0xcc;
    expect(decoded.keyExchange[0], 0xcc);

    final encoded = Uint8List(decoded.encodedLength);
    final written = decoded.encode(encoded);
    expect(written, 6);
    expect(encoded, orderedEquals([0x00, 0x1d, 0x00, 0x02, 0xcc, 0xbb]));
  });
}
