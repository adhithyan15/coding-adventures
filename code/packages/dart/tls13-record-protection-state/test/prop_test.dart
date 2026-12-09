/// Property tests for `coding_adventures_tls13_record_protection_state`
/// over the in-lane `pbt` package: full sequence walks with
/// twin determinism, exhaustion stickiness, and reservation
/// snapshot independence. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_record_protection_state/tls13_record_protection_state.dart';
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

SelectedCipherSuite _selected(CipherSuite suite, int recordLimit) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(recordLimit));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

int _next(List<int> state) {
  state[0] = (state[0] * 1103515245 + 12345) & 0x7fffffff;
  return state[0];
}

RecordProtectionState _state(
  SelectedCipherSuite selected,
  Uint8List secret,
) {
  final hash = selected.parameters.hkdfHash == HkdfHash.sha384
      ? FixedHkdfHash.sha384
      : FixedHkdfHash.sha256;
  final prk = HkdfPrk.importExact(hash, secret);
  final storage = TrafficKeyMaterialStorage(selected);
  return RecordProtectionState(
    deriveTrafficKeyMaterial(prk, storage),
  );
}

void main() {
  group('properties', () {
    test('twin walks agree and exhaust stickily', () {
      // ((suiteIdx, limit), seed).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(2)),
          Gen.integer(_b(1), _b(50)),
        ),
        Gen.integer(_b(0), _b(999)),
      );
      _check(
        'walk determinism',
        checkProperty<((BigInt, BigInt), BigInt)>(
          _b(17601),
          PbtOptions(numTests: 200, seed: _b(17601)),
          (rng) => gen.sample(rng),
          (t) {
            final suite = _suites[t.$1.$1.toInt() % _suites.length];
            final limit = t.$1.$2.toInt();
            final selected = _selected(suite, limit);
            final hashLen =
                selected.parameters.hkdfHash == HkdfHash.sha384 ? 48 : 32;
            final state = [t.$2.toInt() + 1];
            final secret = Uint8List.fromList([
              for (var i = 0; i < hashLen; i++) _next(state) % 256,
            ]);

            final first = _state(selected, secret);
            final second = _state(selected, Uint8List.fromList(secret));
            final firstChain = <String>[];
            final secondChain = <String>[];
            for (var sequence = 0; sequence < limit; sequence++) {
              if (first.recordsUsed != sequence) return false;
              if (first.remainingRecords != limit - sequence) return false;
              final a = first.reserveNext();
              final b = second.reserveNext();
              if (a.sequenceNumber != sequence) return false;
              if (b.sequenceNumber != sequence) return false;
              firstChain.add(a.nonce.join(','));
              secondChain.add(b.nonce.join(','));
              if (a.key.join(',') != b.key.join(',')) return false;
            }
            if (firstChain.join(';') != secondChain.join(';')) return false;
            // Nonces across a walk are pairwise distinct.
            if (firstChain.toSet().length != limit) return false;
            for (final twin in [first, second]) {
              if (twin.recordsUsed != limit) return false;
              if (twin.remainingRecords != 0) return false;
              for (var attempt = 0; attempt < 2; attempt++) {
                try {
                  twin.reserveNext();
                  return false;
                } on RecordProtectionStateError catch (error) {
                  if (error != RecordProtectionStateError.sequenceExhausted) {
                    return false;
                  }
                }
              }
              if (twin.recordsUsed != limit) return false;
            }
            return true;
          },
        ),
      );
    });

    test('retained reservations survive the rest of the walk', () {
      // ((suiteIdx, limit), seed).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(2)),
          Gen.integer(_b(2), _b(30)),
        ),
        Gen.integer(_b(0), _b(999)),
      );
      _check(
        'snapshot independence',
        checkProperty<((BigInt, BigInt), BigInt)>(
          _b(17602),
          PbtOptions(numTests: 200, seed: _b(17602)),
          (rng) => gen.sample(rng),
          (t) {
            final suite = _suites[t.$1.$1.toInt() % _suites.length];
            final limit = t.$1.$2.toInt();
            final selected = _selected(suite, limit);
            final hashLen =
                selected.parameters.hkdfHash == HkdfHash.sha384 ? 48 : 32;
            final state = [t.$2.toInt() + 1];
            final secret = Uint8List.fromList([
              for (var i = 0; i < hashLen; i++) _next(state) % 256,
            ]);

            // Retained walk: hold every reservation.
            final held = _state(selected, secret);
            final reservations = [
              for (var i = 0; i < limit; i++) held.reserveNext(),
            ];
            // Dropped walk: same inputs, immediate release.
            final dropped = _state(selected, Uint8List.fromList(secret));
            for (var sequence = 0; sequence < limit; sequence++) {
              final fresh = dropped.reserveNext();
              final kept = reservations[sequence];
              if (kept.sequenceNumber != sequence) return false;
              if (kept.nonce.join(',') != fresh.nonce.join(',')) {
                return false;
              }
              if (kept.key.join(',') != fresh.key.join(',')) return false;
            }
            return true;
          },
        ),
      );
    });
  });
}
