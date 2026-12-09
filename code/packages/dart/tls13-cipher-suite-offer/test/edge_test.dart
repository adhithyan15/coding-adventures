/// Edge tests for `coding_adventures_tls13_cipher_suite_offer`:
/// exact renderings, equality, pinned inputs, unrepresentable
/// identifiers, and error precedence.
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
  group('edges', () {
    test('constants pin the reviewed bounds', () {
      expect(maxClientCipherSuiteOfferCount, 64);
      expect(maxEncodedClientCipherSuiteOfferLength, 130);
      expect(maxEncodedClientCipherSuiteOfferLength, 2 + 64 * 2);
    });

    test('renderings carry the exact display text', () {
      final cases = {
        const EmptyOffer(): 'empty TLS cipher-suite offer',
        const TooManyCipherSuites():
            'TLS cipher-suite offer exceeds the entry limit',
        const DuplicateOfferCipherSuite():
            'duplicate TLS cipher suite in client offer',
        const NoPolicyAuthorizedCipherSuite():
            'TLS cipher-suite offer contains no policy-authorized suite',
        const OfferOutputTooSmall():
            'output is too small for the TLS cipher-suite offer',
        const UnofferedServerSelection():
            'server selected an unoffered TLS cipher suite',
        const PolicyRejectedServerSelection(
          PolicyError.disallowedCipherSuite,
        ): 'server-selected TLS cipher suite was rejected by policy',
      };
      cases.forEach((error, message) => expect('$error', message));
      final offer = ClientCipherSuiteOffer(
        [0x1301],
        policy([CipherSuite.tlsAes128GcmSha256]),
      );
      expect(
        '$offer',
        'ClientCipherSuiteOffer { cipher_suite_count: 1, '
            'wire_ids: "[OPAQUE POLICY DATA]", .. }',
      );
    });

    test('errors compare by category and payload', () {
      final members = [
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
      for (var i = 0; i < members.length; i++) {
        expect(members[i], members[i]);
        expect(members[i].hashCode, members[i].hashCode);
        for (var j = 0; j < members.length; j++) {
          if (i != j) {
            expect(members[i] == members[j], isFalse);
          }
        }
      }
      expect(const EmptyOffer(), const EmptyOffer());
      expect(
        const EmptyOffer().hashCode,
        const EmptyOffer().hashCode,
      );
      expect(
        const EmptyOffer() == const TooManyCipherSuites(),
        isFalse,
      );
      expect(const EmptyOffer() == 'not an error', isFalse);

      expect(
        const PolicyRejectedServerSelection(
          PolicyError.disallowedCipherSuite,
        ),
        const PolicyRejectedServerSelection(
          PolicyError.disallowedCipherSuite,
        ),
      );
      expect(
        const PolicyRejectedServerSelection(
          PolicyError.disallowedCipherSuite,
        ).hashCode,
        const PolicyRejectedServerSelection(
          PolicyError.disallowedCipherSuite,
        ).hashCode,
      );
      expect(
        const PolicyRejectedServerSelection(
              PolicyError.disallowedCipherSuite,
            ) ==
            const PolicyRejectedServerSelection(
              PolicyError.unknownCipherSuite,
            ),
        isFalse,
      );
      expect(
        const PolicyRejectedServerSelection(
              PolicyError.disallowedCipherSuite,
            ) ==
            const UnofferedServerSelection(),
        isFalse,
      );
    });

    test('validated identifiers are pinned against mutation', () {
      final wireIds = [0x0a0a, 0x1301];
      final offer = ClientCipherSuiteOffer(
        wireIds,
        policy([CipherSuite.tlsAes128GcmSha256]),
      );
      // Later caller mutation cannot invalidate the proofs.
      wireIds[0] = 0x1301;
      wireIds.add(0x1302);
      expect(offer.length, 2);
      expect(offer.get(0), 0x0a0a);
      expect(offer.contains(0x1302), isFalse);
      final output = Uint8List(6);
      expect(offer.encode(output), 6);
      expect(
        output,
        Uint8List.fromList([0, 4, 0x0a, 0x0a, 0x13, 0x01]),
      );
    });

    test('identifiers outside u16 throw at first use', () {
      final allowed = policy([CipherSuite.tlsAes128GcmSha256]);
      for (final bad in [-1, 65536, 1 << 40, -(1 << 40)]) {
        expect(
          () => ClientCipherSuiteOffer([bad], allowed),
          throwsA(isA<ArgumentError>()),
        );
        expect(
          () => ClientCipherSuiteOffer([0x1301, bad], allowed),
          throwsA(isA<ArgumentError>()),
        );
      }
      // Boundary values are fine.
      final offer = ClientCipherSuiteOffer(
        [0, 0xffff, 0x1301],
        allowed,
      );
      expect(offer.length, 3);
      expect(offer.get(0), 0);
      expect(offer.get(1), 0xffff);
      // An earlier duplicate still wins over a later bad value.
      expect(
        () => ClientCipherSuiteOffer([0x1301, 0x1301, -1], allowed),
        throwsA(const DuplicateOfferCipherSuite()),
      );
    });

    test('get returns null outside the range', () {
      final offer = ClientCipherSuiteOffer(
        [0x1301],
        policy([CipherSuite.tlsAes128GcmSha256]),
      );
      expect(offer.get(-1), isNull);
      expect(offer.get(1), isNull);
      expect(offer.get(1 << 40), isNull);
      expect(offer.get(0), 0x1301);
    });

    test('selections outside u16 fail closed as unoffered', () {
      final offer = ClientCipherSuiteOffer(
        [0x1301],
        policy([CipherSuite.tlsAes128GcmSha256]),
      );
      for (final wire in [-1, 65536, 1 << 40, -(1 << 40)]) {
        expect(offer.contains(wire), isFalse);
        expect(
          () => offer.validateServerSelection(wire),
          throwsA(const UnofferedServerSelection()),
        );
      }
    });

    test('duplicate and usability checks run in wire order', () {
      final allowed = policy([CipherSuite.tlsAes128GcmSha256]);
      // A duplicate later in the list still fails.
      expect(
        () => ClientCipherSuiteOffer([0x0a0a, 0x1301, 0x0a0a], allowed),
        throwsA(const DuplicateOfferCipherSuite()),
      );
      // Authorization anywhere in the list suffices.
      final first = ClientCipherSuiteOffer([0x1301, 0x0a0a], allowed);
      expect(first.length, 2);
      final last = ClientCipherSuiteOffer([0x0a0a, 0x1301], allowed);
      expect(last.length, 2);
    });

    test('single entry offers encode exactly', () {
      final offer = ClientCipherSuiteOffer(
        [0x1303],
        policy([CipherSuite.tlsChacha20Poly1305Sha256]),
      );
      expect(offer.encodedLength, 4);
      final output = Uint8List(4);
      expect(offer.encode(output), 4);
      expect(output, Uint8List.fromList([0, 2, 0x13, 0x03]));
    });

    test('offers compare wires and policy by value', () {
      ClientCipherSuiteOffer offer(List<int> wires, CipherSuitePolicy policy) =>
          ClientCipherSuiteOffer(wires, policy);
      final full = policy([
        CipherSuite.tlsAes128GcmSha256,
        CipherSuite.tlsAes256GcmSha384,
      ]);
      expect(
        offer([0x1301, 0x1302], full),
        offer([0x1301, 0x1302], full),
      );
      expect(
        offer([0x1301, 0x1302], full).hashCode,
        offer([0x1301, 0x1302], full).hashCode,
      );
      expect(
        offer([0x1301, 0x1302], full) == offer([0x1302, 0x1301], full),
        isFalse,
      );
      expect(
        offer([0x1301, 0x1302], full) == offer([0x1301], full),
        isFalse,
      );
      expect(
        offer([0x1301], full) ==
            offer([0x1301], policy([CipherSuite.tlsAes128GcmSha256])),
        isFalse,
      );
      expect(offer([0x1301], full) == 'nope', isFalse);
    });
  });
}
