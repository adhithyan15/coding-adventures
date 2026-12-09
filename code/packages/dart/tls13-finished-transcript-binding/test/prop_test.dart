/// Property tests for
/// `coding_adventures_tls13_finished_transcript_binding`,
/// using the in-lane `pbt` package: the outcome model over
/// suites, roles, and peer-data shapes. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_finished/tls13_finished.dart';
import 'package:coding_adventures_tls13_finished_transcript_binding/tls13_finished_transcript_binding.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

SelectedCipherSuite _selectedSuite(CipherSuite suite) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(1024));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

void main() {
  group('properties', () {
    test('outcome model over suites roles and peer data', () {
      // (transcript suite, key suite, role, transcript length,
      // peer-data shape).
      final gen = Gen.tuple2(
        Gen.tuple3(
          Gen.integer(_b(0), _b(2)),
          Gen.integer(_b(0), _b(2)),
          Gen.integer(_b(0), _b(1)),
        ),
        Gen.tuple2(
          Gen.integer(_b(0), _b(16)),
          Gen.integer(_b(0), _b(3)),
        ),
      );
      const suites = [
        CipherSuite.tlsAes128GcmSha256,
        CipherSuite.tlsAes256GcmSha384,
        CipherSuite.tlsChacha20Poly1305Sha256,
      ];
      _check(
        'outcomes',
        checkProperty<((BigInt, BigInt, BigInt), (BigInt, BigInt))>(
          _b(15701),
          PbtOptions(numTests: 300, seed: _b(15701)),
          (rng) => gen.sample(rng),
          (t) {
            final transcriptSuite = _selectedSuite(suites[t.$1.$1.toInt()]);
            final keySuite = _selectedSuite(suites[t.$1.$2.toInt()]);
            final role = t.$1.$3.toInt() == 0
                ? FinishedRole.client
                : FinishedRole.server;
            final transcriptLength = t.$2.$1.toInt();
            final peerShape = t.$2.$2.toInt();
            final transcriptBytes = Uint8List.fromList(
              List<int>.generate(transcriptLength, (i) => (i * 3 + 1) & 0xff),
            );
            final pending = PendingTls13Transcript(TranscriptPolicy(1024));
            pending.update(transcriptBytes);
            final transcript = pending.select(transcriptSuite);
            // NOTE: the PRK follows the KEY suite (keys are
            // derived under their own suite); a cross-suite key
            // still derives, then fails the binding check.
            final prk = keySuite.parameters.hkdfHash == HkdfHash.sha256
                ? HkdfPrk.importExact(
                    FixedHkdfHash.sha256,
                    List<int>.filled(32, 0x11),
                  )
                : HkdfPrk.importExact(
                    FixedHkdfHash.sha384,
                    List<int>.filled(48, 0x22),
                  );
            final key = deriveFinishedKey(
              prk,
              FinishedKeyStorage(keySuite, role),
            );
            final hashLength = transcript.snapshot().asBytes().length;
            final peerData = switch (peerShape) {
              0 => () {
                  final valid = Uint8List(
                    keySuite.parameters.hkdfHash.outputLength,
                  );
                  // Valid only when the suites match; otherwise
                  // this is just well-formed hostile bytes.
                  if (transcriptSuite == keySuite) {
                    key.writeVerifyData(
                      transcript.snapshot().asBytes(),
                      valid,
                    );
                  }
                  return valid;
                }(),
              1 => Uint8List(hashLength > 0 ? hashLength - 1 : 0),
              2 => Uint8List(hashLength + 1),
              _ => Uint8List.fromList(
                  List<int>.generate(hashLength, (i) => (i * 11 + 7) & 0xff),
                ),
            };
            try {
              final verified = verifyTranscriptBoundFinished(
                transcript,
                key,
                peerData,
              );
              if (transcriptSuite != keySuite || peerShape != 0) {
                return false;
              }
              return verified.snapshot == transcript.snapshot() &&
                  verified.verification.role == role &&
                  verified.verification.selectedSuite == keySuite;
            } on TranscriptBoundFinishedError catch (error) {
              if (transcriptSuite != keySuite) {
                return error.kind ==
                    TranscriptBoundFinishedErrorKind.cipherSuiteMismatch;
              }
              if (peerShape == 1 || peerShape == 2) {
                return error.kind ==
                    TranscriptBoundFinishedErrorKind
                        .peerVerifyDataLengthMismatch;
              }
              if (peerShape == 3) {
                // Random bytes could theoretically verify (2^-256);
                // the suite accepts that cryptographic non-claim by
                // asserting rejection: a flake here is a break.
                return error.kind ==
                    TranscriptBoundFinishedErrorKind.verifyDataMismatch;
              }
              return false;
            }
          },
        ),
      );
    });
  });
}
