/// README example test for
/// `coding_adventures_tls13_finished_transcript_binding`:
/// the documented snippet binds and verifies one transcript.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_finished/tls13_finished.dart';
import 'package:coding_adventures_tls13_finished_transcript_binding/tls13_finished_transcript_binding.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('README snippet binds and verifies', () {
      final entry = CipherSuitePolicyEntry(
        CipherSuite.tlsAes128GcmSha256,
        BigInt.from(1024),
      );
      final suite = CipherSuitePolicy([entry]).select(0x1301);
      final pending = PendingTls13Transcript(TranscriptPolicy(64));
      pending.update(Uint8List.fromList([1, 2, 3]));
      final transcript = pending.select(suite);
      final prk = HkdfPrk.importExact(
        FixedHkdfHash.sha256,
        List<int>.filled(32, 0x11),
      );
      final finishedKey = deriveFinishedKey(
        prk,
        FinishedKeyStorage(suite, FinishedRole.server),
      );
      final peerVerifyData = Uint8List(
        transcript.snapshot().asBytes().length,
      );
      finishedKey.writeVerifyData(
        transcript.snapshot().asBytes(),
        peerVerifyData,
      );
      final verified = verifyTranscriptBoundFinished(
        transcript,
        finishedKey,
        peerVerifyData,
      );
      expect(verified.snapshot, transcript.snapshot());
    });
  });
}
