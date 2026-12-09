/// Property tests for `coding_adventures_tls13_traffic_key_material`
/// over the in-lane `pbt` package: determinism with
/// suite-bound lengths and independent `HKDF-Expand-Label`
/// agreement, plus wipe-before-validate. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_hkdf_label/tls13_hkdf_label.dart';
import 'package:coding_adventures_tls13_traffic_key_material/tls13_traffic_key_material.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

const _suites = [
  CipherSuite.tlsAes128GcmSha256,
  CipherSuite.tlsAes256GcmSha384,
  CipherSuite.tlsChacha20Poly1305Sha256,
];

SelectedCipherSuite _selected(CipherSuite suite, BigInt recordLimit) {
  final entry = CipherSuitePolicyEntry(suite, recordLimit);
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

int _next(List<int> state) {
  state[0] = (state[0] * 1103515245 + 12345) & 0x7fffffff;
  return state[0];
}

void main() {
  group('properties', () {
    test('derivation is deterministic with suite-bound lengths', () {
      // ((suiteIdx, recordLimit), seed).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(2)),
          Gen.integer(_b(1), _b(100000)),
        ),
        Gen.integer(_b(0), _b(999)),
      );
      _check(
        'determinism',
        checkProperty<((BigInt, BigInt), BigInt)>(
          _b(17501),
          PbtOptions(numTests: 200, seed: _b(17501)),
          (rng) => gen.sample(rng),
          (t) {
            final suite = _suites[t.$1.$1.toInt() % _suites.length];
            var limit = t.$1.$2.toInt();
            final maximum = suite.parameters.maximumRecordsPerKey.toInt();
            limit = 1 + (limit % maximum);
            final selected = _selected(suite, BigInt.from(limit));
            final parameters = selected.parameters;
            final hash = parameters.hkdfHash == HkdfHash.sha384
                ? FixedHkdfHash.sha384
                : FixedHkdfHash.sha256;
            final state = [t.$2.toInt() + 1];
            final secret = Uint8List.fromList([
              for (var i = 0; i < hash.hashLen; i++) _next(state) % 256,
            ]);

            final first = deriveTrafficKeyMaterial(
              HkdfPrk.importExact(hash, secret),
              TrafficKeyMaterialStorage(selected),
            );
            final second = deriveTrafficKeyMaterial(
              HkdfPrk.importExact(hash, Uint8List.fromList(secret)),
              TrafficKeyMaterialStorage(selected),
            );

            for (final material in [first, second]) {
              if (material.key.length != parameters.keyLength) return false;
              if (material.iv.length != parameters.ivLength) return false;
              if (material.selectedSuite != selected) return false;
              if (material.recordLimit != BigInt.from(limit)) return false;
            }
            if (first.key.join(',') != second.key.join(',')) return false;
            if (first.iv.join(',') != second.iv.join(',')) return false;

            // Independent HKDF-Expand-Label agreement on the
            // first view.
            final prk = HkdfPrk.importExact(hash, secret);
            final expectedKey = Uint8List(parameters.keyLength);
            final expectedIv = Uint8List(parameters.ivLength);
            hkdfExpandLabelFixed(
              prk,
              Uint8List.fromList('key'.codeUnits),
              Uint8List(0),
              expectedKey,
            );
            hkdfExpandLabelFixed(
              prk,
              Uint8List.fromList('iv'.codeUnits),
              Uint8List(0),
              expectedIv,
            );
            if (first.key.join(',') != expectedKey.join(',')) return false;
            return first.iv.join(',') == expectedIv.join(',');
          },
        ),
      );
    });

    test('failing re-derive wipes prior material', () {
      // (mode, seed): mode 0 wipes via wrong-hash PRK; mode 1
      // re-derives with a fresh PRK and must preserve equality.
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(1)),
        Gen.integer(_b(0), _b(999)),
      );
      _check(
        'wipe before validate',
        checkProperty<(BigInt, BigInt)>(
          _b(17502),
          PbtOptions(numTests: 200, seed: _b(17502)),
          (rng) => gen.sample(rng),
          (t) {
            final state = [t.$2.toInt() + 1];
            final selected = _selected(
              CipherSuite.tlsAes128GcmSha256,
              BigInt.from(64),
            );
            final storage = TrafficKeyMaterialStorage(selected);
            final secret = Uint8List.fromList([
              for (var i = 0; i < 32; i++) _next(state) % 256,
            ]);
            final first = deriveTrafficKeyMaterial(
              HkdfPrk.importExact(FixedHkdfHash.sha256, secret),
              storage,
            );
            if (first.key.every((byte) => byte == 0) &&
                first.iv.every((byte) => byte == 0)) {
              // An all-zero pair is possible in principle;
              // skip rather than assert.
              return true;
            }
            if (t.$1.toInt() == 0) {
              final wrong = HkdfPrk.importExact(
                FixedHkdfHash.sha384,
                Uint8List.fromList(
                  [for (var i = 0; i < 48; i++) _next(state) % 256],
                ),
              );
              try {
                deriveTrafficKeyMaterial(wrong, storage);
                return false;
              } on TrafficKeyMaterialError {
                // Expected; the retained views must read zeros.
              }
              if (!first.key.every((byte) => byte == 0)) return false;
              if (!first.iv.every((byte) => byte == 0)) return false;
              return true;
            }
            // Same-secret re-derive must reproduce the pair.
            final again = deriveTrafficKeyMaterial(
              HkdfPrk.importExact(
                FixedHkdfHash.sha256,
                Uint8List.fromList(secret),
              ),
              storage,
            );
            return again.key.join(',') == first.key.join(',') &&
                again.iv.join(',') == first.iv.join(',');
          },
        ),
      );
    });
  });
}
