/// Mirror tests for `coding_adventures_tls13_cipher_suite_offer`:
/// every reference test transcribed.
library;

import 'dart:typed_data';

import 'package:coding_adventures_tls13_cipher_suite_offer/tls13_cipher_suite_offer.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:test/test.dart';

CipherSuitePolicy policy(List<CipherSuite> suites) => CipherSuitePolicy([
      for (final suite in suites)
        CipherSuitePolicyEntry(suite, BigInt.from(1 << 20)),
    ]);

void main() {
  group('mirrors', () {
    test('preserves order and unknown identifiers during encoding', () {
      final wireIds = [0x0a0a, 0x1302, 0x1301];
      final offer = ClientCipherSuiteOffer(
        wireIds,
        policy([
          CipherSuite.tlsAes128GcmSha256,
          CipherSuite.tlsAes256GcmSha384,
        ]),
      );

      expect(offer.length, 3);
      expect(offer.isEmpty, isFalse);
      expect(offer.get(0), 0x0a0a);
      expect(offer.get(1), 0x1302);
      expect(offer.get(3), isNull);
      expect(offer.contains(0x1301), isTrue);
      expect(offer.contains(0x1303), isFalse);
      expect(offer.encodedLength, 8);

      final output = Uint8List.fromList(List.filled(10, 0xa5));
      expect(offer.encode(output), 8);
      expect(
        output.sublist(0, 8),
        Uint8List.fromList([0, 6, 0x0a, 0x0a, 0x13, 0x02, 0x13, 0x01]),
      );
      expect(
        output.sublist(8),
        Uint8List.fromList([0xa5, 0xa5]),
      );
    });

    test('validates offer bounds duplicates and usability', () {
      final allowed = policy([CipherSuite.tlsAes128GcmSha256]);
      expect(
        () => ClientCipherSuiteOffer([], allowed),
        throwsA(const EmptyOffer()),
      );
      expect(
        () => ClientCipherSuiteOffer([0x1301, 0x1301], allowed),
        throwsA(const DuplicateOfferCipherSuite()),
      );
      expect(
        () => ClientCipherSuiteOffer([0x0a0a, 0x1a1a], allowed),
        throwsA(const NoPolicyAuthorizedCipherSuite()),
      );

      final tooMany = List.filled(
        maxClientCipherSuiteOfferCount + 1,
        0x1301,
      );
      expect(
        () => ClientCipherSuiteOffer(tooMany, allowed),
        throwsA(const TooManyCipherSuites()),
      );
    });

    test('accepts the reviewed maximum unique entry count', () {
      final wireIds = [
        for (var index = 0; index < maxClientCipherSuiteOfferCount; index++)
          0x0a00 + index
      ];
      wireIds[maxClientCipherSuiteOfferCount - 1] = 0x1301;

      final offer = ClientCipherSuiteOffer(
        wireIds,
        policy([CipherSuite.tlsAes128GcmSha256]),
      );
      expect(offer.length, maxClientCipherSuiteOfferCount);
      expect(
        offer.encodedLength,
        maxEncodedClientCipherSuiteOfferLength,
      );

      final output = Uint8List(maxEncodedClientCipherSuiteOfferLength);
      expect(offer.encode(output), output.length);
      expect(output.sublist(0, 2), Uint8List.fromList([0, 128]));
      expect(
        output.sublist(output.length - 2),
        Uint8List.fromList([0x13, 0x01]),
      );
    });

    test('encoding capacity failure is atomic', () {
      final wireIds = [0x1301, 0x1302];
      final offer = ClientCipherSuiteOffer(
        wireIds,
        policy([
          CipherSuite.tlsAes128GcmSha256,
          CipherSuite.tlsAes256GcmSha384,
        ]),
      );
      final output = Uint8List.fromList(List.filled(5, 0x5a));

      expect(
        () => offer.encode(output),
        throwsA(const OfferOutputTooSmall()),
      );
      expect(output, Uint8List.fromList(List.filled(5, 0x5a)));
    });

    test('server selection must be offered and policy authorized', () {
      final wireIds = [0x0a0a, 0x1301, 0x1302];
      final offer = ClientCipherSuiteOffer(
        wireIds,
        policy([CipherSuite.tlsAes128GcmSha256]),
      );

      final selected = offer.validateServerSelection(0x1301);
      expect(
        selected.parameters.suite,
        CipherSuite.tlsAes128GcmSha256,
      );
      expect(selected.recordLimit, BigInt.from(1 << 20));
      expect(
        () => offer.validateServerSelection(0x1303),
        throwsA(const UnofferedServerSelection()),
      );
      expect(
        () => offer.validateServerSelection(0x1302),
        throwsA(
          const PolicyRejectedServerSelection(
            PolicyError.disallowedCipherSuite,
          ),
        ),
      );
      expect(
        () => offer.validateServerSelection(0x0a0a),
        throwsA(
          const PolicyRejectedServerSelection(
            PolicyError.unknownCipherSuite,
          ),
        ),
      );
    });

    test('diagnostics omit offer and selection identifiers', () {
      final wireIds = [0x0a0a, 0x1301];
      final offer = ClientCipherSuiteOffer(
        wireIds,
        policy([CipherSuite.tlsAes128GcmSha256]),
      );
      final debug = '$offer';

      expect(debug.contains('[OPAQUE POLICY DATA]'), isTrue);
      expect(debug.contains('2570'), isFalse);
      expect(debug.contains('4865'), isFalse);

      final errors = [
        const EmptyOffer(),
        const TooManyCipherSuites(),
        const DuplicateOfferCipherSuite(),
        const NoPolicyAuthorizedCipherSuite(),
        const OfferOutputTooSmall(),
        const UnofferedServerSelection(),
        const PolicyRejectedServerSelection(
          PolicyError.unknownCipherSuite,
        ),
      ];
      for (final error in errors) {
        // The `{:?}` spellings have no Dart channel (Dart
        // errors render once); the differential driver
        // transcribes them instead (variant names carry no
        // "0x" either).
        expect('$error'.contains('0x'), isFalse);
      }
    });
  });
}
