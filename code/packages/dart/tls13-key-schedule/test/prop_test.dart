/// Property tests for `coding_adventures_tls13_key_schedule`
/// over the in-lane `pbt` package: determinism with an
/// independent Python-shaped oracle note, plus
/// wipe-before-validate. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

SelectedCipherSuite _selected(CipherSuite suite) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(4096));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

void main() {
  group('properties', () {
    test('derivation is deterministic with hash-bound lengths', () {
      // ((suiteIdx, secretLen), seed).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(2)),
          Gen.integer(_b(1), _b(64)),
        ),
        Gen.integer(_b(0), _b(999)),
      );
      const suites = [
        CipherSuite.tlsAes128GcmSha256,
        CipherSuite.tlsAes256GcmSha384,
        CipherSuite.tlsChacha20Poly1305Sha256,
      ];
      _check(
        'determinism',
        checkProperty<((BigInt, BigInt), BigInt)>(
          _b(17201),
          PbtOptions(numTests: 200, seed: _b(17201)),
          (rng) => gen.sample(rng),
          (t) {
            final suite = suites[t.$1.$1.toInt() % suites.length];
            final secretLength = t.$1.$2.toInt();
            var state = t.$2.toInt() + 1;
            int next() {
              state = (state * 1103515245 + 12345) & 0x7fffffff;
              return state;
            }

            final secret = Uint8List.fromList(
              [for (var i = 0; i < secretLength; i++) next() % 256],
            );
            final selected = _selected(suite);
            final first = deriveEphemeralBaseSecrets(
              secret,
              BaseSecretStorage(selected),
            );
            final second = deriveEphemeralBaseSecrets(
              Uint8List.fromList(secret),
              BaseSecretStorage(selected),
            );
            final wantLength =
                suite == CipherSuite.tlsAes256GcmSha384 ? 48 : 32;
            for (final secrets in [first, second]) {
              if (secrets.earlySecret.length != wantLength) return false;
              if (secrets.handshakeSecret.length != wantLength) return false;
              if (secrets.masterSecret.length != wantLength) return false;
              if (secrets.selectedSuite != selected) return false;
            }
            if (first.earlySecret.join(',') != second.earlySecret.join(',')) {
              return false;
            }
            if (first.handshakeSecret.join(',') !=
                second.handshakeSecret.join(',')) {
              return false;
            }
            if (first.masterSecret.join(',') != second.masterSecret.join(',')) {
              return false;
            }
            return true;
          },
        ),
      );
    });

    test('failing re-derive wipes prior secrets', () {
      // ((secretLen, failMode), seed).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(1), _b(32)),
          Gen.integer(_b(0), _b(1)),
        ),
        Gen.integer(_b(0), _b(999)),
      );
      _check(
        'wipe before validate',
        checkProperty<((BigInt, BigInt), BigInt)>(
          _b(17202),
          PbtOptions(numTests: 200, seed: _b(17202)),
          (rng) => gen.sample(rng),
          (t) {
            var state = t.$2.toInt() + 1;
            int next() {
              state = (state * 1103515245 + 12345) & 0x7fffffff;
              return state;
            }

            final secret = Uint8List.fromList(
              [for (var i = 0; i < t.$1.$1.toInt(); i++) next() % 256],
            );
            final storage = BaseSecretStorage(
              _selected(CipherSuite.tlsAes128GcmSha256),
            );
            final first = deriveEphemeralBaseSecrets(secret, storage);
            if (first.masterSecret.every((byte) => byte == 0)) {
              // A zero schedule is possible in principle;
              // skip rather than assert.
              return true;
            }
            final bad = t.$1.$2.toInt() == 0
                ? Uint8List(0)
                : Uint8List.fromList(
                    List<int>.filled(maxSharedSecretLength + 1, 0x77),
                  );
            try {
              deriveEphemeralBaseSecrets(bad, storage);
              return false;
            } on KeyScheduleError {
              // Expected; the retained views must read zeros.
            }
            if (!first.earlySecret.every((byte) => byte == 0)) return false;
            if (!first.handshakeSecret.every((byte) => byte == 0)) {
              return false;
            }
            if (!first.masterSecret.every((byte) => byte == 0)) return false;
            return true;
          },
        ),
      );
    });
  });
}
