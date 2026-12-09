/// README example test for
/// `coding_adventures_tls13_transcript`: the documented
/// snippet hashes one segment and snapshots the selection.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('README snippet hashes and snapshots', () {
      final pending = PendingTls13Transcript(TranscriptPolicy(1024));
      final bytes = Uint8List.fromList('hello'.codeUnits);
      pending.update(bytes);
      final entry = CipherSuitePolicyEntry(
        CipherSuite.tlsAes128GcmSha256,
        BigInt.from(1024),
      );
      final authorizedSuite = CipherSuitePolicy([entry]).select(
        CipherSuite.tlsAes128GcmSha256.wireId,
      );
      final selected = pending.select(authorizedSuite);
      final digest = selected.snapshot();
      expect(digest.asBytes().length, 32);
      expect(selected.observedBytes, 5);
    });
  });
}
