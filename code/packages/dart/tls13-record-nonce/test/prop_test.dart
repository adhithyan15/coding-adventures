/// Property tests for `coding_adventures_tls13_record_nonce`,
/// using the in-lane `pbt` package: the reservation model,
/// determinism, state independence, and fixed renderings — all
/// with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_record_nonce/tls13_record_nonce.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

List<int> _expectedNonce(List<int> iv, int sequence) {
  final nonce = List<int>.from(iv);
  for (var index = 0; index < 8; index++) {
    nonce[nonce.length - 8 + index] ^= (sequence >> (8 * (7 - index))) & 0xff;
  }
  return nonce;
}

bool _bytesEqual(Uint8List a, List<int> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var index = 0; index < a.length; index++) {
    if (a[index] != b[index]) {
      return false;
    }
  }
  return true;
}

const _messages = [
  'invalid TLS record IV length',
  'invalid TLS record limit',
  'TLS static IV length mismatch',
  'TLS nonce output length mismatch',
  'TLS record sequence exhausted',
];

void main() {
  group('properties', () {
    test('reservations_match_the_xor_model', () {
      final ivGen = Gen.list(8, 16, Gen.integer(BigInt.zero, BigInt.from(255)));
      final limitGen = Gen.integer(BigInt.one, BigInt.from(20));
      final gen = Gen.tuple2(ivGen, limitGen);
      _check(
        'reserve-model',
        checkProperty<(List<BigInt>, BigInt)>(
          BigInt.from(10401),
          PbtOptions(numTests: 300, seed: BigInt.from(10401)),
          (rng) => gen.sample(rng),
          (pair) {
            final iv = [for (final b in pair.$1) b.toInt()];
            final limit = pair.$2.toInt();
            final state = RecordNonceSequence(NoncePolicy(iv.length, limit));
            final ivBytes = Uint8List.fromList(iv);
            for (var sequence = 0; sequence < limit; sequence++) {
              final output = Uint8List(iv.length);
              final reservation = state.reserveNextNonce(ivBytes, output);
              if (reservation.sequenceNumber != sequence) {
                return false;
              }
              if (!_bytesEqual(output, _expectedNonce(iv, sequence))) {
                return false;
              }
              if (state.recordsUsed != sequence + 1 ||
                  state.remainingRecords != limit - sequence - 1) {
                return false;
              }
            }
            try {
              state.reserveNextNonce(ivBytes, Uint8List(iv.length));
              return false;
            } on NonceError catch (e) {
              return e is SequenceExhausted;
            }
          },
        ),
      );
    });

    test('reservation_is_deterministic', () {
      final ivGen = Gen.list(8, 16, Gen.integer(BigInt.zero, BigInt.from(255)));
      final limitGen = Gen.integer(BigInt.one, BigInt.from(20));
      final gen = Gen.tuple2(ivGen, limitGen);
      _check(
        'determinism',
        checkProperty<(List<BigInt>, BigInt)>(
          BigInt.from(10402),
          PbtOptions(numTests: 300, seed: BigInt.from(10402)),
          (rng) => gen.sample(rng),
          (pair) {
            final iv = [for (final b in pair.$1) b.toInt()];
            final limit = pair.$2.toInt();
            List<int> run() {
              final state = RecordNonceSequence(NoncePolicy(iv.length, limit));
              final ivBytes = Uint8List.fromList(iv);
              final output = Uint8List(iv.length);
              state.reserveNextNonce(ivBytes, output);
              return output.toList();
            }

            final a = run();
            final b = run();
            if (a.length != b.length) {
              return false;
            }
            for (var index = 0; index < a.length; index++) {
              if (a[index] != b[index]) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('states_advance_independently', () {
      final ivGen = Gen.list(8, 16, Gen.integer(BigInt.zero, BigInt.from(255)));
      final gen = Gen.tuple2(ivGen, Gen.integer(BigInt.zero, BigInt.from(10)));
      _check(
        'independence',
        checkProperty<(List<BigInt>, BigInt)>(
          BigInt.from(10403),
          PbtOptions(numTests: 300, seed: BigInt.from(10403)),
          (rng) => gen.sample(rng),
          (pair) {
            final iv = [for (final b in pair.$1) b.toInt()];
            final extra = pair.$2.toInt();
            final policy = NoncePolicy(iv.length, 20 + extra);
            final first = RecordNonceSequence(policy);
            final second = RecordNonceSequence(policy);
            final ivBytes = Uint8List.fromList(iv);
            for (var index = 0; index < extra; index++) {
              first.reserveNextNonce(ivBytes, Uint8List(iv.length));
            }
            second.reserveNextNonce(ivBytes, Uint8List(iv.length));
            return first.recordsUsed == extra &&
                second.recordsUsed == 1 &&
                first.remainingRecords == 20 &&
                second.remainingRecords == 19 + extra;
          },
        ),
      );
    });

    test('renderings_are_fixed_messages', () {
      final ivGen = Gen.list(8, 16, Gen.integer(BigInt.zero, BigInt.from(255)));
      final limitGen = Gen.integer(BigInt.one, BigInt.from(20));
      final gen = Gen.tuple2(ivGen, limitGen);
      _check(
        'fixed-text',
        checkProperty<(List<BigInt>, BigInt)>(
          BigInt.from(10404),
          PbtOptions(numTests: 300, seed: BigInt.from(10404)),
          (rng) => gen.sample(rng),
          (pair) {
            final iv = [for (final b in pair.$1) b.toInt()];
            final limit = pair.$2.toInt();
            final state = RecordNonceSequence(NoncePolicy(iv.length, limit));
            final text = state.toString();
            if (!text.startsWith('RecordNonceSequence { policy: ')) {
              return false;
            }
            try {
              state.reserveNextNonce(Uint8List(1), Uint8List(iv.length));
              return false;
            } on NonceError catch (e) {
              return _messages.contains(e.toString());
            }
          },
        ),
      );
    });
  });
}
