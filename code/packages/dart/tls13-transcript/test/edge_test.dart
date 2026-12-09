/// Edge tests for `coding_adventures_tls13_transcript`:
/// exact renderings, equality, policy boundaries, move
/// emulation, and counter edges.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:test/test.dart';

SelectedCipherSuite _selectedSuite(CipherSuite suite) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(1024));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

void main() {
  group('edges', () {
    test('errors render every stable spelling', () {
      final cases = <TranscriptErrorKind, String>{
        TranscriptErrorKind.transcriptLimitOutOfRange:
            'TranscriptLimitOutOfRange',
        TranscriptErrorKind.transcriptLimitExceeded: 'TranscriptLimitExceeded',
        TranscriptErrorKind.hashMessageTooLong: 'HashMessageTooLong',
        TranscriptErrorKind.helloRetryRequestAlreadyApplied:
            'HelloRetryRequestAlreadyApplied',
      };
      cases.forEach((kind, debug) {
        expect(kind.debugName, debug);
        expect(
          '${TranscriptError(kind)}',
          'TLS 1.3 transcript error $debug',
        );
      });
    });

    test('policies and hashes compare by value', () {
      expect(TranscriptPolicy(16), TranscriptPolicy(16));
      expect(
        TranscriptPolicy(16).hashCode,
        TranscriptPolicy(16).hashCode,
      );
      expect(TranscriptPolicy(16) == TranscriptPolicy(17), isFalse);
      expect(TranscriptPolicy(16) == 'not a policy', isFalse);
      expect(
        '${TranscriptPolicy(16)}',
        'TranscriptPolicy { maximum_observed_bytes: 16 }',
      );

      TranscriptHash snapshot(List<int> bytes, CipherSuite suite) {
        final pending = PendingTls13Transcript(TranscriptPolicy(64));
        pending.update(Uint8List.fromList(bytes));
        return pending.select(_selectedSuite(suite)).snapshot();
      }

      final hashA = snapshot([1, 2, 3], CipherSuite.tlsAes128GcmSha256);
      final hashB = snapshot([1, 2, 3], CipherSuite.tlsAes128GcmSha256);
      expect(hashA, hashB);
      expect(hashA.hashCode, hashB.hashCode);
      expect(hashA, hashA);
      expect(
        hashA == snapshot([1, 2, 4], CipherSuite.tlsAes128GcmSha256),
        isFalse,
      );
      expect(
        hashA == snapshot([1, 2, 3], CipherSuite.tlsAes256GcmSha384),
        isFalse,
      );
      expect(hashA == 'not a hash', isFalse);
      expect(hashA.algorithm, HkdfHash.sha256);
      expect(hashA.asBytes().length, 32);
      // The derived `Debug` prints the full padded array.
      expect(
        '$hashA',
        startsWith('TranscriptHash { algorithm: Sha256, bytes: ['),
      );
      expect('$hashA', endsWith('], length: 32 }'));
      final hash384 = snapshot([1], CipherSuite.tlsAes256GcmSha384);
      expect(hash384.algorithm, HkdfHash.sha384);
      expect(hash384.asBytes().length, 48);
      expect('$hash384', endsWith('], length: 48 }'));

      const error =
          TranscriptError(TranscriptErrorKind.transcriptLimitExceeded);
      expect(
        error,
        const TranscriptError(TranscriptErrorKind.transcriptLimitExceeded),
      );
      expect(
        error.hashCode,
        const TranscriptError(TranscriptErrorKind.transcriptLimitExceeded)
            .hashCode,
      );
      expect(
        error ==
            const TranscriptError(
              TranscriptErrorKind.transcriptLimitOutOfRange,
            ),
        isFalse,
      );
      expect(error == 'not an error', isFalse);
    });

    test('policy boundaries admit 1 and reject negatives and huge', () {
      expect(TranscriptPolicy(1).maximumObservedBytes, 1);
      expect(tls13MaxTranscriptBytes, 2305843009213693951);
      for (final bad in [-1, -(1 << 40), (1 << 62), (1 << 63) - 1]) {
        try {
          TranscriptPolicy(bad);
          fail('expected an error');
        } on TranscriptError catch (error) {
          expect(
            error.kind,
            TranscriptErrorKind.transcriptLimitOutOfRange,
          );
        }
      }
    });

    test('selection consumes the pending transcript', () {
      final policy = TranscriptPolicy(64);
      final pending = PendingTls13Transcript(policy);
      pending.update(Uint8List.fromList([1, 2, 3]));
      final selected = pending.select(
        _selectedSuite(CipherSuite.tlsAes128GcmSha256),
      );
      expect(selected.observedBytes, 3);
      expect(selected.policy, policy);
      // Dart cannot move values: reuse after selection throws
      // loudly instead of silently forking hash states.
      try {
        pending.update(Uint8List.fromList([4]));
        fail('expected an error');
      } on StateError {
        // Expected.
      }
      try {
        pending.select(_selectedSuite(CipherSuite.tlsAes128GcmSha256));
        fail('expected an error');
      } on StateError {
        // Expected.
      }
      // Pure reads still work.
      expect(pending.observedBytes, 3);
    });

    test('empty updates and exact limits behave', () {
      final pending = PendingTls13Transcript(TranscriptPolicy(2));
      pending.update(Uint8List(0));
      expect(pending.observedBytes, 0);
      pending.update(Uint8List.fromList([1, 2]));
      expect(pending.observedBytes, 2);
      // Empty updates at the exact limit still succeed.
      pending.update(Uint8List(0));
      expect(pending.observedBytes, 2);
      try {
        pending.update(Uint8List.fromList([3]));
        fail('expected an error');
      } on TranscriptError catch (error) {
        expect(error.kind, TranscriptErrorKind.transcriptLimitExceeded);
      }
      expect(pending.observedBytes, 2);
    });
  });
}
