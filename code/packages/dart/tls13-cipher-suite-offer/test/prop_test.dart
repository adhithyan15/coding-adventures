/// Property tests for
/// `coding_adventures_tls13_cipher_suite_offer`, using the
/// in-lane `pbt` package: offer validation, encoding shape,
/// and selection binding — all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_cipher_suite_offer/tls13_cipher_suite_offer.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

CipherSuitePolicy _policyFor(List<CipherSuite> suites) => CipherSuitePolicy([
      for (final suite in suites)
        CipherSuitePolicyEntry(suite, BigInt.from(1 << 20)),
    ]);

final List<CipherSuite> _allSuites = CipherSuite.values;

void main() {
  group('properties', () {
    test('offers validate exactly the reviewed rules', () {
      final gen = Gen.tuple2(
        Gen.list(0, 6, Gen.integer(_b(0), _b(0xffff))),
        Gen.integer(_b(0), _b(7)),
      );
      _check(
        'validation model',
        checkProperty<(List<BigInt>, BigInt)>(
          _b(13901),
          PbtOptions(numTests: 400, seed: _b(13901)),
          (rng) => gen.sample(rng),
          (t) {
            final wireIds = [for (final w in t.$1) w.toInt()];
            // Policy mask bit i allows suite i (nonzero picks).
            final mask = t.$2.toInt();
            final suites = [
              for (var i = 0; i < 3; i++)
                if (mask & (1 << i) != 0) _allSuites[i]
            ];
            if (suites.isEmpty) {
              return true; // No policy to validate against.
            }
            final policy = _policyFor(suites);

            CipherSuiteOfferError? expected;
            if (wireIds.isEmpty) {
              expected = const EmptyOffer();
            } else if (wireIds.length > 64) {
              expected = const TooManyCipherSuites();
            } else if (wireIds.toSet().length != wireIds.length) {
              expected = const DuplicateOfferCipherSuite();
            } else {
              var authorized = false;
              for (final id in wireIds) {
                try {
                  policy.select(id);
                  authorized = true;
                } on PolicyError {
                  // Not authorized; keep scanning.
                }
              }
              if (!authorized) {
                expected = const NoPolicyAuthorizedCipherSuite();
              }
            }
            try {
              final offer = ClientCipherSuiteOffer(wireIds, policy);
              if (expected != null) {
                return false;
              }
              return offer.length == wireIds.length &&
                  !offer.isEmpty &&
                  offer.encodedLength == 2 + wireIds.length * 2;
            } on CipherSuiteOfferError catch (error) {
              return error == expected;
            }
          },
        ),
      );
    });

    test('encodings match the vector model', () {
      final gen = Gen.list(1, 6, Gen.integer(_b(0), _b(0xffff)));
      _check(
        'encoding model',
        checkProperty<List<BigInt>>(
          _b(13902),
          PbtOptions(numTests: 400, seed: _b(13902)),
          (rng) => gen.sample(rng),
          (ids) {
            // Distinct ids including one authorized suite.
            final wireIds = <int>[0x1301];
            for (final id in ids) {
              final v = id.toInt();
              if (!wireIds.contains(v)) {
                wireIds.add(v);
              }
            }
            final policy = _policyFor(_allSuites);
            final offer = ClientCipherSuiteOffer(wireIds, policy);
            final expected = Uint8List.fromList([
              ((wireIds.length * 2) >> 8) & 0xff,
              (wireIds.length * 2) & 0xff,
              for (final id in wireIds) ...[(id >> 8) & 0xff, id & 0xff],
            ]);
            final output = Uint8List.fromList(
              List.filled(expected.length + 2, 0xa5),
            );
            final length = offer.encode(output);
            if (length != expected.length) {
              return false;
            }
            for (var i = 0; i < expected.length; i++) {
              if (output[i] != expected[i]) {
                return false;
              }
            }
            return output[expected.length] == 0xa5 &&
                output[expected.length + 1] == 0xa5;
          },
        ),
      );
    });

    test('selection binds offer membership and policy', () {
      final gen = Gen.tuple2(
        Gen.list(1, 6, Gen.integer(_b(0), _b(0xffff))),
        Gen.integer(_b(0), _b(0xffff)),
      );
      _check(
        'selection model',
        checkProperty<(List<BigInt>, BigInt)>(
          _b(13903),
          PbtOptions(numTests: 400, seed: _b(13903)),
          (rng) => gen.sample(rng),
          (t) {
            final wireIds = <int>[0x1301];
            for (final id in t.$1) {
              final v = id.toInt();
              if (!wireIds.contains(v)) {
                wireIds.add(v);
              }
            }
            // Policy allows only AES-128.
            final policy = _policyFor([CipherSuite.tlsAes128GcmSha256]);
            final offer = ClientCipherSuiteOffer(wireIds, policy);
            final selection = t.$2.toInt();
            try {
              final selected = offer.validateServerSelection(selection);
              return wireIds.contains(selection) &&
                  selected.parameters.suite == CipherSuite.tlsAes128GcmSha256 &&
                  selected.recordLimit == BigInt.from(1 << 20);
            } on CipherSuiteOfferError catch (e) {
              if (!wireIds.contains(selection)) {
                return e == const UnofferedServerSelection();
              }
              // Offered but not AES-128: the policy rejection
              // preserves the underlying category.
              if (e is! PolicyRejectedServerSelection) {
                return false;
              }
              try {
                policy.select(selection);
                return false;
              } on PolicyError catch (expected) {
                return e.error == expected;
              }
            }
          },
        ),
      );
    });
  });
}
