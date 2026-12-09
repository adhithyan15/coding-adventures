/// Property tests for
/// `coding_adventures_tls13_x25519_key_agreement`, using the
/// in-lane `pbt` package: determinism, length gates, and
/// rendering shape — all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:coding_adventures_tls13_x25519_key_agreement/tls13_x25519_key_agreement.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

SelectedNamedGroup selected(NamedGroup group) =>
    NamedGroupPolicy([group]).select(group.wireId);

void main() {
  group('properties', () {
    test('derivation is deterministic over random pairs', () {
      final gen = Gen.tuple2(Gen.bytes(32, 32), Gen.bytes(32, 32));
      _check(
        'determinism',
        checkProperty<(Uint8List, Uint8List)>(
          _b(13501),
          PbtOptions(numTests: 200, seed: _b(13501)),
          (rng) => gen.sample(rng),
          (t) {
            String run(Uint8List output) {
              try {
                final secret = deriveX25519SharedSecret(
                  selected(NamedGroup.x25519),
                  t.$1,
                  t.$2,
                  output,
                );
                final hex = secret.asBytes
                    .map((b) => b.toRadixString(16).padLeft(2, '0'))
                    .join();
                secret.dispose();
                return 'ok:$hex';
              } on KeyAgreementError catch (e) {
                return 'err:$e';
              }
            }

            final first = Uint8List.fromList(List.filled(32, 0xa5));
            final second = Uint8List.fromList(List.filled(32, 0xa5));
            final a = run(first);
            final b = run(second);
            if (a != b) {
              return false;
            }
            // Failures leave both outputs at the sentinel.
            if (a.startsWith('err:')) {
              return first.every((byte) => byte == 0xa5) &&
                  second.every((byte) => byte == 0xa5);
            }
            return true;
          },
        ),
      );
    });

    test('non-32 peer lengths wrap the policy error', () {
      final gen = Gen.tuple2(
        Gen.bytes(32, 32),
        Gen.integer(_b(0), _b(40)),
      );
      _check(
        'length gate',
        checkProperty<(Uint8List, BigInt)>(
          _b(13502),
          PbtOptions(numTests: 400, seed: _b(13502)),
          (rng) => gen.sample(rng),
          (t) {
            final length = t.$2.toInt();
            final peer = Uint8List(length);
            final output = Uint8List.fromList(List.filled(32, 0xa5));
            try {
              final secret = deriveX25519SharedSecret(
                selected(NamedGroup.x25519),
                t.$1,
                peer,
                output,
              );
              secret.dispose();
              return length == 32;
            } on KeyAgreementError catch (e) {
              if (length == 32) {
                // Only primitive rejection remains.
                return e.kind == const PeerPublicKeyRejected();
              }
              return e.kind ==
                      const NamedGroupPolicyViolation(
                        InvalidKeyExchangeLength(),
                      ) &&
                  output.every((byte) => byte == 0xa5);
            }
          },
        ),
      );
    });

    test('error renderings embed the kind spelling', () {
      final gen = Gen.integer(_b(0), _b(2));
      _check(
        'rendering shape',
        checkProperty<BigInt>(
          _b(13503),
          PbtOptions(numTests: 100, seed: _b(13503)),
          (rng) => gen.sample(rng),
          (pick) {
            // Fixed table: the three kind spellings.
            final cases = <KeyAgreementErrorKind, String>{
              const UnsupportedSelectedGroup(): 'UnsupportedSelectedGroup',
              const NamedGroupPolicyViolation(InvalidKeyExchangeLength()):
                  'NamedGroupPolicy(InvalidKeyExchangeLength)',
              const PeerPublicKeyRejected(): 'PeerPublicKeyRejected',
            };
            final kind = cases.keys.elementAt(pick.toInt());
            return '${KeyAgreementError(kind)}' ==
                'TLS 1.3 key-agreement error ${cases[kind]}';
          },
        ),
      );
    });
  });
}
