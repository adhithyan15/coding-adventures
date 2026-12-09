/// README example test for
/// `coding_adventures_tls13_certificate_verify_transcript_binding`:
/// the documented bind-and-hash snippet runs end to end.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_certificate_verify_input/tls13_certificate_verify_input.dart';
import 'package:coding_adventures_tls13_certificate_verify_transcript_binding/tls13_certificate_verify_transcript_binding.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_signature_scheme_policy/tls13_signature_scheme_policy.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('README snippet binds and hashes', () {
      final entry = CipherSuitePolicyEntry(
        CipherSuite.tlsAes128GcmSha256,
        BigInt.from(1024),
      );
      final suite = CipherSuitePolicy([entry]).select(0x1301);
      final pending = PendingTls13Transcript(TranscriptPolicy(64));
      pending.update(Uint8List.fromList([1, 2, 3]));
      final transcript = pending.select(suite);
      final signedInputOutput = Uint8List(maximumInputLength);
      final bound = bindCertificateVerifyTranscript(
        transcript,
        CertificateVerifyRole.server,
        signedInputOutput,
      );
      final authorizedScheme = SignatureSchemePolicy(
        [SignatureScheme.rsaPssRsaeSha256],
      ).select(SignatureScheme.rsaPssRsaeSha256.wireId);
      final hashed = hashTranscriptBoundCertificateVerifyInput(
        authorizedScheme,
        bound,
      );
      expect(identical(hashed.boundInput, bound), isTrue);
      expect(hashed.hashedInput.digest().asBytes.length, 32);
    });
  });
}
