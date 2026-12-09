/// Edge tests for `coding_adventures_tls13_key_schedule`:
/// exact renderings, storage lifecycle, boundaries, and
/// unreachable-kind pins.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';
import 'package:test/test.dart';

SelectedCipherSuite _selected(CipherSuite suite) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(4096));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

void main() {
  group('edges', () {
    test('constants pin the reviewed bounds', () {
      expect(maxSecretLength, 48);
      expect(maxSharedSecretLength, 1024);
    });

    test('debug names cover every kind', () {
      const names = <KeyScheduleError, String>{
        KeyScheduleError.emptySharedSecret: 'EmptySharedSecret',
        KeyScheduleError.sharedSecretTooLong: 'SharedSecretTooLong',
        KeyScheduleError.unsupportedParameters: 'UnsupportedParameters',
        KeyScheduleError.derivationFailed: 'DerivationFailed',
      };
      names.forEach((error, name) {
        expect(error.debugName, name);
      });
    });

    test('displays pin every variant', () {
      const cases = <KeyScheduleError, String>{
        KeyScheduleError.emptySharedSecret: 'TLS 1.3 shared secret is empty',
        KeyScheduleError.sharedSecretTooLong:
            'TLS 1.3 shared secret exceeds the reviewed bound',
        KeyScheduleError.unsupportedParameters:
            'TLS 1.3 cipher-suite parameters exceed reviewed bounds',
        KeyScheduleError.derivationFailed:
            'TLS 1.3 base-secret derivation failed',
      };
      cases.forEach((error, expected) {
        expect('$error', expected);
      });
    });

    test('errors compare by value', () {
      expect(
        KeyScheduleError.emptySharedSecret,
        KeyScheduleError.emptySharedSecret,
      );
      expect(
        KeyScheduleError.emptySharedSecret.hashCode,
        KeyScheduleError.emptySharedSecret.hashCode,
      );
      expect(
        KeyScheduleError.emptySharedSecret ==
            KeyScheduleError.sharedSecretTooLong,
        isFalse,
      );
      expect(KeyScheduleError.emptySharedSecret == 'nope', isFalse);
    });

    test('diagnostics render exactly', () {
      final storage = BaseSecretStorage(
        _selected(CipherSuite.tlsAes256GcmSha384),
      );
      expect(
        '$storage',
        'BaseSecretStorage { suite: TlsAes256GcmSha384, '
            'base_secrets: "[REDACTED]", .. }',
      );
      final secrets = deriveEphemeralBaseSecrets(
        Uint8List.fromList(List<int>.filled(48, 0x9b)),
        storage,
      );
      expect(
        '$secrets',
        'BaseSecrets { suite: TlsAes256GcmSha384, hash: Sha384, '
            'secret_length: 48, .. }',
      );
      final sha256 = deriveEphemeralBaseSecrets(
        Uint8List.fromList(List<int>.filled(32, 0x55)),
        BaseSecretStorage(_selected(CipherSuite.tlsAes128GcmSha256)),
      );
      expect(
        '$sha256',
        'BaseSecrets { suite: TlsAes128GcmSha256, hash: Sha256, '
            'secret_length: 32, .. }',
      );
      final chachaStorage = BaseSecretStorage(
        _selected(CipherSuite.tlsChacha20Poly1305Sha256),
      );
      expect(
        '$chachaStorage',
        'BaseSecretStorage { suite: TlsChacha20Poly1305Sha256, '
            'base_secrets: "[REDACTED]", .. }',
      );
      final chacha = deriveEphemeralBaseSecrets(
        Uint8List.fromList(List<int>.filled(32, 0x55)),
        chachaStorage,
      );
      expect(
        '$chacha',
        'BaseSecrets { suite: TlsChacha20Poly1305Sha256, hash: Sha256, '
            'secret_length: 32, .. }',
      );
    });

    test('dispose wipes retained secrets', () {
      final storage = BaseSecretStorage(
        _selected(CipherSuite.tlsAes128GcmSha256),
      );
      final secrets = deriveEphemeralBaseSecrets(
        Uint8List.fromList(List<int>.filled(32, 0x55)),
        storage,
      );
      expect(secrets.masterSecret.any((byte) => byte != 0), isTrue);
      storage.dispose();
      expect(secrets.earlySecret.every((byte) => byte == 0), isTrue);
      expect(secrets.handshakeSecret.every((byte) => byte == 0), isTrue);
      expect(secrets.masterSecret.every((byte) => byte == 0), isTrue);
      // Storage remains usable after disposal.
      final again = deriveEphemeralBaseSecrets(
        Uint8List.fromList(List<int>.filled(32, 0x55)),
        storage,
      );
      expect(again.masterSecret.any((byte) => byte != 0), isTrue);
    });

    test('re-derivation reuses the same buffers', () {
      final storage = BaseSecretStorage(
        _selected(CipherSuite.tlsAes128GcmSha256),
      );
      final first = deriveEphemeralBaseSecrets(
        Uint8List.fromList(List<int>.filled(32, 0x11)),
        storage,
      );
      // Master (not early: early is secret-independent by
      // construction) proves the buffers were re-derived.
      final firstMaster = Uint8List.fromList(first.masterSecret);
      final second = deriveEphemeralBaseSecrets(
        Uint8List.fromList(List<int>.filled(32, 0x22)),
        storage,
      );
      // The old view aliases the reused buffer: it now reads
      // the second schedule.
      expect(first.masterSecret, second.masterSecret);
      expect(first.masterSecret, isNot(firstMaster));
    });

    test('one byte secret is minimal and valid', () {
      final storage = BaseSecretStorage(
        _selected(CipherSuite.tlsAes128GcmSha256),
      );
      final secrets = deriveEphemeralBaseSecrets(
        Uint8List.fromList([0x01]),
        storage,
      );
      expect(secrets.earlySecret.length, 32);
      expect(secrets.handshakeSecret.length, 32);
      expect(secrets.masterSecret.length, 32);
    });

    test('failing derive on fresh storage is harmless', () {
      final storage = BaseSecretStorage(
        _selected(CipherSuite.tlsAes128GcmSha256),
      );
      try {
        deriveEphemeralBaseSecrets(Uint8List(0), storage);
        fail('expected an error');
      } on KeyScheduleError catch (error) {
        expect(error, KeyScheduleError.emptySharedSecret);
      }
      // Nothing was ever written; a later derive succeeds.
      final secrets = deriveEphemeralBaseSecrets(
        Uint8List.fromList(List<int>.filled(32, 0x55)),
        storage,
      );
      expect(secrets.masterSecret.any((byte) => byte != 0), isTrue);
    });
  });
}
