/// Behavioral mirrors of the Rust `tls13_application_traffic_secrets`
/// test suite: each `test` below matches one `#[test]` in
/// `tests/tls13_application_traffic_secrets.rs` plus the one
/// inline storage test. Hex vectors are decoded at runtime;
/// every literal below was extracted programmatically from
/// the reference source and byte-verified against it.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_application_traffic_secrets/tls13_application_traffic_secrets.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_hkdf_label/tls13_hkdf_label.dart';
import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:test/test.dart';

const String kClientHello =
    '010000c00303cb34ecb1e78163ba1c38c6dacb196a6dffa21a8d9912ec18a2ef'
    '6283024dece7000006130113031302010000910000000b000900000673657276'
    '6572ff01000100000a00140012001d0017001800190100010101020103010400'
    '230000003300260024001d002099381de560e4bd43d23d8e435a7dbafeb3c06e'
    '51c13cae4d5413691e529aaf2c002b0003020304000d0020001e040305030603'
    '020308040805080604010501060102010402050206020202002d00020101001c'
    '00024001';

const String kServerHello =
    '020000560303a6af06a4121860dc5e6e60249cd34c95930c8ac5cb1434dac155'
    '772ed3e2692800130100002e00330024001d0020c9828876112095fe66762bdb'
    'f7c672e156d6cc253b833df1dd69b1b04e751f0f002b00020304';

const String kSnapshot =
    '860c06edc07858ee8e78f0e7428c58edd6b43f2ca3e6e95f02ed063cf0e1cad8';

const String kShared =
    '8bd4054fb55b9d63fdfbacf9f04b9f0d35e6d63f537563efd46272900f89492d';

const String kMaster =
    '18df06843d13a08bf2a449844c5f8a478001bc4d4c627984d5a41da8d0402919';

const String kClient =
    'cebdb0d035de515df8ba6fae09b0e6f30e05b17ad736ea0192073223d8bb9412';

const String kServer =
    'dfdbf04c95b044e5881cbc1bd6f6e4ca711f02833189376a33ada7260229296f';

Uint8List _hex(String hex) {
  final bytes = <int>[];
  for (var i = 0; i < hex.length; i += 2) {
    bytes.add(int.parse(hex.substring(i, i + 2), radix: 16));
  }
  return Uint8List.fromList(bytes);
}

SelectedCipherSuite _selected(CipherSuite suite) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(4096));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

TranscriptHash _transcriptHash(
  SelectedCipherSuite selectedSuite,
  Uint8List beforeSelection,
  Uint8List afterSelection,
) {
  final maximum = beforeSelection.length + afterSelection.length;
  final pending = PendingTls13Transcript(TranscriptPolicy(maximum));
  pending.update(beforeSelection);
  final transcript = pending.select(selectedSuite);
  transcript.update(afterSelection);
  return transcript.snapshot();
}

void main() {
  group('mirrors', () {
    test('matches independently generated sha256 application traffic vector',
        () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256);
      final clientHello = _hex(kClientHello);
      final serverHello = _hex(kServerHello);
      expect(clientHello.length, 196);
      expect(serverHello.length, 90);

      final snapshot = _transcriptHash(suite, clientHello, serverHello);
      expect(snapshot.asBytes(), _hex(kSnapshot));

      final sharedSecret = _hex(kShared);
      final baseStorage = BaseSecretStorage(suite);
      final baseSecrets = deriveEphemeralBaseSecrets(sharedSecret, baseStorage);
      expect(baseSecrets.masterSecret, _hex(kMaster));
      final output = ApplicationTrafficSecretStorage(suite);

      final secrets = deriveApplicationTrafficSecrets(
        baseSecrets,
        snapshot,
        output,
      );

      expect(secrets.selectedSuite, suite);
      expect(secrets.clientSecret, _hex(kClient));
      expect(secrets.serverSecret, _hex(kServer));

      final debug = '$secrets';
      expect(debug.contains('TlsAes128GcmSha256'), isTrue);
      expect(debug.contains('secret_length: 32'), isTrue);
      expect(debug.contains('cebdb0d0'), isFalse);
    });

    test('routes sha384 through the selected suite', () {
      final suite = _selected(CipherSuite.tlsAes256GcmSha384);
      final snapshot = _transcriptHash(
        suite,
        Uint8List.fromList('client hello'.codeUnits),
        Uint8List.fromList('server hello'.codeUnits),
      );
      final baseStorage = BaseSecretStorage(suite);
      final baseSecrets = deriveEphemeralBaseSecrets(
        Uint8List.fromList(List<int>.filled(48, 0x42)),
        baseStorage,
      );
      final output = ApplicationTrafficSecretStorage(suite);

      final secrets = deriveApplicationTrafficSecrets(
        baseSecrets,
        snapshot,
        output,
      );

      expect(secrets.clientSecret.length, 48);
      expect(secrets.serverSecret.length, 48);

      final prk = HkdfPrk.importExact(
        FixedHkdfHash.sha384,
        baseSecrets.masterSecret,
      );
      final expectedClient = Uint8List(48);
      final expectedServer = Uint8List(48);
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
    });

    test('rejects suite mismatch before derivation', () {
      final baseSuite = _selected(CipherSuite.tlsAes128GcmSha256);
      final outputSuite = _selected(CipherSuite.tlsChacha20Poly1305Sha256);
      final snapshot = _transcriptHash(
        baseSuite,
        Uint8List.fromList('client'.codeUnits),
        Uint8List.fromList('server'.codeUnits),
      );
      final baseStorage = BaseSecretStorage(baseSuite);
      final baseSecrets = deriveEphemeralBaseSecrets(
        Uint8List.fromList(List<int>.filled(32, 0x11)),
        baseStorage,
      );
      final output = ApplicationTrafficSecretStorage(outputSuite);

      try {
        deriveApplicationTrafficSecrets(baseSecrets, snapshot, output);
        fail('expected an error');
      } on ApplicationTrafficSecretError catch (error) {
        expect(error, ApplicationTrafficSecretError.cipherSuiteMismatch);
      }
    });

    test('rejects transcript hash mismatch before derivation', () {
      final suite = _selected(CipherSuite.tlsAes128GcmSha256);
      final sha384Suite = _selected(CipherSuite.tlsAes256GcmSha384);
      final snapshot = _transcriptHash(
        sha384Suite,
        Uint8List.fromList('client'.codeUnits),
        Uint8List.fromList('server'.codeUnits),
      );
      expect(snapshot.algorithm, HkdfHash.sha384);
      final baseStorage = BaseSecretStorage(suite);
      final baseSecrets = deriveEphemeralBaseSecrets(
        Uint8List.fromList(List<int>.filled(32, 0x11)),
        baseStorage,
      );
      final output = ApplicationTrafficSecretStorage(suite);

      try {
        deriveApplicationTrafficSecrets(baseSecrets, snapshot, output);
        fail('expected an error');
      } on ApplicationTrafficSecretError catch (error) {
        expect(error, ApplicationTrafficSecretError.transcriptHashMismatch);
      }
    });

    test('errors and storage debug are payload free', () {
      expect(
        '${ApplicationTrafficSecretError.cipherSuiteMismatch}',
        'TLS 1.3 cipher suite does not match caller storage',
      );
      expect(
        '${ApplicationTrafficSecretError.transcriptHashMismatch}',
        'TLS 1.3 transcript hash does not match the selected cipher suite',
      );
      expect(
        '${ApplicationTrafficSecretError.unsupportedParameters}',
        'TLS 1.3 cipher-suite parameters exceed reviewed bounds',
      );
      expect(
        '${ApplicationTrafficSecretError.derivationFailed}',
        'TLS 1.3 application traffic-secret derivation failed',
      );

      final storage = ApplicationTrafficSecretStorage(
        _selected(CipherSuite.tlsAes128GcmSha256),
      );
      final debug = '$storage';
      expect(debug.contains('[REDACTED]'), isTrue);
      expect(debug.contains('client_secret'), isFalse);
      expect(debug.contains('server_secret'), isFalse);
    });

    test('validation failure clears prior storage', () {
      final baseSuite = _selected(CipherSuite.tlsAes128GcmSha256);
      final sha384Suite = _selected(CipherSuite.tlsAes256GcmSha384);
      final baseStorage = BaseSecretStorage(baseSuite);
      final baseSecrets = deriveEphemeralBaseSecrets(
        Uint8List.fromList(List<int>.filled(32, 0x44)),
        baseStorage,
      );
      final pending = PendingTls13Transcript(TranscriptPolicy(16));
      final snapshot = pending.select(baseSuite).snapshot();
      final output = ApplicationTrafficSecretStorage(baseSuite);
      final first = deriveApplicationTrafficSecrets(
        baseSecrets,
        snapshot,
        output,
      );
      expect(first.clientSecret.any((byte) => byte != 0), isTrue);

      // A hash mismatch fails after the wipe: the retained
      // views observe cleared storage directly.
      final wrongHash = PendingTls13Transcript(TranscriptPolicy(16))
          .select(sha384Suite)
          .snapshot();
      try {
        deriveApplicationTrafficSecrets(baseSecrets, wrongHash, output);
        fail('expected an error');
      } on ApplicationTrafficSecretError catch (error) {
        expect(error, ApplicationTrafficSecretError.transcriptHashMismatch);
      }
      expect(first.clientSecret.every((byte) => byte == 0), isTrue);
      expect(first.serverSecret.every((byte) => byte == 0), isTrue);
    });
  });
}
