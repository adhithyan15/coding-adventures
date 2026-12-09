/// Edge tests for
/// `coding_adventures_tls13_traffic_secret_update`: equality,
/// composed renderings, length sweeps, and dependency
/// interactions.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_tls13_hkdf_label/tls13_hkdf_label.dart';
import 'package:coding_adventures_tls13_traffic_secret_update/tls13_traffic_secret_update.dart';
import 'package:test/test.dart';

void main() {
  group('edges', () {
    test('errors compare and hash by category', () {
      expect(
        const UpdateOutputLengthMismatch(),
        const UpdateOutputLengthMismatch(),
      );
      expect(
        const UpdateOutputLengthMismatch().hashCode,
        const UpdateOutputLengthMismatch().hashCode,
      );
      expect(
        const UpdateOutputLengthMismatch() ==
            const UpdateDerivationError(OutputLengthTooLarge()),
        isFalse,
      );
      expect(
        const UpdateOutputLengthMismatch() == 'not an error',
        isFalse,
      );

      const derivation = UpdateDerivationError(
        FramingError(HkdfLabelError.emptyLabel),
      );
      expect(
        derivation,
        const UpdateDerivationError(
          FramingError(HkdfLabelError.emptyLabel),
        ),
      );
      expect(
        derivation.hashCode,
        const UpdateDerivationError(
          FramingError(HkdfLabelError.emptyLabel),
        ).hashCode,
      );
      expect(
        derivation == const UpdateDerivationError(OutputLengthTooLarge()),
        isFalse,
      );
      expect(derivation == 'not an error', isFalse);
    });

    test('composed renderings embed each layer exactly', () {
      expect(
        '${const UpdateDerivationError(OutputLengthTooLarge())}',
        'TLS 1.3 traffic-secret update failed: '
            'TLS 1.3 HKDF output exceeds its framing bound',
      );
      expect(
        '${const UpdateDerivationError(ExpandError(HkdfOutputTooShort()))}',
        'TLS 1.3 traffic-secret update failed: '
            'TLS 1.3 HKDF expansion failed: HKDF output length must be positive',
      );
      expect(
        '${const UpdateDerivationError(FramingError(HkdfLabelError.labelTooLong))}',
        'TLS 1.3 traffic-secret update failed: TLS 1.3 HKDF framing failed: '
            'TLS 1.3 HKDF label exceeds its bound',
      );
    });

    test('every off length mismatches atomically', () {
      for (final algorithm in FixedHkdfHash.values) {
        final hashLen = algorithm.hashLen;
        final secret = HkdfPrk.importExact(
          algorithm,
          Uint8List.fromList(List.generate(hashLen, (i) => i)),
        );
        for (var length = 0; length <= 64; length++) {
          if (length == hashLen) {
            continue;
          }
          final output = Uint8List.fromList(List.filled(length, 0xa5));
          expect(
            () => deriveNextTrafficSecret(secret, output),
            throwsA(const UpdateOutputLengthMismatch()),
            reason: '$algorithm length $length',
          );
          expect(
            output.every((byte) => byte == 0xa5),
            isTrue,
            reason: '$algorithm length $length',
          );
        }
        secret.dispose();
      }
    });

    test('current secret is unchanged and reusable', () {
      for (final algorithm in FixedHkdfHash.values) {
        final hashLen = algorithm.hashLen;
        final secret = HkdfPrk.importExact(
          algorithm,
          Uint8List.fromList(List.generate(hashLen, (i) => i)),
        );
        final before = Uint8List.fromList(secret.asBytes());
        final first = Uint8List(hashLen);
        final second = Uint8List(hashLen);
        deriveNextTrafficSecret(secret, first);
        deriveNextTrafficSecret(secret, second);
        expect(first, second);
        expect(secret.asBytes(), before);
        secret.dispose();
      }
    });

    test('disposed secrets fail through the dependency', () {
      final secret = HkdfPrk.importExact(
        FixedHkdfHash.sha256,
        Uint8List.fromList(List.filled(32, 0x42)),
      );
      secret.dispose();
      // The algorithm routes fine; the expansion reads wiped
      // bytes and the dependency reports disposal.
      expect(
        () => deriveNextTrafficSecret(secret, Uint8List(32)),
        throwsStateError,
      );
    });

    test('empty outputs mismatch rather than expand', () {
      for (final algorithm in FixedHkdfHash.values) {
        final secret = HkdfPrk.importExact(
          algorithm,
          Uint8List(algorithm.hashLen),
        );
        expect(
          () => deriveNextTrafficSecret(secret, Uint8List(0)),
          throwsA(const UpdateOutputLengthMismatch()),
        );
        secret.dispose();
      }
    });

    test('three deep chains advance every step', () {
      for (final algorithm in FixedHkdfHash.values) {
        final hashLen = algorithm.hashLen;
        var current = HkdfPrk.importExact(
          algorithm,
          Uint8List.fromList(List.generate(hashLen, (i) => i)),
        );
        final seen = <String>{};
        for (var step = 0; step < 3; step++) {
          final output = Uint8List(hashLen);
          deriveNextTrafficSecret(current, output);
          final hex =
              output.map((b) => b.toRadixString(16).padLeft(2, '0')).join();
          expect(seen, isNot(contains(hex)));
          seen.add(hex);
          current.dispose();
          current = HkdfPrk.importExact(algorithm, output);
        }
        current.dispose();
      }
    });

    test('output is written in place', () {
      final secret = HkdfPrk.importExact(
        FixedHkdfHash.sha256,
        Uint8List.fromList(List.filled(32, 0x42)),
      );
      final output = Uint8List(32);
      deriveNextTrafficSecret(secret, output);
      expect(output.any((byte) => byte != 0), isTrue);
      secret.dispose();
    });
  });
}
