/// Edge tests for `coding_adventures_tls13_key_update_message`:
/// check ordering, exhaustive small bodies, exact-size output,
/// view-relative writes, response chains, and enum shape.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_key_update_message/tls13_key_update_message.dart';
import 'package:test/test.dart';

KeyUpdateErrorKind _decodeFails(List<int> body) {
  try {
    decodeKeyUpdate(Uint8List.fromList(body));
  } on KeyUpdateError catch (e) {
    return e.kind;
  }
  fail('expected KeyUpdateError');
}

void main() {
  group('decode edges', () {
    test('length is checked before the request byte', () {
      // A valid request byte with padding still fails on length.
      expect(_decodeFails([0, 0]), const InvalidBodyLength());
      expect(_decodeFails([1, 1, 1, 1]), const InvalidBodyLength());
    });

    test('every two-byte body fails on length', () {
      for (var high = 0; high <= 255; high++) {
        for (var low = 0; low <= 255; low++) {
          try {
            decodeKeyUpdate(Uint8List.fromList([high, low]));
            fail('expected KeyUpdateError for [$high, $low]');
          } on KeyUpdateError catch (e) {
            expect(e.kind, const InvalidBodyLength());
          }
        }
      }
    });
  });

  group('encode edges', () {
    test('exact-size output uses its whole capacity', () {
      final output = Uint8List.fromList([0xa5]);
      final used = encodeKeyUpdate(KeyUpdateRequest.updateRequested, output);
      expect(used, 1);
      expect(output, [1]);
    });

    test('writes land at the view start, not the buffer start', () {
      final backing = Uint8List.fromList([0xa5, 0xa5, 0xa5]);
      final view = Uint8List.sublistView(backing, 1);
      final used = encodeKeyUpdate(KeyUpdateRequest.updateNotRequested, view);
      expect(used, 1);
      expect(backing, [0xa5, 0, 0xa5]);
    });

    test('empty views fail without touching the backing store', () {
      final backing = Uint8List.fromList([0xa5, 0xa5]);
      final empty = Uint8List.sublistView(backing, 1, 1);
      try {
        encodeKeyUpdate(KeyUpdateRequest.updateRequested, empty);
        fail('expected KeyUpdateError');
      } on KeyUpdateError catch (e) {
        expect(e.kind, const OutputTooSmall());
      }
      expect(backing, [0xa5, 0xa5]);
    });
  });

  group('response chains', () {
    test('reciprocals terminate after one hop', () {
      final first = KeyUpdateRequest.updateRequested.requiredResponse;
      expect(first, KeyUpdateRequest.updateNotRequested);
      expect(first!.requiresResponse, isFalse);
      expect(first.requiredResponse, isNull);
    });
  });

  group('enum shape', () {
    test('exactly two requests with distinct wires in order', () {
      expect(KeyUpdateRequest.values.length, 2);
      expect(KeyUpdateRequest.values[0], KeyUpdateRequest.updateNotRequested);
      expect(KeyUpdateRequest.values[1], KeyUpdateRequest.updateRequested);
      expect(
          KeyUpdateRequest.updateNotRequested.wireValue !=
              KeyUpdateRequest.updateRequested.wireValue,
          isTrue);
    });
  });
}
