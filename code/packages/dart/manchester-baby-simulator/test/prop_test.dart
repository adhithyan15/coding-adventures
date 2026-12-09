/// Property tests for `coding_adventures_manchester_baby_simulator`
/// over the in-lane `pbt` package: twin-run determinism with
/// trace-shape invariants, and load/store round-trips. Fixed
/// seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_manchester_baby_simulator/manchester_baby_simulator.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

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
    test('twin runs agree with well-formed traces', () {
      // (programLen, seed).
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(140)),
        Gen.integer(_b(0), _b(999)),
      );
      _check(
        'run determinism',
        checkProperty<(BigInt, BigInt)>(
          _b(18401),
          PbtOptions(numTests: 200, seed: _b(18401)),
          (rng) => gen.sample(rng),
          (t) {
            final state = [t.$2.toInt() + 1];
            final program = Uint8List.fromList([
              for (var i = 0; i < t.$1.toInt(); i++) _next(state) % 256,
            ]);

            String run() {
              try {
                final result = BabySimulator().execute(program, 300);
                final traceCheck = result.traces.every(
                  (trace) =>
                      trace.description ==
                      '${trace.mnemonic} @ line ${(trace.pcBefore + 1) & 31}',
                );
                if (!traceCheck) return 'bad-trace';
                if (result.traces.length != result.steps) {
                  return 'bad-count';
                }
                if (!result.halted) return 'unhalted';
                return 'ok:${result.finalState.accumulator}:${result.finalState.ci}:${result.steps}';
              } on BabyError catch (error) {
                return 'baby:${error.debugName}';
              }
            }

            return run() == run();
          },
        ),
      );
    });

    test('load stores little-endian words with exact counts', () {
      // ((byteLen, origin), seed).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(140)),
          Gen.integer(_b(0), _b(40)),
        ),
        Gen.integer(_b(0), _b(999)),
      );
      _check(
        'load round trip',
        checkProperty<((BigInt, BigInt), BigInt)>(
          _b(18402),
          PbtOptions(numTests: 200, seed: _b(18402)),
          (rng) => gen.sample(rng),
          (t) {
            final byteLen = t.$1.$1.toInt();
            final origin = t.$1.$2.toInt();
            final state = [t.$2.toInt() + 1];
            final program = Uint8List.fromList([
              for (var i = 0; i < byteLen; i++) _next(state) % 256,
            ]);
            final simulator = BabySimulator();
            if (origin >= storeWords) {
              try {
                simulator.load(program, origin);
                return false;
              } on BabyError catch (error) {
                return error == InvalidOrigin(origin);
              }
            }
            final loaded = simulator.load(program, origin);
            final completeWords = byteLen ~/ 4;
            final capacity = storeWords - origin;
            final wantLoaded =
                completeWords < capacity ? completeWords : capacity;
            if (loaded != wantLoaded) return false;
            final snapshot = simulator.getState();
            for (var i = 0; i < wantLoaded; i++) {
              final base = i * 4;
              final want = program[base] |
                  (program[base + 1] << 8) |
                  (program[base + 2] << 16) |
                  (program[base + 3] << 24);
              if (snapshot.store[origin + i] != want) return false;
            }
            // Untouched lines stay zero.
            for (var i = 0; i < origin; i++) {
              if (snapshot.store[i] != 0) return false;
            }
            for (var i = origin + wantLoaded; i < storeWords; i++) {
              if (snapshot.store[i] != 0) return false;
            }
            return true;
          },
        ),
      );
    });
  });
}
