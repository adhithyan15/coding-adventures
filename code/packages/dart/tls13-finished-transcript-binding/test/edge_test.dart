/// Edge tests for
/// `coding_adventures_tls13_finished_transcript_binding`:
/// exact renderings, equality, gate order, and form
/// agreement.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_finished/tls13_finished.dart';
import 'package:coding_adventures_tls13_finished_transcript_binding/tls13_finished_transcript_binding.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:test/test.dart';

SelectedCipherSuite _selectedSuite(CipherSuite suite) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(1024));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

SelectedTls13Transcript _selectedTranscript(
  SelectedCipherSuite suite,
  List<int> bytes,
) {
  final pending = PendingTls13Transcript(TranscriptPolicy(1024));
  pending.update(Uint8List.fromList(bytes));
  return pending.select(suite);
}

FinishedKey _finishedKey(SelectedCipherSuite suite, FinishedRole role) {
  final algorithm = suite.parameters.hkdfHash;
  final prk = algorithm == HkdfHash.sha256
      ? HkdfPrk.importExact(
          FixedHkdfHash.sha256,
          List<int>.filled(32, 0x11),
        )
      : HkdfPrk.importExact(
          FixedHkdfHash.sha384,
          List<int>.filled(48, 0x22),
        );
  final storage = FinishedKeyStorage(suite, role);
  return deriveFinishedKey(prk, storage);
}

Uint8List _validVerifyData(
  FinishedKey key,
  SelectedTls13Transcript transcript,
) {
  final output = Uint8List(transcript.snapshot().asBytes().length);
  key.writeVerifyData(transcript.snapshot().asBytes(), output);
  return output;
}

void main() {
  group('edges', () {
    test('errors render every stable spelling', () {
      final cases = <TranscriptBoundFinishedErrorKind, String>{
        TranscriptBoundFinishedErrorKind.cipherSuiteMismatch:
            'CipherSuiteMismatch',
        TranscriptBoundFinishedErrorKind.hashMismatch: 'HashMismatch',
        TranscriptBoundFinishedErrorKind.peerVerifyDataLengthMismatch:
            'PeerVerifyDataLengthMismatch',
        TranscriptBoundFinishedErrorKind.finishedComputation:
            'FinishedComputation',
        TranscriptBoundFinishedErrorKind.verifyDataMismatch:
            'VerifyDataMismatch',
      };
      cases.forEach((kind, debug) {
        expect(kind.debugName, debug);
        expect(
          '${TranscriptBoundFinishedError(kind)}',
          'TLS 1.3 transcript-bound Finished error $debug',
        );
      });
    });

    test('errors compare by value and evidence is distinct', () {
      const error = TranscriptBoundFinishedError(
        TranscriptBoundFinishedErrorKind.cipherSuiteMismatch,
      );
      expect(
        error,
        const TranscriptBoundFinishedError(
          TranscriptBoundFinishedErrorKind.cipherSuiteMismatch,
        ),
      );
      expect(
        error.hashCode,
        const TranscriptBoundFinishedError(
          TranscriptBoundFinishedErrorKind.cipherSuiteMismatch,
        ).hashCode,
      );
      expect(error, error);
      expect(
        error ==
            const TranscriptBoundFinishedError(
              TranscriptBoundFinishedErrorKind.verifyDataMismatch,
            ),
        isFalse,
      );
      expect(error == 'not an error', isFalse);

      final suite = _selectedSuite(CipherSuite.tlsAes128GcmSha256);
      final transcript = _selectedTranscript(suite, [1, 2, 3]);
      final key = _finishedKey(suite, FinishedRole.server);
      final data = _validVerifyData(key, transcript);
      final first = verifyTranscriptBoundFinished(transcript, key, data);
      final second = verifyTranscriptBoundFinished(
        transcript,
        key,
        Uint8List.fromList(data),
      );
      // Same inputs, equal snapshots, distinct evidence objects.
      expect(first.snapshot, second.snapshot);
      expect(identical(first, second), isFalse);
      expect(first == second, isFalse);
    });

    test('suite mismatch wins over tampered data', () {
      final transcriptSuite = _selectedSuite(CipherSuite.tlsAes128GcmSha256);
      final keySuite = _selectedSuite(CipherSuite.tlsAes256GcmSha384);
      final transcript = _selectedTranscript(transcriptSuite, [1, 2, 3]);
      final key = _finishedKey(keySuite, FinishedRole.server);
      // Wrong length AND wrong suite: the suite gate fires first.
      for (final badData in [Uint8List(0), Uint8List(31), Uint8List(64)]) {
        try {
          verifyTranscriptBoundFinished(transcript, key, badData);
          fail('expected an error');
        } on TranscriptBoundFinishedError catch (error) {
          expect(
            error.kind,
            TranscriptBoundFinishedErrorKind.cipherSuiteMismatch,
          );
        }
        try {
          verifyOwnedTranscriptBoundFinished(transcript, key, badData);
          fail('expected an error');
        } on TranscriptBoundFinishedError catch (error) {
          expect(
            error.kind,
            TranscriptBoundFinishedErrorKind.cipherSuiteMismatch,
          );
        }
      }
    });

    test('owned and borrowing forms agree on every outcome', () {
      final suite = _selectedSuite(CipherSuite.tlsAes256GcmSha384);
      final transcript = _selectedTranscript(suite, [4, 5, 6]);
      final key = _finishedKey(suite, FinishedRole.client);
      final valid = _validVerifyData(key, transcript);

      final borrowed = verifyTranscriptBoundFinished(
        transcript,
        key,
        Uint8List.fromList(valid),
      );
      final owned = verifyOwnedTranscriptBoundFinished(
        transcript,
        key,
        Uint8List.fromList(valid),
      );
      expect(owned.snapshot, borrowed.snapshot);
      expect(
        owned.verification.transcriptHash,
        borrowed.verification.transcriptHash,
      );
      expect(owned.snapshot.algorithm, HkdfHash.sha384);
      expect(owned.verification.role, FinishedRole.client);

      final tampered = Uint8List.fromList(valid)..[0] ^= 1;
      TranscriptBoundFinishedErrorKind borrowKind;
      try {
        verifyTranscriptBoundFinished(transcript, key, tampered);
        fail('expected an error');
      } on TranscriptBoundFinishedError catch (error) {
        borrowKind = error.kind;
      }
      try {
        verifyOwnedTranscriptBoundFinished(
          transcript,
          key,
          Uint8List.fromList(tampered),
        );
        fail('expected an error');
      } on TranscriptBoundFinishedError catch (error) {
        expect(error.kind, borrowKind);
      }
    });
  });
}
