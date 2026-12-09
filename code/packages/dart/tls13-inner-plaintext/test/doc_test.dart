/// Documentation tests for
/// `coding_adventures_tls13_inner_plaintext`: the README
/// snippet (the reference doctest shape), exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_inner_plaintext/tls13_inner_plaintext.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final content = Uint8List.fromList('hello'.codeUnits);

      final policy = Tls13InnerPlaintextPolicy(
        [TlsContentType.applicationData],
        1024,
      );
      final output = Uint8List(32);
      final used = encodeTls13InnerPlaintext(
        policy,
        TlsContentType.applicationData,
        content,
        2,
        output,
      );
      final decoded = decodeTls13InnerPlaintext(
        policy,
        Uint8List.sublistView(output, 0, used),
      );
      expect(decoded.content, content);
      expect(decoded.paddingLength, 2);
    });
  });
}
