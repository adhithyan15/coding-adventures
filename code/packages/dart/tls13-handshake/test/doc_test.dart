/// README example test for
/// `coding_adventures_tls13_handshake`: the documented
/// encode/decode snippet round-trips a Finished message.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_handshake/tls13_handshake.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('README snippet round-trips', () {
      final policy = Tls13HandshakePolicy(
        [Tls13HandshakeType.finished],
        512,
      );
      final type = Tls13HandshakeType.finished;
      final body = Uint8List.fromList([1, 2, 3]);
      final output = Uint8List(512);
      final used = encodeTls13Handshake(policy, type, body, output);
      final message = decodeTls13Handshake(
        policy,
        Uint8List.sublistView(output, 0, used),
      );
      expect(message.handshakeType, type);
      expect(message.body, body);
    });
  });
}
