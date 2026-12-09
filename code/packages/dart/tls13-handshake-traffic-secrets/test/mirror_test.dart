/// Behavioral mirrors of the Rust `tls13_handshake_traffic_secrets`
/// test suite: each `test` below matches one `#[test]` in
/// `tests/tls13_handshake_traffic_secrets.rs` plus the one
/// inline storage test. Hex vectors are decoded at runtime;
/// every literal below was extracted programmatically from
/// the reference source and byte-verified against it.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_handshake_traffic_secrets/tls13_handshake_traffic_secrets.dart';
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

const String kClient =
    'b3eddb126e067f35a780b3abf45e2d8f3b1a950738f52e9600746a0e27a55a21';

const String kServer =
    'b67b7d690cc16c4e75e54213cb2d37b4e9c912bcded9105d42befd59d391ad38';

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
  // Exact-fit ceiling, as in the reference helper: this also
  // proves the Dart transcript accepts observed == maximum.
  final maximum = beforeSelection.length + afterSelection.length;
  final pending = PendingTls13Transcript(TranscriptPolicy(maximum));
  pending.update(beforeSelection);
  final transcript = pending.select(selectedSuite);
  transcript.update(afterSelection);
  return transcript.snapshot();
}

void main() {
  group('mirrors', () {
    test('derives rfc8448 sha256 handshake traffic secrets', () {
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
      final output = HandshakeTrafficSecretStorage(suite);

      final secrets = deriveHandshakeTrafficSecrets(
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
      expect(debug.contains('b3eddb12'), isFalse);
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
      final output = HandshakeTrafficSecretStorage(suite);

      final secrets = deriveHandshakeTrafficSecrets(
        baseSecrets,
        snapshot,
        output,
      );

      expect(secrets.clientSecret.length, 48);
      expect(secrets.serverSecret.length, 48);

      final prk = HkdfPrk.importExact(
        FixedHkdfHash.sha384,
        baseSecrets.handshakeSecret,
      );
      final expectedClient = Uint8List(48);
      final expectedServer = Uint8List(48);
      deriveSecretFromTranscriptHashFixed(
        prk,
        Uint8List.fromList('c hs traffic'.codeUnits),
        snapshot.asBytes(),
        expectedClient,
      );
      deriveSecretFromTranscriptHashFixed(
        prk,
        Uint8List.fromList('s hs traffic'.codeUnits),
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
      final output = HandshakeTrafficSecretStorage(outputSuite);

      try {
        deriveHandshakeTrafficSecrets(baseSecrets, snapshot, output);
        fail('expected an error');
      } on HandshakeTrafficSecretError catch (error) {
        expect(error, HandshakeTrafficSecretError.cipherSuiteMismatch);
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
      final output = HandshakeTrafficSecretStorage(suite);

      try {
        deriveHandshakeTrafficSecrets(baseSecrets, snapshot, output);
        fail('expected an error');
      } on HandshakeTrafficSecretError catch (error) {
        expect(error, HandshakeTrafficSecretError.transcriptHashMismatch);
      }
    });

    test('errors and storage debug are payload free', () {
      expect(
        '${HandshakeTrafficSecretError.cipherSuiteMismatch}',
        'TLS 1.3 cipher suite does not match caller storage',
      );
      expect(
        '${HandshakeTrafficSecretError.transcriptHashMismatch}',
        'TLS 1.3 transcript hash does not match the selected cipher suite',
      );
      expect(
        '${HandshakeTrafficSecretError.unsupportedParameters}',
        'TLS 1.3 cipher-suite parameters exceed reviewed bounds',
      );
      expect(
        '${HandshakeTrafficSecretError.derivationFailed}',
        'TLS 1.3 handshake traffic-secret derivation failed',
      );

      final storage = HandshakeTrafficSecretStorage(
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
      final output = HandshakeTrafficSecretStorage(baseSuite);
      final first = deriveHandshakeTrafficSecrets(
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
        deriveHandshakeTrafficSecrets(baseSecrets, wrongHash, output);
        fail('expected an error');
      } on HandshakeTrafficSecretError catch (error) {
        expect(error, HandshakeTrafficSecretError.transcriptHashMismatch);
      }
      expect(first.clientSecret.every((byte) => byte == 0), isTrue);
      expect(first.serverSecret.every((byte) => byte == 0), isTrue);
    });
  });
}
