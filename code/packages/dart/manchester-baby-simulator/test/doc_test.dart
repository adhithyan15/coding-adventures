/// Documentation tests for
/// `coding_adventures_manchester_baby_simulator`: the README
/// snippet, exactly as written.
library;

import 'dart:typed_data';

import 'package:coding_adventures_manchester_baby_simulator/manchester_baby_simulator.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      // LDN 28; STP; minus the data word: negate 42, then halt.
      final program = Uint8List(128);
      final ldn = encodeInstruction(BabyFunction.loadNegative, 28);
      program[0] = ldn & 0xff;
      program[1] = (ldn >> 8) & 0xff;
      final stp = encodeInstruction(BabyFunction.stop, 0);
      program[4] = stp & 0xff;
      program[5] = (stp >> 8) & 0xff;
      program[28 * 4] = 42;

      final simulator = BabySimulator();
      final result = simulator.execute(program, 1000);
      final accumulator = result.finalState.accumulator;
      expect(accumulator, 0xffffffd6);
    });
  });
}
