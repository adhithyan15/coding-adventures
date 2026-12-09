/// Behavioral mirrors of the Rust `tls13_finished_transcript_binding`
/// unit suite: each `test` below matches one `#[test]` in the crate's
/// `src/lib.rs`, plus a source-hygiene guard proving the port binds
/// only snapshots to keys.
library;

import 'dart:io';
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
  group('mirrors', () {
    test('binds sha256 finished to the exact transcript snapshot', () {
      final suite = _selectedSuite(CipherSuite.tlsAes128GcmSha256);
      final transcript = _selectedTranscript(
        suite,
        'ordered handshake bytes'.codeUnits,
      );

      final key = _finishedKey(suite, FinishedRole.server);
      final verifyData = _validVerifyData(key, transcript);
      final verified = verifyTranscriptBoundFinished(
        transcript,
        key,
        verifyData,
      );

      expect(identical(verified.transcript, transcript), isTrue);
      expect(verified.snapshot, transcript.snapshot());
      expect(verified.verification.selectedSuite, suite);
      expect(verified.verification.role, FinishedRole.server);
      expect(
        verified.verification.transcriptHash,
        transcript.snapshot().asBytes(),
      );
      expect('$verified', 'VerifiedTranscriptBoundFinished');
    });

    test('binds sha384 finished to the exact transcript snapshot', () {
      final suite = _selectedSuite(CipherSuite.tlsAes256GcmSha384);
      final transcript = _selectedTranscript(
        suite,
        'sha384 handshake bytes'.codeUnits,
      );

      final key = _finishedKey(suite, FinishedRole.client);
      final verifyData = _validVerifyData(key, transcript);
      final verified = verifyTranscriptBoundFinished(
        transcript,
        key,
        verifyData,
      );

      expect(verified.snapshot.algorithm, HkdfHash.sha384);
      expect(verified.verification.role, FinishedRole.client);
      expect(verified.verification.transcriptHash.length, 48);
    });

    test('suite substitution fails before peer length processing', () {
      final transcriptSuite = _selectedSuite(CipherSuite.tlsAes128GcmSha256);
      final keySuite = _selectedSuite(CipherSuite.tlsChacha20Poly1305Sha256);
      final transcript = _selectedTranscript(
        transcriptSuite,
        'same hash, different suite'.codeUnits,
      );

      final key = _finishedKey(keySuite, FinishedRole.server);
      try {
        verifyTranscriptBoundFinished(transcript, key, Uint8List(0));
        fail('expected an error');
      } on TranscriptBoundFinishedError catch (error) {
        expect(
          error.kind,
          TranscriptBoundFinishedErrorKind.cipherSuiteMismatch,
        );
      }
    });

    test('peer length and verify data failures are stable and redacted', () {
      final suite = _selectedSuite(CipherSuite.tlsAes128GcmSha256);
      final transcript = _selectedTranscript(
        suite,
        'sensitive peer transcript'.codeUnits,
      );

      final key = _finishedKey(suite, FinishedRole.server);
      try {
        verifyTranscriptBoundFinished(
          transcript,
          key,
          Uint8List(31),
        );
        fail('expected an error');
      } on TranscriptBoundFinishedError catch (error) {
        expect(
          error.kind,
          TranscriptBoundFinishedErrorKind.peerVerifyDataLengthMismatch,
        );
      }

      final verifyData = _validVerifyData(key, transcript);
      verifyData[0] ^= 1;
      try {
        verifyTranscriptBoundFinished(transcript, key, verifyData);
        fail('expected an error');
      } on TranscriptBoundFinishedError catch (error) {
        expect(
          error.kind,
          TranscriptBoundFinishedErrorKind.verifyDataMismatch,
        );
        expect(
          '$error',
          'TLS 1.3 transcript-bound Finished error VerifyDataMismatch',
        );
        // Dart carries the `Display` text (single rendering
        // channel); the struct-`Debug` form is pinned by the
        // differential's driver-side reconstruction instead.
        expect('$error'.contains('sensitive'), isFalse);
      }
    });

    test('evidence surface is nominal and non copyable', () {
      // NOTE: the reference pins `type_name` paths; the port pins
      // the runtime type names of live evidence instead.
      final suite = _selectedSuite(CipherSuite.tlsAes128GcmSha256);
      final pending = PendingTls13Transcript(TranscriptPolicy(64));
      pending.update(Uint8List.fromList([1, 2, 3]));
      final transcript = pending.select(suite);
      final prk = HkdfPrk.importExact(
        FixedHkdfHash.sha256,
        List<int>.filled(32, 0x11),
      );
      final key = deriveFinishedKey(
        prk,
        FinishedKeyStorage(suite, FinishedRole.server),
      );
      final data = Uint8List(32);
      key.writeVerifyData(transcript.snapshot().asBytes(), data);
      final borrowed = verifyTranscriptBoundFinished(
        transcript,
        key,
        Uint8List.fromList(data),
      );
      final owned = verifyOwnedTranscriptBoundFinished(
        transcript,
        key,
        Uint8List.fromList(data),
      );
      expect(
        borrowed.runtimeType.toString(),
        'VerifiedTranscriptBoundFinished',
      );
      expect(
        owned.runtimeType.toString(),
        'OwnedVerifiedTranscriptBoundFinished',
      );
    });

    test('consuming verification owns the exact transcript and verdict', () {
      final suite = _selectedSuite(CipherSuite.tlsAes128GcmSha256);
      final transcript = _selectedTranscript(
        suite,
        'owned ordered handshake bytes'.codeUnits,
      );
      final expectedSnapshot = transcript.snapshot();
      final expectedObservedBytes = transcript.observedBytes;

      final key = _finishedKey(suite, FinishedRole.server);
      final verifyData = _validVerifyData(key, transcript);
      final verified = verifyOwnedTranscriptBoundFinished(
        transcript,
        key,
        verifyData,
      );

      expect(verified.transcript.selectedSuite, suite);
      expect(
        verified.transcript.observedBytes,
        expectedObservedBytes,
      );
      expect(verified.transcript.snapshot(), expectedSnapshot);
      expect(verified.snapshot, expectedSnapshot);
      expect(verified.verification.selectedSuite, suite);
      expect(verified.verification.role, FinishedRole.server);
      expect(
        verified.verification.transcriptHash,
        expectedSnapshot.asBytes(),
      );
      expect('$verified', 'OwnedVerifiedTranscriptBoundFinished');
    });

    test('consuming verification preserves redacted failure categories', () {
      final transcriptSuite = _selectedSuite(CipherSuite.tlsAes128GcmSha256);
      final keySuite = _selectedSuite(CipherSuite.tlsChacha20Poly1305Sha256);
      final transcript = _selectedTranscript(
        transcriptSuite,
        'consumed mismatch transcript'.codeUnits,
      );

      final key = _finishedKey(keySuite, FinishedRole.server);
      try {
        verifyOwnedTranscriptBoundFinished(transcript, key, Uint8List(0));
        fail('expected an error');
      } on TranscriptBoundFinishedError catch (error) {
        expect(
          error.kind,
          TranscriptBoundFinishedErrorKind.cipherSuiteMismatch,
        );
        expect('$error'.contains('consumed'), isFalse);
      }
    });

    test('source binds only snapshots to keys', () {
      final source = File(
        'lib/src/tls13_finished_transcript_binding.dart',
      ).readAsStringSync();
      expect(source.contains('verifyTranscriptBoundFinished'), isTrue);
      expect(source.contains('verifyOwnedTranscriptBoundFinished'), isTrue);
      for (final forbidden in [
        'transcript(',
        'selectSuite(',
        'parseHandshake',
        'x509',
        'certificate(',
        'decrypt(',
        'sign(',
      ]) {
        expect(
          source.contains(forbidden),
          isFalse,
          reason: 'forbidden: $forbidden',
        );
      }
    });
  });
}
