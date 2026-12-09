/// Property tests for `coding_adventures_tls13_application_traffic_secrets`
/// over the in-lane `pbt` package: determinism with hash-bound
/// lengths and independent Derive-Secret agreement, plus
/// wipe-before-validate. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_hkdf/hkdf.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_application_traffic_secrets/tls13_application_traffic_secrets.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_hkdf_label/tls13_hkdf_label.dart';
import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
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

SelectedCipherSuite _selected(CipherSuite suite) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(4096));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

int _next(List<int> state) {
  state[0] = (state[0] * 1103515245 + 12345) & 0x7fffffff;
  return state[0];
}

void main() {
  group('properties', () {
    test('derivation is deterministic with hash-bound lengths', () {
      // ((suiteIdx, secretLen, msgLen), seed).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.tuple2(
            Gen.integer(_b(0), _b(2)),
            Gen.integer(_b(1), _b(64)),
          ),
          Gen.integer(_b(0), _b(40)),
        ),
        Gen.integer(_b(0), _b(999)),
      );
      _check(
        'determinism',
        checkProperty<(((BigInt, BigInt), BigInt), BigInt)>(
          _b(17301),
          PbtOptions(numTests: 200, seed: _b(17301)),
          (rng) => gen.sample(rng),
          (t) {
            final suite = _suites[t.$1.$1.$1.toInt() % _suites.length];
            final selected = _selected(suite);
            final state = [t.$2.toInt() + 1];
            final secret = Uint8List.fromList([
              for (var i = 0; i < t.$1.$1.$2.toInt(); i++) _next(state) % 256,
            ]);
            final before = Uint8List.fromList([
              for (var i = 0; i < t.$1.$2.toInt(); i++) _next(state) % 256,
            ]);
            final after = Uint8List.fromList([
              for (var i = 0; i < t.$1.$2.toInt(); i++) _next(state) % 256,
            ]);
            TranscriptHash snapshot() {
              final pending = PendingTls13Transcript(
                TranscriptPolicy(before.length + after.length + 1),
              );
              pending.update(before);
              final transcript = pending.select(selected);
              transcript.update(after);
              return transcript.snapshot();
            }

            final baseStorage = BaseSecretStorage(selected);
            final baseSecrets = deriveEphemeralBaseSecrets(secret, baseStorage);
            final snap = snapshot();
            final first = deriveApplicationTrafficSecrets(
              baseSecrets,
              snap,
              ApplicationTrafficSecretStorage(selected),
            );
            final second = deriveApplicationTrafficSecrets(
              deriveEphemeralBaseSecrets(
                Uint8List.fromList(secret),
                BaseSecretStorage(selected),
              ),
              snapshot(),
              ApplicationTrafficSecretStorage(selected),
            );

            final wantLength =
                suite == CipherSuite.tlsAes256GcmSha384 ? 48 : 32;
            for (final secrets in [first, second]) {
              if (secrets.clientSecret.length != wantLength) return false;
              if (secrets.serverSecret.length != wantLength) return false;
              if (secrets.selectedSuite != selected) return false;
            }
            if (first.clientSecret.join(',') != second.clientSecret.join(',')) {
              return false;
            }
            if (first.serverSecret.join(',') != second.serverSecret.join(',')) {
              return false;
            }

            // Independent Derive-Secret agreement on the first view.
            final fixedHash =
                wantLength == 48 ? FixedHkdfHash.sha384 : FixedHkdfHash.sha256;
            final prk = HkdfPrk.importExact(
              fixedHash,
              baseSecrets.masterSecret,
            );
            final expected = Uint8List(wantLength);
            deriveSecretFromTranscriptHashFixed(
              prk,
              Uint8List.fromList('c ap traffic'.codeUnits),
              snap.asBytes(),
              expected,
            );
            return first.clientSecret.join(',') == expected.join(',');
          },
        ),
      );
    });

    test('failing re-derive wipes prior secrets', () {
      // ((failMode, secretLen), seed).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(1)),
          Gen.integer(_b(1), _b(32)),
        ),
        Gen.integer(_b(0), _b(999)),
      );
      _check(
        'wipe before validate',
        checkProperty<((BigInt, BigInt), BigInt)>(
          _b(17302),
          PbtOptions(numTests: 200, seed: _b(17302)),
          (rng) => gen.sample(rng),
          (t) {
            final state = [t.$2.toInt() + 1];
            final secret = Uint8List.fromList([
              for (var i = 0; i < t.$1.$2.toInt(); i++) _next(state) % 256,
            ]);
            final selected = _selected(CipherSuite.tlsAes128GcmSha256);
            final storage = ApplicationTrafficSecretStorage(selected);
            final baseStorage = BaseSecretStorage(selected);
            final baseSecrets = deriveEphemeralBaseSecrets(secret, baseStorage);
            TranscriptHash snapshotFor(SelectedCipherSuite suite) {
              final pending = PendingTls13Transcript(TranscriptPolicy(8));
              pending.update(Uint8List.fromList([1, 2, 3]));
              final transcript = pending.select(suite);
              transcript.update(Uint8List.fromList([4, 5]));
              return transcript.snapshot();
            }

            final first = deriveApplicationTrafficSecrets(
              baseSecrets,
              snapshotFor(selected),
              storage,
            );
            if (first.clientSecret.every((byte) => byte == 0) &&
                first.serverSecret.every((byte) => byte == 0)) {
              // An all-zero pair is possible in principle;
              // skip rather than assert.
              return true;
            }
            try {
              if (t.$1.$1.toInt() == 0) {
                // Wrong-hash snapshot against the same storage.
                deriveApplicationTrafficSecrets(
                  baseSecrets,
                  snapshotFor(
                    _selected(CipherSuite.tlsAes256GcmSha384),
                  ),
                  storage,
                );
              } else {
                // Wrong-suite base secrets against the same storage.
                final other = _selected(CipherSuite.tlsAes256GcmSha384);
                deriveApplicationTrafficSecrets(
                  deriveEphemeralBaseSecrets(
                    Uint8List.fromList(secret),
                    BaseSecretStorage(other),
                  ),
                  snapshotFor(selected),
                  storage,
                );
              }
              return false;
            } on ApplicationTrafficSecretError {
              // Expected; the retained views must read zeros.
            }
            if (!first.clientSecret.every((byte) => byte == 0)) return false;
            if (!first.serverSecret.every((byte) => byte == 0)) return false;
            return true;
          },
        ),
      );
    });
  });
}
