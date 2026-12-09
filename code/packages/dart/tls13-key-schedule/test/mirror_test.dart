/// Behavioral mirrors of the Rust `tls13_key_schedule` test
/// suite: each `test` below matches one `#[test]` in the
/// reference `tests` module. Hex vectors are decoded at
/// runtime; every literal below was extracted
/// programmatically from the reference source and
/// byte-verified against it (plus CPython hashlib for the
/// SHA-384 set, per the reference comments).
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';
import 'package:test/test.dart';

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

void main() {
  group('mirrors', () {
    test('derives rfc8448 sha256 base secrets', () {
      final sharedSecret = _hex(
        '8bd4054fb55b9d63fdfbacf9f04b9f0d35e6d63f537563efd46272900f89492d',
      );
      final storage = BaseSecretStorage(
        _selected(CipherSuite.tlsAes128GcmSha256),
      );

      final secrets = deriveEphemeralBaseSecrets(sharedSecret, storage);

      expect(
        secrets.earlySecret,
        _hex(
          '33ad0a1c607ec03b09e6cd9893680ce210adf300aa1f2660e1b22e10f170f92a',
        ),
      );
      expect(
        secrets.handshakeSecret,
        _hex(
          '1dc826e93606aa6fdc0aadc12f741b01046aa6b99f691ed221a9f0ca043fbeac',
        ),
      );
      expect(
        secrets.masterSecret,
        _hex(
          '18df06843d13a08bf2a449844c5f8a478001bc4d4c627984d5a41da8d0402919',
        ),
      );
    });

    test('binds same sha256 schedule to chacha suite', () {
      final sharedSecret = Uint8List.fromList(List<int>.filled(32, 0x42));
      final suite = _selected(CipherSuite.tlsChacha20Poly1305Sha256);
      final storage = BaseSecretStorage(suite);
      final secrets = deriveEphemeralBaseSecrets(sharedSecret, storage);

      expect(secrets.selectedSuite, suite);
      expect(secrets.earlySecret.length, 32);
      expect(secrets.masterSecret.length, 32);
    });

    test('derives sha384 base secrets', () {
      final sharedSecret = Uint8List.fromList(
        [for (var index = 0; index < 48; index++) index],
      );
      final storage = BaseSecretStorage(
        _selected(CipherSuite.tlsAes256GcmSha384),
      );
      final secrets = deriveEphemeralBaseSecrets(sharedSecret, storage);

      expect(
        secrets.earlySecret,
        _hex(
          '7ee8206f5570023e6dc7519eb1073bc4e791ad37b5c382aa10ba18e2357e7169'
          '71f9362f2c2fe2a76bfd78dfec4ea9b5',
        ),
      );
      expect(
        secrets.handshakeSecret,
        _hex(
          'deb1becd84738bdcbf73bdd28bd2209d2fe51b84986a4fbb63d7e3902c00a7d8'
          '67db2d8e1af869b952dcab5d7f482cab',
        ),
      );
      expect(
        secrets.masterSecret,
        _hex(
          '78f71f66fe0d83f65f92e4665b4e2acccb43632e32ebf128e19b5d95c60d499'
          '0721065aea51bb55a9eb9f81cd7cbf3e1',
        ),
      );
    });

    test('rejects invalid shared secret bounds and clears older secrets', () {
      final storage = BaseSecretStorage(
        _selected(CipherSuite.tlsAes128GcmSha256),
      );
      final secrets = deriveEphemeralBaseSecrets(
        Uint8List.fromList(List<int>.filled(32, 0x55)),
        storage,
      );
      expect(secrets.masterSecret.any((byte) => byte != 0), isTrue);

      try {
        deriveEphemeralBaseSecrets(Uint8List(0), storage);
        fail('expected an error');
      } on KeyScheduleError catch (error) {
        expect(error, KeyScheduleError.emptySharedSecret);
      }
      // The retained views alias storage, so they observe the
      // wipe-before-validate directly.
      expect(secrets.earlySecret.every((byte) => byte == 0), isTrue);
      expect(secrets.handshakeSecret.every((byte) => byte == 0), isTrue);
      expect(secrets.masterSecret.every((byte) => byte == 0), isTrue);

      final tooLong = Uint8List.fromList(
        List<int>.filled(maxSharedSecretLength + 1, 0x77),
      );
      try {
        deriveEphemeralBaseSecrets(tooLong, storage);
        fail('expected an error');
      } on KeyScheduleError catch (error) {
        expect(error, KeyScheduleError.sharedSecretTooLong);
      }
    });

    test('accepts shared secret at closed upper bound', () {
      final sharedSecret = Uint8List.fromList(
        List<int>.filled(maxSharedSecretLength, 0xa5),
      );
      final storage = BaseSecretStorage(
        _selected(CipherSuite.tlsAes128GcmSha256),
      );
      final secrets = deriveEphemeralBaseSecrets(sharedSecret, storage);
      expect(secrets.masterSecret.length, 32);
    });

    test('debug and errors disclose only public metadata', () {
      final suite = _selected(CipherSuite.tlsAes256GcmSha384);
      final storage = BaseSecretStorage(suite);
      final storageDebug = '$storage';
      expect(storageDebug.contains('base_secrets: "[REDACTED]"'), isTrue);
      final secrets = deriveEphemeralBaseSecrets(
        Uint8List.fromList(List<int>.filled(48, 0x9b)),
        storage,
      );
      final debug = '$secrets';

      expect(debug.contains('TlsAes256GcmSha384'), isTrue);
      expect(debug.contains('secret_length: 48'), isTrue);
      expect(debug.contains('9b'), isFalse);
      expect(
        '${KeyScheduleError.sharedSecretTooLong}',
        'TLS 1.3 shared secret exceeds the reviewed bound',
      );
      expect(
        '${KeyScheduleError.derivationFailed}',
        'TLS 1.3 base-secret derivation failed',
      );
    });
  });
}
