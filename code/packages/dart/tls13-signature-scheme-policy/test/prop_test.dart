/// Property tests for
/// `coding_adventures_tls13_signature_scheme_policy`, using the
/// in-lane `pbt` package: wire-id totality, policy validation,
/// selection semantics, and determinism — all with fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_signature_scheme_policy/tls13_signature_scheme_policy.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

const _recognized = [0x0804, 0x0805, 0x0806];

void main() {
  group('properties', () {
    test('wire_ids_decode_exactly_or_fail_closed', () {
      final gen = Gen.integer(BigInt.from(-5000), BigInt.from(70000));
      _check(
        'wire-totality',
        checkProperty<BigInt>(
          BigInt.from(8201),
          PbtOptions(numTests: 500, seed: BigInt.from(8201)),
          (rng) => gen.sample(rng),
          (k) {
            final id = k.toInt();
            try {
              final scheme = SignatureScheme.fromWireId(id);
              return _recognized.contains(id) && scheme.wireId == id;
            } on UnknownSignatureScheme {
              return !_recognized.contains(id);
            }
          },
        ),
      );
    });

    test('policies_accept_exactly_valid_allowlists', () {
      final gen = Gen.list(0, 6, Gen.integer(BigInt.zero, BigInt.from(2)));
      _check(
        'policy-validation',
        checkProperty<List<BigInt>>(
          BigInt.from(8202),
          PbtOptions(numTests: 300, seed: BigInt.from(8202)),
          (rng) => gen.sample(rng),
          (indices) {
            final allowed = [
              for (final i in indices) SignatureScheme.values[i.toInt()]
            ];
            final hasDup = allowed.toSet().length != allowed.length;
            try {
              final policy = SignatureSchemePolicy(allowed);
              if (allowed.isEmpty || hasDup) {
                return false;
              }
              return policy.orderedSchemes.length == allowed.length;
            } on EmptyPolicy {
              return allowed.isEmpty;
            } on DuplicateSignatureScheme {
              return !allowed.isEmpty && hasDup;
            }
          },
        ),
      );
    });

    test('selection_matches_membership', () {
      final gen = Gen.tuple2(
        Gen.list(0, 3, Gen.integer(BigInt.zero, BigInt.from(2))),
        Gen.integer(BigInt.zero, BigInt.from(0xFFFF)),
      );
      _check(
        'selection',
        checkProperty<(List<BigInt>, BigInt)>(
          BigInt.from(8203),
          PbtOptions(numTests: 300, seed: BigInt.from(8203)),
          (rng) => gen.sample(rng),
          (t) {
            // Build a duplicate-free allowlist.
            final seen = <int>{};
            final allowed = <SignatureScheme>[];
            for (final i in t.$1) {
              if (seen.add(i.toInt())) {
                allowed.add(SignatureScheme.values[i.toInt()]);
              }
            }
            if (allowed.isEmpty) {
              return true;
            }
            final id = t.$2.toInt();
            final policy = SignatureSchemePolicy(allowed);
            try {
              final selected = policy.select(id);
              return allowed.contains(selected.scheme) &&
                  selected.scheme.wireId == id;
            } on UnknownSignatureScheme {
              return !_recognized.contains(id);
            } on DisallowedSignatureScheme {
              return _recognized.contains(id) &&
                  !allowed.contains(SignatureScheme.fromWireId(id));
            }
          },
        ),
      );
    });

    test('parameters_are_deterministic', () {
      final gen = Gen.integer(BigInt.zero, BigInt.from(2));
      _check(
        'determinism',
        checkProperty<BigInt>(
          BigInt.from(8204),
          PbtOptions(numTests: 100, seed: BigInt.from(8204)),
          (rng) => gen.sample(rng),
          (k) {
            final scheme = SignatureScheme.values[k.toInt()];
            return scheme.parameters == scheme.parameters &&
                scheme.parameters.hashCode == scheme.parameters.hashCode;
          },
        ),
      );
    });
  });
}
