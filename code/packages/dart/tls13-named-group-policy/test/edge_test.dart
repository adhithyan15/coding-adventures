/// Edge tests for `coding_adventures_tls13_named_group_policy`:
/// out-of-range wire identifiers, duplicate positions, both
/// groups' lengths, and enum shapes.
library;

import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:test/test.dart';

void main() {
  group('wire identifiers', () {
    test('out-of-range integers fail closed', () {
      for (final wireId in [-1, -256, 0x10000, 0x7fffffffffffffff]) {
        expect(() => NamedGroup.fromWireId(wireId),
            throwsA(const UnknownNamedGroup()));
      }
    });
  });

  group('policies', () {
    test('duplicates fail at any position', () {
      expect(
          () => NamedGroupPolicy([NamedGroup.secp256r1, NamedGroup.secp256r1]),
          throwsA(const DuplicateNamedGroup()));
      expect(
          () => NamedGroupPolicy([
                NamedGroup.x25519,
                NamedGroup.secp256r1,
                NamedGroup.x25519,
              ]),
          throwsA(const DuplicateNamedGroup()));
    });

    test('full policies authorize every group', () {
      final policy =
          NamedGroupPolicy([NamedGroup.secp256r1, NamedGroup.x25519]);
      expect(policy.allows(NamedGroup.secp256r1), isTrue);
      expect(policy.allows(NamedGroup.x25519), isTrue);
      expect(policy.select(0x0017).parameters.group, NamedGroup.secp256r1);
      expect(policy.toString(), 'NamedGroupPolicy { allowed: [true, true] }');
    });
  });

  group('lengths', () {
    test('secp256r1 validates its own lengths', () {
      final selected = NamedGroupPolicy([NamedGroup.secp256r1]).select(0x0017);
      selected.validateKeyExchangeLength(65);
      expect(() => selected.validateKeyExchangeLength(64),
          throwsA(const InvalidKeyExchangeLength()));
      expect(() => selected.validateKeyExchangeLength(66),
          throwsA(const InvalidKeyExchangeLength()));
      selected.validateSharedSecretLength(32);
      expect(() => selected.validateSharedSecretLength(33),
          throwsA(const InvalidSharedSecretLength()));
    });

    test('negative lengths fail closed', () {
      final selected = NamedGroupPolicy([NamedGroup.x25519]).select(0x001d);
      expect(() => selected.validateKeyExchangeLength(-1),
          throwsA(const InvalidKeyExchangeLength()));
      expect(() => selected.validateSharedSecretLength(-1),
          throwsA(const InvalidSharedSecretLength()));
    });
  });

  group('enum shapes', () {
    test('groups and algorithms enumerate in order', () {
      expect(NamedGroup.values.length, 2);
      expect(NamedGroup.values[0], NamedGroup.secp256r1);
      expect(NamedGroup.values[1], NamedGroup.x25519);
      expect(KeyAgreementAlgorithm.values.length, 2);
      expect(
          KeyAgreementAlgorithm.values[0], KeyAgreementAlgorithm.ecdhSecp256r1);
      expect(KeyAgreementAlgorithm.values[1], KeyAgreementAlgorithm.x25519);
    });
  });
}
