/// Mirror tests for `coding_adventures_tls13_named_group_policy`:
/// every reference test transcribed, plus equality and exact
/// rendering coverage for each error and value.
library;

import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:test/test.dart';

void main() {
  group('reference mirrors', () {
    test('descriptors bind exact wire algorithms and lengths', () {
      expect(supportedNamedGroupCount, 2);
      expect(NamedGroup.fromWireId(0x0017), NamedGroup.secp256r1);
      expect(NamedGroup.fromWireId(0x001d), NamedGroup.x25519);
      expect(NamedGroup.secp256r1.wireId, 0x0017);
      expect(NamedGroup.x25519.wireId, 0x001d);

      final cases = [
        (NamedGroup.secp256r1, KeyAgreementAlgorithm.ecdhSecp256r1, 65, 32),
        (NamedGroup.x25519, KeyAgreementAlgorithm.x25519, 32, 32),
      ];
      for (final entry in cases) {
        final parameters = entry.$1.parameters;
        expect(parameters.group, entry.$1);
        expect(parameters.keyAgreement, entry.$2);
        expect(parameters.keyExchangeLength, entry.$3);
        expect(parameters.sharedSecretLength, entry.$4);
      }
    });

    test('unsupported wire identifiers fail closed', () {
      for (final wireId in [0x0000, 0x0018, 0x001c, 0x001e, 0x0a0a, 0xffff]) {
        expect(() => NamedGroup.fromWireId(wireId),
            throwsA(const UnknownNamedGroup()));
      }
    });

    test('policies are nonempty and duplicate free', () {
      expect(() => NamedGroupPolicy([]), throwsA(const EmptyPolicy()));
      expect(() => NamedGroupPolicy([NamedGroup.x25519, NamedGroup.x25519]),
          throwsA(const DuplicateNamedGroup()));
    });

    test('selection requires exact policy authorization', () {
      final policy = NamedGroupPolicy([NamedGroup.x25519]);
      expect(policy.allows(NamedGroup.x25519), isTrue);
      expect(policy.allows(NamedGroup.secp256r1), isFalse);
      final selected = policy.select(0x001d);
      expect(selected.parameters.group, NamedGroup.x25519);
      expect(
          () => policy.select(0x0017), throwsA(const DisallowedNamedGroup()));
      expect(() => policy.select(0x0018), throwsA(const UnknownNamedGroup()));
    });

    test('selected group validates exact public and shared lengths', () {
      final selected = NamedGroupPolicy([NamedGroup.x25519]).select(0x001d);

      selected.validateKeyExchangeLength(32);
      expect(() => selected.validateKeyExchangeLength(31),
          throwsA(const InvalidKeyExchangeLength()));
      expect(() => selected.validateKeyExchangeLength(33),
          throwsA(const InvalidKeyExchangeLength()));
      selected.validateSharedSecretLength(32);
      expect(() => selected.validateSharedSecretLength(0),
          throwsA(const InvalidSharedSecretLength()));
    });

    test('errors are stable and redacted', () {
      final cases = <PolicyError, String>{
        const UnknownNamedGroup(): 'unknown TLS named group',
        const EmptyPolicy(): 'empty TLS named-group policy',
        const DuplicateNamedGroup(): 'duplicate TLS named group',
        const DisallowedNamedGroup(): 'TLS named group is not allowed',
        const InvalidKeyExchangeLength():
            'invalid TLS named-group key-exchange length',
        const InvalidSharedSecretLength():
            'invalid TLS named-group shared-secret length',
      };
      cases.forEach((error, expected) {
        expect(error.toString(), expected);
        expect(error.toString(), isNot(contains('0x')));
      });
    });
  });

  group('errors', () {
    test('equality and hash codes follow the variant', () {
      const all = [
        UnknownNamedGroup(),
        EmptyPolicy(),
        DuplicateNamedGroup(),
        DisallowedNamedGroup(),
        InvalidKeyExchangeLength(),
        InvalidSharedSecretLength(),
      ];
      for (var i = 0; i < all.length; i++) {
        for (var j = 0; j < all.length; j++) {
          expect(all[i] == all[j], i == j);
        }
        expect(all[i].hashCode, all[i].hashCode);
      }
      for (final error in all) {
        expect(error == 'x', isFalse);
      }
      expect({for (final error in all) error.hashCode}.length, 6);
    });
  });

  group('values', () {
    test('renderings match the reference derived Debug', () {
      expect(NamedGroup.secp256r1.parameters.toString(),
          'NamedGroupParameters { group: Secp256r1, key_agreement: EcdhSecp256r1, key_exchange_length: 65, shared_secret_length: 32 }');
      expect(NamedGroup.x25519.parameters.toString(),
          'NamedGroupParameters { group: X25519, key_agreement: X25519, key_exchange_length: 32, shared_secret_length: 32 }');
      expect(NamedGroupPolicy([NamedGroup.x25519]).toString(),
          'NamedGroupPolicy { allowed: [false, true] }');
      final selected = NamedGroupPolicy([NamedGroup.x25519]).select(0x001d);
      expect(selected.toString(),
          'SelectedNamedGroup { parameters: NamedGroupParameters { group: X25519, key_agreement: X25519, key_exchange_length: 32, shared_secret_length: 32 } }');
    });

    test('values compare by bound fields', () {
      expect(NamedGroup.secp256r1.parameters, NamedGroup.secp256r1.parameters);
      expect(NamedGroup.secp256r1.parameters.hashCode,
          NamedGroup.secp256r1.parameters.hashCode);
      expect(
          NamedGroup.secp256r1.parameters, isNot(NamedGroup.x25519.parameters));
      expect(NamedGroup.secp256r1.parameters == 'x', isFalse);

      final policy =
          NamedGroupPolicy([NamedGroup.secp256r1, NamedGroup.x25519]);
      expect(
          policy, NamedGroupPolicy([NamedGroup.x25519, NamedGroup.secp256r1]));
      expect(policy.hashCode,
          NamedGroupPolicy([NamedGroup.x25519, NamedGroup.secp256r1]).hashCode);
      expect(policy, isNot(NamedGroupPolicy([NamedGroup.x25519])));
      expect(policy, isNot(NamedGroupPolicy([NamedGroup.secp256r1])));
      expect(policy == 'x', isFalse);

      final selected = NamedGroupPolicy([NamedGroup.x25519]).select(0x001d);
      expect(selected, NamedGroupPolicy([NamedGroup.x25519]).select(0x001d));
      expect(selected.hashCode,
          NamedGroupPolicy([NamedGroup.x25519]).select(0x001d).hashCode);
      expect(selected,
          isNot(NamedGroupPolicy([NamedGroup.secp256r1]).select(0x0017)));
      expect(selected == 'x', isFalse);
    });
  });
}
