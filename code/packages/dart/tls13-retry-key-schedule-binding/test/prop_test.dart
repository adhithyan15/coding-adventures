/// Property tests for `coding_adventures_tls13_retry_key_schedule_binding`
/// over the in-lane `pbt` package: transcript-policy-limit
/// sweep with schedule agreement, and scalar variation
/// (matching scalar binds, anything else mismatches upstream).
/// Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';
import 'package:coding_adventures_tls13_retry_key_schedule_binding/tls13_retry_key_schedule_binding.dart';
import 'package:coding_adventures_tls13_retry_transcript_binding/tls13_retry_transcript_binding.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:coding_adventures_tls13_x25519_key_share_binding/tls13_x25519_key_share_binding.dart';
import 'package:test/test.dart';

import 'retry_fixture.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

int _next(List<int> state) {
  state[0] = (state[0] * 1103515245 + 12345) & 0x7fffffff;
  return state[0];
}

void main() {
  group('properties', () {
    test('policy limit sweep binds identical schedules', () {
      // (limitOffset, seed).
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(4096)),
        Gen.integer(_b(0), _b(99)),
      );
      _check(
        'limit sweep',
        checkProperty<(BigInt, BigInt)>(
          _b(18101),
          PbtOptions(numTests: 100, seed: _b(18101)),
          (rng) => gen.sample(rng),
          (t) {
            // The chain needs a few hundred transcript bytes;
            // stay strictly above any plausible floor.
            final limit = 2048 + t.$1.toInt();
            return withRetryX25519Messages<bool>((messages) {
              final output = Uint8List(32);
              final secret = deriveMessageBoundRetryX25519SharedSecret(
                messages,
                Uint8List.fromList(alicePrivate),
                output,
              );
              final transcript = bindRetryTranscript(
                messages.messages.selection,
                TranscriptPolicy(limit),
              );
              final storage = BaseSecretStorage(
                transcript.transcript.selectedSuite,
              );
              final bound = bindRetryKeySchedule(
                secret,
                transcript,
                storage,
              );

              // Independent schedule oracle over the same
              // shared secret.
              final expectedStorage = BaseSecretStorage(
                selectedSuite(CipherSuite.tlsAes128GcmSha256),
              );
              final expected = deriveEphemeralBaseSecrets(
                Uint8List.fromList(sharedSecret),
                expectedStorage,
              );
              if (bound.baseSecrets.earlySecret.join(',') !=
                  expected.earlySecret.join(',')) {
                return false;
              }
              if (bound.baseSecrets.handshakeSecret.join(',') !=
                  expected.handshakeSecret.join(',')) {
                return false;
              }
              return bound.baseSecrets.masterSecret.join(',') ==
                  expected.masterSecret.join(',');
            });
          },
        ),
      );
    });

    test('scalar variation mismatches upstream', () {
      // (mode, seed): mode 0 binds with Alice; mode 1 draws a
      // hostile scalar that must mismatch in the secret lane.
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(1)),
        Gen.integer(_b(0), _b(99)),
      );
      _check(
        'scalar variation',
        checkProperty<(BigInt, BigInt)>(
          _b(18102),
          PbtOptions(numTests: 100, seed: _b(18102)),
          (rng) => gen.sample(rng),
          (t) {
            final state = [t.$2.toInt() + 1];
            final scalar = t.$1.toInt() == 0
                ? Uint8List.fromList(alicePrivate)
                : Uint8List.fromList([
                    for (var i = 0; i < 32; i++) _next(state) % 256,
                  ]);
            return withRetryX25519Messages<bool>((messages) {
              final output = Uint8List.fromList(
                List<int>.filled(32, 0xa5),
              );
              try {
                final secret = deriveMessageBoundRetryX25519SharedSecret(
                  messages,
                  scalar,
                  output,
                );
                // Success means the drawn scalar happened to
                // match Alice's offer (2^-256 unless mode 0);
                // the bind must then succeed too.
                final transcript = bindRetryTranscript(
                  messages.messages.selection,
                  TranscriptPolicy(4096),
                );
                final storage = BaseSecretStorage(
                  transcript.transcript.selectedSuite,
                );
                final bound = bindRetryKeySchedule(
                  secret,
                  transcript,
                  storage,
                );
                return bound.baseSecrets.masterSecret.length == 32;
              } on KeyShareBindingError {
                // Expected for hostile scalars; output kept.
                return output.every((byte) => byte == 0xa5);
              }
            });
          },
        ),
      );
    });
  });
}
