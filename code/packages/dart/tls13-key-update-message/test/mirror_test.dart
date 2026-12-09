/// Mirror tests for `coding_adventures_tls13_key_update_message`:
/// every reference test transcribed, plus equality and exact
/// rendering coverage for each kind and the error wrapper.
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
  group('reference mirrors', () {
    test('protocol constants and response requirements match RFC 8446', () {
      expect(keyUpdateBodyLength, 1);
      expect(KeyUpdateRequest.updateNotRequested.wireValue, 0);
      expect(KeyUpdateRequest.updateRequested.wireValue, 1);

      expect(KeyUpdateRequest.updateNotRequested.requiresResponse, isFalse);
      expect(KeyUpdateRequest.updateNotRequested.requiredResponse, isNull);
      expect(KeyUpdateRequest.updateRequested.requiresResponse, isTrue);
      expect(KeyUpdateRequest.updateRequested.requiredResponse,
          KeyUpdateRequest.updateNotRequested);
    });

    test('both valid requests decode exactly', () {
      expect(decodeKeyUpdate(Uint8List.fromList([0])),
          KeyUpdateRequest.updateNotRequested);
      expect(decodeKeyUpdate(Uint8List.fromList([1])),
          KeyUpdateRequest.updateRequested);
    });

    test('exact decoder rejects truncation and padding', () {
      for (final body in [
        <int>[],
        [0, 0],
        [1, 0, 0]
      ]) {
        expect(_decodeFails(body), const InvalidBodyLength());
      }
    });

    test('every out-of-range request fails closed', () {
      for (var value = 2; value <= 255; value++) {
        expect(_decodeFails([value]), const InvalidRequest());
      }
    });

    test('encoder round-trips both requests and leaves extra capacity', () {
      for (final request in KeyUpdateRequest.values) {
        final output = Uint8List.fromList([0xa5, 0xa5, 0xa5]);
        final used = encodeKeyUpdate(request, output);
        expect(used, keyUpdateBodyLength);
        expect(output[0], request.wireValue);
        expect(output.sublist(used), [0xa5, 0xa5]);
        expect(decodeKeyUpdate(output.sublist(0, used)), request);
      }
    });

    test('empty output fails without an output write', () {
      final storage = Uint8List.fromList([0xa5]);
      try {
        encodeKeyUpdate(KeyUpdateRequest.updateRequested,
            Uint8List.sublistView(storage, 0, 0));
        fail('expected KeyUpdateError');
      } on KeyUpdateError catch (e) {
        expect(e.kind, const OutputTooSmall());
      }
      expect(storage, [0xa5]);
    });

    test('errors are stable and do not retain request values', () {
      final invalid = _decodeFails([255]);
      expect(KeyUpdateError(invalid).toString(),
          'TLS 1.3 KeyUpdate error InvalidRequest');
      // Dart has a single rendering channel carrying the
      // reference's `Display` text; the struct-`Debug` shape the
      // reference also probes carries exactly the kind too.
      expect(KeyUpdateError(invalid).toString(), isNot(contains('255')));

      final length = _decodeFails([]);
      expect(KeyUpdateError(length).toString(),
          'TLS 1.3 KeyUpdate error InvalidBodyLength');
    });
  });

  group('kinds', () {
    test('renderings carry the reference Display text', () {
      final cases = <KeyUpdateErrorKind, String>{
        const InvalidBodyLength(): 'TLS 1.3 KeyUpdate error InvalidBodyLength',
        const InvalidRequest(): 'TLS 1.3 KeyUpdate error InvalidRequest',
        const OutputTooSmall(): 'TLS 1.3 KeyUpdate error OutputTooSmall',
      };
      cases.forEach((kind, rendering) {
        expect(KeyUpdateError(kind).toString(), rendering);
      });
    });

    test('equality and hash codes follow the variant', () {
      const all = [InvalidBodyLength(), InvalidRequest(), OutputTooSmall()];
      for (var i = 0; i < all.length; i++) {
        for (var j = 0; j < all.length; j++) {
          expect(all[i] == all[j], i == j);
        }
        expect(all[i].hashCode, all[i].hashCode);
      }
      expect(const InvalidBodyLength() == 'x', isFalse);
      expect(const InvalidRequest() == 'x', isFalse);
      expect(const OutputTooSmall() == 'x', isFalse);
      expect(
          {
            const InvalidBodyLength().hashCode,
            const InvalidRequest().hashCode,
            const OutputTooSmall().hashCode,
          }.length,
          3);
      expect(
          KeyUpdateError(const InvalidRequest()) ==
              KeyUpdateError(const InvalidRequest()),
          isTrue);
      expect(KeyUpdateError(const InvalidRequest()).hashCode,
          KeyUpdateError(const InvalidRequest()).hashCode);
      expect(
          KeyUpdateError(const InvalidRequest()) ==
              KeyUpdateError(const OutputTooSmall()),
          isFalse);
      expect(KeyUpdateError(const InvalidRequest()) == 'x', isFalse);
    });
  });
}
