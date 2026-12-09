/// Mirror tests for
/// `coding_adventures_tls13_traffic_secret_update`: every
/// reference test transcribed.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_hkdf_label/tls13_hkdf_label.dart';
import 'package:coding_adventures_tls13_traffic_secret_update/tls13_traffic_secret_update.dart';
import 'package:coding_adventures_zeroize/zeroize.dart';
import 'package:test/test.dart';

Uint8List unhex(String hex, int n) {
  assert(hex.length == n * 2);
  return Uint8List.fromList([
    for (var i = 0; i < hex.length; i += 2)
      int.parse(hex.substring(i, i + 2), radix: 16)
  ]);
}

void main() {
  group('mirrors', () {
    test('derives independent sha256 vector', () {
      final input = Uint8List.fromList(List.generate(32, (index) => index));
      final current = HkdfPrk.importExact(FixedHkdfHash.sha256, input);
      final expected = unhex(
        '2cecd0a17506ef5fa73edc062d6e7b5397cf074ec1b4d8f99a120772932f0b45',
        32,
      );
      final output = ZeroizingBytes(Uint8List(32));

      deriveNextTrafficSecret(current, output.bytes);

      expect(output.bytes, expected);
      output.dispose();
      current.dispose();
    });

    test('derives independent sha384 vector', () {
      final input = Uint8List.fromList(List.generate(48, (index) => index));
      final current = HkdfPrk.importExact(FixedHkdfHash.sha384, input);
      final expected = unhex(
        '401331b63e9d59f202e8f041042d9516f4cd7fa2e2ee14631d3b49fc340d7af3'
        '7fc2c0c9f252d8036f81ec5b85cbe5db',
        48,
      );
      final output = ZeroizingBytes(Uint8List(48));

      deriveNextTrafficSecret(current, output.bytes);

      expect(output.bytes, expected);
      output.dispose();
      current.dispose();
    });

    test('advances each hash again from the first successor', () {
      final sha256Input =
          Uint8List.fromList(List.generate(32, (index) => index));
      final sha256 = HkdfPrk.importExact(FixedHkdfHash.sha256, sha256Input);
      final sha256First = ZeroizingBytes(Uint8List(32));
      deriveNextTrafficSecret(sha256, sha256First.bytes);
      final sha256FirstOwner = HkdfPrk.importExact(
        FixedHkdfHash.sha256,
        Uint8List.fromList(sha256First.bytes),
      );
      final sha256Second = ZeroizingBytes(Uint8List(32));
      deriveNextTrafficSecret(sha256FirstOwner, sha256Second.bytes);
      expect(
        sha256Second.bytes,
        unhex(
          '2d3fb1fe267c2e0126351cc169afb7ca25c0d8867167c55c5533e3715558a6b9',
          32,
        ),
      );

      final sha384Input =
          Uint8List.fromList(List.generate(48, (index) => index));
      final sha384 = HkdfPrk.importExact(FixedHkdfHash.sha384, sha384Input);
      final sha384First = ZeroizingBytes(Uint8List(48));
      deriveNextTrafficSecret(sha384, sha384First.bytes);
      final sha384FirstOwner = HkdfPrk.importExact(
        FixedHkdfHash.sha384,
        Uint8List.fromList(sha384First.bytes),
      );
      final sha384Second = ZeroizingBytes(Uint8List(48));
      deriveNextTrafficSecret(sha384FirstOwner, sha384Second.bytes);
      expect(
        sha384Second.bytes,
        unhex(
          '1fed39ab8257f49d1c0c45bfbf71ffa8525b22ea44fdbbe0f7dfff32ea98fa53'
          '864320d595ea4ab13a8292965996db9b',
          48,
        ),
      );

      sha256.dispose();
      sha256First.dispose();
      sha256FirstOwner.dispose();
      sha256Second.dispose();
      sha384.dispose();
      sha384First.dispose();
      sha384FirstOwner.dispose();
      sha384Second.dispose();
    });

    test('current secret is borrowed and reusable', () {
      final current = HkdfPrk.importExact(
        FixedHkdfHash.sha256,
        Uint8List.fromList(List.filled(32, 0x42)),
      );
      final first = ZeroizingBytes(Uint8List(32));
      final second = ZeroizingBytes(Uint8List(32));

      deriveNextTrafficSecret(current, first.bytes);
      deriveNextTrafficSecret(current, second.bytes);

      expect(first.bytes, second.bytes);
      current.dispose();
      first.dispose();
      second.dispose();
    });

    test('output length mismatch is atomic for both hashes', () {
      final sha256 = HkdfPrk.importExact(
        FixedHkdfHash.sha256,
        Uint8List.fromList(List.filled(32, 0x11)),
      );
      final sha384 = HkdfPrk.importExact(
        FixedHkdfHash.sha384,
        Uint8List.fromList(List.filled(48, 0x22)),
      );

      for (final output in [
        Uint8List.fromList(List.filled(31, 0xa5)),
        Uint8List.fromList(List.filled(33, 0xa5)),
      ]) {
        expect(
          () => deriveNextTrafficSecret(sha256, output),
          throwsA(const UpdateOutputLengthMismatch()),
        );
        expect(output.every((byte) => byte == 0xa5), isTrue);
      }
      for (final output in [
        Uint8List.fromList(List.filled(47, 0x5a)),
        Uint8List.fromList(List.filled(49, 0x5a)),
      ]) {
        expect(
          () => deriveNextTrafficSecret(sha384, output),
          throwsA(const UpdateOutputLengthMismatch()),
        );
        expect(output.every((byte) => byte == 0x5a), isTrue);
      }
      sha256.dispose();
      sha384.dispose();
    });

    test('stable error omits secret bytes and observed lengths', () {
      final current = HkdfPrk.importExact(
        FixedHkdfHash.sha256,
        Uint8List.fromList(List.filled(32, 0xab)),
      );
      final output = Uint8List.fromList(List.filled(31, 0xcd));
      TrafficSecretUpdateError? error;
      try {
        deriveNextTrafficSecret(current, output);
        fail('expected a mismatch');
      } on TrafficSecretUpdateError catch (e) {
        error = e;
      }

      expect(error, const UpdateOutputLengthMismatch());
      expect(
        '$error',
        'TLS 1.3 updated traffic-secret output must match '
            'the selected hash length',
      );
      // The enum `{:?}` spelling has no Dart channel (Dart
      // errors render once); the differential driver
      // transcribes `OutputLengthMismatch` instead.
      expect('$error'.contains('31'), isFalse);
      expect('$error'.contains('ab'), isFalse);
      expect('$error'.contains('cd'), isFalse);
      current.dispose();
    });

    test('derivation error preserves only the stable underlying category', () {
      const error = UpdateDerivationError(
        FramingError(HkdfLabelError.emptyLabel),
      );

      expect(
        '$error',
        'TLS 1.3 traffic-secret update failed: TLS 1.3 HKDF framing failed: '
            'TLS 1.3 HKDF label is empty',
      );
      // `Error::source` has no Dart counterpart; the category
      // chain above is the preserved information.
    });
  });
}
