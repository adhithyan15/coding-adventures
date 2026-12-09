/// Property tests for `coding_adventures_rsa_pkcs1_v1_5_sha512`,
/// using the in-lane `pbt` package: canonical acceptance,
/// single-fault detection, check ordering, and determinism — all
/// with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_rsa_pkcs1_v1_5_sha512/rsa_pkcs1_v1_5_sha512.dart';
import 'package:test/test.dart';

import 'mirror_test.dart' show digestInfoPrefix;

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Uint8List _encode(int padding, Uint8List digest) => Uint8List.fromList([
      0x00,
      0x01,
      for (var i = 0; i < padding; i++) 0xff,
      0x00,
      ...digestInfoPrefix,
      ...digest,
    ]);

void main() {
  group('properties', () {
    test('canonical_messages_validate', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.from(8), BigInt.from(300)),
        Gen.list(64, 64, Gen.integer(BigInt.zero, BigInt.from(255))),
      );
      _check(
        'acceptance',
        checkProperty<(BigInt, List<BigInt>)>(
          BigInt.from(7801),
          PbtOptions(numTests: 200, seed: BigInt.from(7801)),
          (rng) => gen.sample(rng),
          (t) {
            final digest =
                Uint8List.fromList([for (final b in t.$2) b.toInt()]);
            try {
              final evidence = validateSha512EncodedMessage(
                  _encode(t.$1.toInt(), digest), digest);
              return evidence == const ValidatedSha512EncodedMessage();
            } on Sha512EncodedMessageError {
              return false;
            }
          },
        ),
      );
    });

    test('single_faults_reject_with_stable_kinds', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.from(8), BigInt.from(64)),
        Gen.integer(BigInt.zero, BigInt.from(5)),
      );
      _check(
        'faults',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(7802),
          PbtOptions(numTests: 200, seed: BigInt.from(7802)),
          (rng) => gen.sample(rng),
          (t) {
            final padding = t.$1.toInt();
            final fault = t.$2.toInt();
            final digest = Uint8List(64);
            final encoded = _encode(padding, digest);
            final expected = switch (fault) {
              0 => () {
                  encoded[0] ^= 0x01;
                  return const InvalidBlockHeader();
                }(),
              1 => () {
                  encoded[2] ^= 0x01;
                  return const InvalidPadding();
                }(),
              2 => () {
                  encoded[2 + padding] ^= 0x01;
                  return const InvalidSeparator();
                }(),
              3 => () {
                  encoded[3 + padding] ^= 0x01;
                  return const InvalidDigestInfo();
                }(),
              _ => () {
                  encoded[encoded.length - 1] ^= 0x01;
                  return const DigestMismatch();
                }(),
            };
            try {
              validateSha512EncodedMessage(encoded, digest);
            } on Sha512EncodedMessageError catch (e) {
              return e.kind == expected;
            }
            return false;
          },
        ),
      );
    });

    test('short_inputs_always_report_too_short', () {
      final gen = Gen.integer(
          BigInt.zero, BigInt.from(minimumEncodedMessageLength - 1));
      _check(
        'short',
        checkProperty<BigInt>(
          BigInt.from(7803),
          PbtOptions(numTests: 200, seed: BigInt.from(7803)),
          (rng) => gen.sample(rng),
          (k) {
            try {
              validateSha512EncodedMessage(Uint8List(k.toInt()), Uint8List(64));
            } on Sha512EncodedMessageError catch (e) {
              return e.kind is EncodedMessageTooShort;
            }
            return false;
          },
        ),
      );
    });

    test('validation_is_deterministic', () {
      final gen = Gen.tuple2(
        Gen.list(0, 160, Gen.integer(BigInt.zero, BigInt.from(255))),
        Gen.list(64, 64, Gen.integer(BigInt.zero, BigInt.from(255))),
      );
      _check(
        'determinism',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(7804),
          PbtOptions(numTests: 200, seed: BigInt.from(7804)),
          (rng) => gen.sample(rng),
          (t) {
            final encoded =
                Uint8List.fromList([for (final b in t.$1) b.toInt()]);
            final digest =
                Uint8List.fromList([for (final b in t.$2) b.toInt()]);
            String run() {
              try {
                validateSha512EncodedMessage(encoded, digest);
                return 'OK';
              } on Sha512EncodedMessageError catch (e) {
                return 'ERR $e';
              }
            }

            return run() == run();
          },
        ),
      );
    });
  });
}
