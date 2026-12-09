/// README example test for
/// `coding_adventures_tls13_handshake_reassembly`: the
/// documented snippet reassembles one fragmented message.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_handshake/tls13_handshake.dart';
import 'package:coding_adventures_tls13_handshake_reassembly/tls13_handshake_reassembly.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('README snippet reassembles fragments', () {
      final policy = Tls13HandshakePolicy(
        [Tls13HandshakeType.finished],
        16,
      );
      final storage = Uint8List(16);
      final reassembler = Tls13HandshakeReassembler(policy, storage);
      final fragment = Uint8List.fromList([20, 0]);
      final progress = reassembler.pushAuthenticatedRecordContent(fragment);
      expect(progress, const ReassemblyIncomplete(2));
      final rest = reassembler.pushAuthenticatedRecordContent(
        Uint8List.fromList([0, 3, 1, 2, 3]),
      );
      expect(rest.isComplete, isTrue);
    });
  });
}
