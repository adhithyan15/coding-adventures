/// Edge tests for `tls13_application_traffic_secrets`: every suite,
/// both mismatch directions, storage reuse/aliasing, explicit
/// disposal, and byte-exact `Debug` renderings (the differential
/// re-verifies the full spellings against the reference binary).
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_application_traffic_secrets/tls13_application_traffic_secrets.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_hkdf_label/tls13_hkdf_label.dart';
import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:test/test.dart';

SelectedCipherSuite _selected(CipherSuite suite) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(4096));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

TranscriptHash _snapshot(
  SelectedCipherSuite suite,
  List<int> before,
  List<int> after,
) {
  final pending = PendingTls13Transcript(
    TranscriptPolicy(before.length + after.length + 1),
  );
  pending.update(Uint8List.fromList(before));
  final transcript = pending.select(suite);
  transcript.update(Uint8List.fromList(after));
  return transcript.snapshot();
}

ApplicationTrafficSecrets _derive(
  CipherSuite suite,
  List<int> sharedSecret,
  TranscriptHash snapshot,
  ApplicationTrafficSecretStorage storage,
) {
  final baseStorage = BaseSecretStorage(_selected(suite));
  final baseSecrets = deriveEphemeralBaseSecrets(
    Uint8List.fromList(sharedSecret),
    baseStorage,
  );
  return deriveApplicationTrafficSecrets(baseSecrets, snapshot, storage);
}

void main() {
  group('edges', () {
    test('every suite derives exact hash-length secrets', () {
      for (final entry in {
        CipherSuite.tlsAes128GcmSha256: 32,
        CipherSuite.tlsAes256GcmSha384: 48,
        CipherSuite.tlsChacha20Poly1305Sha256: 32,
      }.entries) {
        final suite = _selected(entry.key);
        final snapshot = _snapshot(
          suite,
          'client hello'.codeUnits,
          'server hello'.codeUnits,
        );
        final secrets = _derive(
          entry.key,
          List<int>.filled(entry.value, 0x2a),
          snapshot,
          ApplicationTrafficSecretStorage(suite),
        );
        expect(secrets.selectedSuite, suite);
        expect(secrets.clientSecret.length, entry.value);
        expect(secrets.serverSecret.length, entry.value);
        // Distinct labels must separate the two outputs.
        expect(secrets.clientSecret, isNot(secrets.serverSecret));
      }
    });

    test('outputs equal independent Derive-Secret calls', () {
      for (final suite in CipherSuite.values) {
        final selectedSuite = _selected(suite);
        final snapshot = _snapshot(
          selectedSuite,
          [0x01, 0x02],
          [0x03, 0x04, 0x05],
        );
        final hashLength =
            selectedSuite.parameters.hkdfHash == HkdfHash.sha384 ? 48 : 32;
        final baseStorage = BaseSecretStorage(selectedSuite);
        final baseSecrets = deriveEphemeralBaseSecrets(
          Uint8List.fromList(List<int>.filled(32, 0x07)),
          baseStorage,
        );
        final secrets = deriveApplicationTrafficSecrets(
          baseSecrets,
          snapshot,
          ApplicationTrafficSecretStorage(selectedSuite),
        );

        final fixedHash = selectedSuite.parameters.hkdfHash == HkdfHash.sha384
            ? FixedHkdfHash.sha384
            : FixedHkdfHash.sha256;
        final prk = HkdfPrk.importExact(
          fixedHash,
          baseSecrets.masterSecret,
        );
        final expectedClient = Uint8List(hashLength);
        final expectedServer = Uint8List(hashLength);
        deriveSecretFromTranscriptHashFixed(
          prk,
          Uint8List.fromList('c ap traffic'.codeUnits),
          snapshot.asBytes(),
          expectedClient,
        );
        deriveSecretFromTranscriptHashFixed(
          prk,
          Uint8List.fromList('s ap traffic'.codeUnits),
          snapshot.asBytes(),
          expectedServer,
        );
        expect(secrets.clientSecret, expectedClient);
        expect(secrets.serverSecret, expectedServer);
      }
    });

    test('suite mismatch fires in both directions', () {
      final pairs = [
        (
          CipherSuite.tlsAes128GcmSha256,
          CipherSuite.tlsChacha20Poly1305Sha256,
        ),
        (
          CipherSuite.tlsAes256GcmSha384,
          CipherSuite.tlsAes128GcmSha256,
        ),
      ];
      for (final (base, output) in pairs) {
        final snapshot = _snapshot(_selected(base), [1], [2]);
        try {
          _derive(
            base,
            List<int>.filled(32, 0x11),
            snapshot,
            ApplicationTrafficSecretStorage(_selected(output)),
          );
          fail('expected an error');
        } on ApplicationTrafficSecretError catch (error) {
          expect(error, ApplicationTrafficSecretError.cipherSuiteMismatch);
        }
      }
    });

    test('hash mismatch fires in both directions', () {
      final cases = [
        // 128-bit suite fed a SHA-384 snapshot.
        CipherSuite.tlsAes128GcmSha256,
        // Chacha suite fed a SHA-384 snapshot.
        CipherSuite.tlsChacha20Poly1305Sha256,
      ];
      for (final suite in cases) {
        final wrongHash = _snapshot(
          _selected(CipherSuite.tlsAes256GcmSha384),
          [1],
          [2],
        );
        try {
          _derive(
            suite,
            List<int>.filled(32, 0x11),
            wrongHash,
            ApplicationTrafficSecretStorage(_selected(suite)),
          );
          fail('expected an error');
        } on ApplicationTrafficSecretError catch (error) {
          expect(error, ApplicationTrafficSecretError.transcriptHashMismatch);
        }
      }
      // 384-bit suite fed a SHA-256 snapshot.
      final wrongHash = _snapshot(
        _selected(CipherSuite.tlsAes128GcmSha256),
        [1],
        [2],
      );
      try {
        _derive(
          CipherSuite.tlsAes256GcmSha384,
          List<int>.filled(48, 0x11),
          wrongHash,
          ApplicationTrafficSecretStorage(
            _selected(CipherSuite.tlsAes256GcmSha384),
          ),
        );
        fail('expected an error');
      } on ApplicationTrafficSecretError catch (error) {
        expect(error, ApplicationTrafficSecretError.transcriptHashMismatch);
      }
    });

    test('empty handshake derives over the empty digest', () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256);
      final pending = PendingTls13Transcript(TranscriptPolicy(1));
      final snapshot = pending.select(suite).snapshot();
      final secrets = _derive(
        CipherSuite.tlsAes128GcmSha256,
        List<int>.filled(32, 0x11),
        snapshot,
        ApplicationTrafficSecretStorage(suite),
      );
      expect(secrets.clientSecret.length, 32);
      expect(secrets.serverSecret.length, 32);
    });

    test('reusing storage replaces; old views alias the new bytes', () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256);
      final storage = ApplicationTrafficSecretStorage(suite);
      final snapshot = _snapshot(suite, [1], [2]);
      final first = _derive(
        CipherSuite.tlsAes128GcmSha256,
        List<int>.filled(32, 0x11),
        snapshot,
        storage,
      );
      final before = Uint8List.fromList(first.clientSecret);
      final second = _derive(
        CipherSuite.tlsAes128GcmSha256,
        List<int>.filled(32, 0x22),
        snapshot,
        storage,
      );
      expect(second.clientSecret, isNot(before));
      // The retained view aliases storage: it reads the new bytes.
      expect(first.clientSecret, second.clientSecret);
      expect(first.serverSecret, second.serverSecret);
    });

    test('dispose wipes retained views', () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256);
      final storage = ApplicationTrafficSecretStorage(suite);
      final secrets = _derive(
        CipherSuite.tlsAes128GcmSha256,
        List<int>.filled(32, 0x11),
        _snapshot(suite, [1], [2]),
        storage,
      );
      expect(secrets.clientSecret.any((byte) => byte != 0), isTrue);
      storage.dispose();
      expect(secrets.clientSecret.every((byte) => byte == 0), isTrue);
      expect(secrets.serverSecret.every((byte) => byte == 0), isTrue);
      // Disposal is idempotent and storage stays reusable.
      storage.dispose();
      final retry = _derive(
        CipherSuite.tlsAes128GcmSha256,
        List<int>.filled(32, 0x11),
        _snapshot(suite, [1], [2]),
        storage,
      );
      expect(retry.clientSecret, secrets.clientSecret);
    });

    test('debug renderings are byte-exact and payload-free', () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256);
      final storage = ApplicationTrafficSecretStorage(suite);
      expect(
        '$storage',
        'ApplicationTrafficSecretStorage { '
            'suite: TlsAes128GcmSha256, '
            'application_traffic_secrets: "[REDACTED]", .. }',
      );
      expect(storage.selectedSuite, suite);
      final secrets = _derive(
        CipherSuite.tlsAes128GcmSha256,
        List<int>.filled(32, 0x11),
        _snapshot(suite, [1], [2]),
        storage,
      );
      final debug = '$secrets';
      expect(
        debug,
        'ApplicationTrafficSecrets { '
        'suite: TlsAes128GcmSha256, hash: Sha256, secret_length: 32, .. }',
      );
      for (var byte = 0; byte < 256; byte += 1) {
        // No raw secret byte string can leak: the rendering
        // carries only public suite policy.
        expect(debug.contains(String.fromCharCode(byte) * 4), isFalse);
      }

      // Render every remaining suite/hash spelling so the
      // exhaustive switches stay covered: the differential
      // re-verifies each full string against the reference.
      final sha384Storage = ApplicationTrafficSecretStorage(
        _selected(CipherSuite.tlsAes256GcmSha384),
      );
      expect(
        '$sha384Storage',
        'ApplicationTrafficSecretStorage { '
            'suite: TlsAes256GcmSha384, '
            'application_traffic_secrets: "[REDACTED]", .. }',
      );
      final sha384Secrets = _derive(
        CipherSuite.tlsAes256GcmSha384,
        List<int>.filled(48, 0x11),
        _snapshot(_selected(CipherSuite.tlsAes256GcmSha384), [1], [2]),
        sha384Storage,
      );
      expect(
        '$sha384Secrets',
        'ApplicationTrafficSecrets { '
            'suite: TlsAes256GcmSha384, hash: Sha384, secret_length: 48, .. }',
      );
      final chachaStorage = ApplicationTrafficSecretStorage(
        _selected(CipherSuite.tlsChacha20Poly1305Sha256),
      );
      expect(
        '$chachaStorage',
        'ApplicationTrafficSecretStorage { '
            'suite: TlsChacha20Poly1305Sha256, '
            'application_traffic_secrets: "[REDACTED]", .. }',
      );
      final chachaSecrets = _derive(
        CipherSuite.tlsChacha20Poly1305Sha256,
        List<int>.filled(32, 0x11),
        _snapshot(
          _selected(CipherSuite.tlsChacha20Poly1305Sha256),
          [1],
          [2],
        ),
        chachaStorage,
      );
      expect(
        '$chachaSecrets',
        'ApplicationTrafficSecrets { '
            'suite: TlsChacha20Poly1305Sha256, '
            'hash: Sha256, secret_length: 32, .. }',
      );
    });

    test('error kinds carry reference Debug spellings', () {
      expect(
        ApplicationTrafficSecretError.cipherSuiteMismatch.debugName,
        'CipherSuiteMismatch',
      );
      expect(
        ApplicationTrafficSecretError.transcriptHashMismatch.debugName,
        'TranscriptHashMismatch',
      );
      expect(
        ApplicationTrafficSecretError.unsupportedParameters.debugName,
        'UnsupportedParameters',
      );
      expect(
        ApplicationTrafficSecretError.derivationFailed.debugName,
        'DerivationFailed',
      );
      expect(maxApplicationTrafficSecretLength, 48);
    });
  });
}
