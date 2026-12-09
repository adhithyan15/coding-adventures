/// Documentation tests for `coding_adventures_tls13_record`:
/// the README snippet (the reference doctest shape), exactly
/// as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_record/tls13_record.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final fragment = Uint8List.fromList([1, 0, 0, 0]);

      final policy = Tls13PlaintextPolicy([TlsContentType.handshake], 1024);
      final output = Uint8List(32);
      final used = encodeTls13Plaintext(
        policy,
        TlsContentType.handshake,
        fragment,
        output,
      );
      final record = decodeTls13Plaintext(
        policy,
        Uint8List.sublistView(output, 0, used),
      );
      expect(used, 9);
      expect(record.contentType, TlsContentType.handshake);
      expect(record.fragment, [1, 0, 0, 0]);
    });
  });
}
