/// Property tests for
/// `coding_adventures_tls13_handshake_reassembly`, using the
/// in-lane `pbt` package: the fragmentation model and the
/// failure-atomicity model. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_handshake/tls13_handshake.dart';
import 'package:coding_adventures_tls13_handshake_reassembly/tls13_handshake_reassembly.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

void main() {
  group('properties', () {
    test('fragmentation model over splits and capacities', () {
      // (body length, split count, storage extra, policy max).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(4)),
          Gen.integer(_b(0), _b(3)),
        ),
        Gen.tuple2(
          Gen.integer(_b(0), _b(4)),
          Gen.integer(_b(0), _b(3)),
        ),
      );
      const bodyLengths = [0, 1, 4, 16, 64];
      const splitCounts = [1, 2, 3, 5];
      const storageExtras = [-1, 0, 1, 8, 32];
      const policyMaxes = [3, 4, 16, 64, 0xffffff];
      _check(
        'fragmentation',
        checkProperty<((BigInt, BigInt), (BigInt, BigInt))>(
          _b(15501),
          PbtOptions(numTests: 400, seed: _b(15501)),
          (rng) => gen.sample(rng),
          (t) {
            final bodyLength = bodyLengths[t.$1.$1.toInt()];
            final splitCount = splitCounts[t.$1.$2.toInt()];
            final storageLength = tls13HandshakeHeaderLength +
                bodyLength +
                storageExtras[t.$2.$1.toInt()];
            final policyMax = policyMaxes[t.$2.$2.toInt()];
            if (storageLength < 0) {
              return true;
            }
            final body = Uint8List.fromList(
              List<int>.generate(bodyLength, (i) => (i * 7 + 1) & 0xff),
            );
            // Encode with an exact policy so framing always
            // succeeds; the reassembly policy under test varies.
            final wire = Uint8List(tls13HandshakeHeaderLength + bodyLength);
            encodeTls13Handshake(
              Tls13HandshakePolicy(
                [Tls13HandshakeType.finished],
                bodyLength,
              ),
              Tls13HandshakeType.finished,
              body,
              wire,
            );
            Tls13HandshakeReassembler? reassembler;
            try {
              reassembler = Tls13HandshakeReassembler(
                Tls13HandshakePolicy(
                  [Tls13HandshakeType.finished],
                  policyMax,
                ),
                Uint8List(storageLength),
              );
            } on ReassemblyError catch (error) {
              return error.kind is StorageTooSmall &&
                  storageLength < tls13HandshakeReassemblyMinStorageLength;
            }
            // Deterministic splits across the wire bytes.
            var totalConsumed = 0;
            var completed = false;
            for (var s = 0; s < splitCount; s++) {
              final start = (wire.length * s) ~/ splitCount;
              final end = (wire.length * (s + 1)) ~/ splitCount;
              final fragment = Uint8List.sublistView(wire, start, end);
              try {
                final progress =
                    reassembler.pushAuthenticatedRecordContent(fragment);
                totalConsumed += progress.consumed;
                if (progress.isComplete) {
                  completed = true;
                  if (progress is ReassemblyComplete) {
                    if (progress.message.body.length != bodyLength) {
                      return false;
                    }
                    for (var i = 0; i < bodyLength; i++) {
                      if (progress.message.body[i] != body[i]) {
                        return false;
                      }
                    }
                  }
                  break;
                }
              } on ReassemblyError catch (error) {
                // Only capacity failures are possible here:
                // the framed message is policy-shaped except
                // for the ceiling and the storage size.
                if (bodyLength > policyMax) {
                  return error.kind is HandshakeFraming;
                }
                return error.kind is MessageTooLargeForStorage &&
                    tls13HandshakeHeaderLength + bodyLength > storageLength;
              }
            }
            if (bodyLength > policyMax ||
                tls13HandshakeHeaderLength + bodyLength > storageLength) {
              return !completed;
            }
            return completed && totalConsumed == wire.length;
          },
        ),
      );
    });

    test('failure atomicity model over hostile pushes', () {
      // (input length, input fill, storage length).
      final gen = Gen.tuple3(
        Gen.integer(_b(0), _b(24)),
        Gen.integer(_b(0), _b(255)),
        Gen.integer(_b(4), _b(20)),
      );
      _check(
        'atomicity',
        checkProperty<(BigInt, BigInt, BigInt)>(
          _b(15502),
          PbtOptions(numTests: 400, seed: _b(15502)),
          (rng) => gen.sample(rng),
          (t) {
            final inputLength = t.$1.toInt();
            final fill = t.$2.toInt();
            final storageLength = t.$3.toInt();
            final policy = Tls13HandshakePolicy(
              [Tls13HandshakeType.finished],
              16,
            );
            final storage = Uint8List.fromList(
              List<int>.filled(storageLength, 0xcc),
            );
            final reassembler = Tls13HandshakeReassembler(policy, storage);
            final input = Uint8List.fromList(
              List<int>.generate(inputLength, (i) => (fill + i) & 0xff),
            );
            try {
              reassembler.pushAuthenticatedRecordContent(
                Uint8List.fromList(input),
              );
              return true;
            } on ReassemblyError {
              // Failures clear the initialized prefix: zeros
              // form a prefix, untouched fill follows.
              var seenFill = false;
              for (var i = 0; i < storageLength; i++) {
                if (storage[i] == 0xcc) {
                  seenFill = true;
                } else if (storage[i] != 0 || seenFill) {
                  return false;
                }
              }
              // And the reassembler takes a fresh message
              // (or reports the too-small storage again).
              final wire = Uint8List.fromList([20, 0, 0, 1, 0x42]);
              try {
                final progress =
                    reassembler.pushAuthenticatedRecordContent(wire);
                return progress.isComplete && storageLength >= 5;
              } on ReassemblyError catch (recovery) {
                return recovery.kind is MessageTooLargeForStorage &&
                    storageLength < 5;
              }
            }
          },
        ),
      );
    });
  });
}
