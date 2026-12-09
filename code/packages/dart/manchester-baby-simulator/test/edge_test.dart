/// Edge tests for `manchester_baby_simulator`: byte-exact
/// renderings (the differential re-verifies the full spellings
/// against the reference binary), equality, constructor
/// validation, unrepresentable inputs, and wrap boundaries.
library;

import 'dart:typed_data';

import 'package:coding_adventures_manchester_baby_simulator/manchester_baby_simulator.dart';
import 'package:test/test.dart';

int _stpFor(int operand) => encodeInstruction(BabyFunction.stop, operand);

Uint8List _word(int value) => Uint8List.fromList([
      value & 0xff,
      (value >> 8) & 0xff,
      (value >> 16) & 0xff,
      (value >> 24) & 0xff,
    ]);

void main() {
  group('edges', () {
    test('debug renderings are byte-exact', () {
      expect(
        '${BabySimulator()}',
        'BabySimulator { store: [${List<int>.filled(32, 0).join(', ')}], '
            'accumulator: 0, ci: 31, halted: false }',
      );
      expect(
        '${BabySimulator().getState()}',
        'BabyState { store: [${List<int>.filled(32, 0).join(', ')}], '
            'accumulator: 0, ci: 31, halted: false }',
      );

      final simulator = BabySimulator();
      simulator.load(_word(_stpFor(0)), 0);
      final trace = simulator.step();
      expect(
        '$trace',
        'StepTrace { pc_before: 31, pc_after: 0, instruction: ${_stpFor(0)}, '
            'mnemonic: "STP", description: "STP @ line 0" }',
      );
      expect(
        '${BabySimulator().execute(_word(_stpFor(0)), 10)}',
        'ExecutionResult { halted: true, steps: 1, '
            'final_state: ${BabySimulator().execute(_word(_stpFor(0)), 10).finalState}, '
            'traces: [$trace] }',
      );

      expect(const Halted().debugName, 'Halted');
      expect(
        const InvalidOrigin(32).debugName,
        'InvalidOrigin { origin: 32 }',
      );
      expect(
        '${const InvalidOrigin(32)}',
        'store origin 32 is outside the 0..32 range',
      );
      expect(
        const MaxStepsExceeded(9).debugName,
        'MaxStepsExceeded { max_steps: 9 }',
      );
      expect(
        '${const MaxStepsExceeded(9)}',
        'maximum execution step count 9 exceeded',
      );

      final functions = {
        BabyFunction.jump: 'Jump',
        BabyFunction.jumpRelative: 'JumpRelative',
        BabyFunction.loadNegative: 'LoadNegative',
        BabyFunction.store: 'Store',
        BabyFunction.subtract: 'Subtract',
        BabyFunction.alternateSubtract: 'AlternateSubtract',
        BabyFunction.compare: 'Compare',
        BabyFunction.stop: 'Stop',
      };
      for (final entry in functions.entries) {
        expect(entry.key.debugName, entry.value);
      }
      expect(storeWords, 32);
    });

    test('state factory validates fixed array bounds', () {
      BabyState good() => BabyState(
            store: List<int>.filled(32, 0),
            accumulator: 0,
            ci: 0,
            halted: false,
          );
      expect(good().ci, 0);

      expect(
        () => BabyState(
          store: List<int>.filled(31, 0),
          accumulator: 0,
          ci: 0,
          halted: false,
        ),
        throwsArgumentError,
      );
      expect(
        () => BabyState(
          store: List<int>.filled(33, 0),
          accumulator: 0,
          ci: 0,
          halted: false,
        ),
        throwsArgumentError,
      );
      final badWord = List<int>.filled(32, 0);
      badWord[3] = 0x100000000;
      expect(
        () => BabyState(
          store: badWord,
          accumulator: 0,
          ci: 0,
          halted: false,
        ),
        throwsArgumentError,
      );
      final negativeWord = List<int>.filled(32, 0);
      negativeWord[0] = -1;
      expect(
        () => BabyState(
          store: negativeWord,
          accumulator: 0,
          ci: 0,
          halted: false,
        ),
        throwsArgumentError,
      );
      expect(
        () => BabyState(
          store: List<int>.filled(32, 0),
          accumulator: 0x100000000,
          ci: 0,
          halted: false,
        ),
        throwsArgumentError,
      );
      expect(
        () => BabyState(
          store: List<int>.filled(32, 0),
          accumulator: -1,
          ci: 0,
          halted: false,
        ),
        throwsArgumentError,
      );
      expect(
        () => BabyState(
          store: List<int>.filled(32, 0),
          accumulator: 0,
          ci: 256,
          halted: false,
        ),
        throwsArgumentError,
      );
      expect(
        () => BabyState(
          store: List<int>.filled(32, 0),
          accumulator: 0,
          ci: -1,
          halted: false,
        ),
        throwsArgumentError,
      );
    });

    test('unrepresentable inputs fail loud', () {
      final simulator = BabySimulator();
      try {
        simulator.load(_word(1), -1);
        fail('expected an error');
      } on BabyError catch (error) {
        expect(error, const InvalidOrigin(-1));
      }
      expect(
        () => simulator.run(-1),
        throwsArgumentError,
      );
      try {
        simulator.execute(_word(_stpFor(0)), 0);
        fail('expected an error');
      } on BabyError catch (error) {
        expect(error, const MaxStepsExceeded(0));
      }
      expect(simulator.getState().halted, isFalse);
    });

    test('accumulator sign boundaries', () {
      BabyState withAccumulator(int value) => BabyState(
            store: List<int>.filled(32, 0),
            accumulator: value,
            ci: 0,
            halted: false,
          );
      expect(withAccumulator(0).accumulatorSigned, 0);
      expect(withAccumulator(0x7fffffff).accumulatorSigned, 2147483647);
      expect(withAccumulator(0x80000000).accumulatorSigned, -2147483648);
      expect(withAccumulator(0xffffffff).accumulatorSigned, -1);
    });

    test('encode masks operands and indexes functions', () {
      expect(encodeInstruction(BabyFunction.jump, 0), 0);
      expect(encodeInstruction(BabyFunction.stop, 0), 0xe000);
      expect(
        encodeInstruction(BabyFunction.store, 0xff),
        encodeInstruction(BabyFunction.store, 31),
      );
      for (var index = 0; index < 8; index++) {
        final function = BabyFunction.values[index];
        expect(encodeInstruction(function, 0), index << 13);
      }
    });

    test('values compare by shape', () {
      // StepTrace: each conjunct falsified in turn.
      StepTrace firstOf(Uint8List program) {
        final simulator = BabySimulator();
        simulator.load(program, 0);
        return simulator.step();
      }

      final stpTrace = firstOf(_word(_stpFor(0)));
      final stpTwin = firstOf(_word(_stpFor(0)));
      expect(stpTrace, stpTwin);
      expect(stpTrace.hashCode, stpTwin.hashCode);
      expect(stpTrace == 'StepTrace', isFalse);

      final secondStepProgram = Uint8List.fromList([
        ..._word(encodeInstruction(BabyFunction.loadNegative, 28)),
        ..._word(_stpFor(0)),
      ]);
      final simulator = BabySimulator();
      simulator.load(secondStepProgram, 0);
      simulator.step();
      final secondTrace = simulator.step();
      // pcBefore differs (0 vs 31).
      expect(stpTrace == secondTrace, isFalse);

      final jumpProgram = Uint8List.fromList([
        ..._word(encodeInstruction(BabyFunction.jump, 28)),
        ...List<int>.filled(28 * 4 - 4, 0),
        ..._word(5),
      ]);
      final jumpTrace = firstOf(jumpProgram);
      // Same pcBefore (31), different pcAfter (5 vs 0).
      expect(jumpTrace.pcBefore, 31);
      expect(stpTrace == jumpTrace, isFalse);

      final ldnTrace = firstOf(
        _word(encodeInstruction(BabyFunction.loadNegative, 0)),
      );
      // Same pcs (31, 0), different instruction.
      expect(ldnTrace.pcBefore, 31);
      expect(ldnTrace.pcAfter, 0);
      expect(stpTrace == ldnTrace, isFalse);

      // ExecutionResult: steps, then traces, then final state.
      final oneStep = BabySimulator().execute(_word(_stpFor(0)), 10);
      final oneStepTwin = BabySimulator().execute(_word(_stpFor(0)), 10);
      expect(oneStep, oneStepTwin);
      expect(oneStep.hashCode, oneStepTwin.hashCode);
      expect(oneStep == 'ExecutionResult', isFalse);

      final twoStepProgram = Uint8List.fromList([
        ..._word(encodeInstruction(BabyFunction.loadNegative, 28)),
        ..._word(_stpFor(0)),
      ]);
      final twoStep = BabySimulator().execute(twoStepProgram, 10);
      expect(oneStep == twoStep, isFalse);

      final op5 = BabySimulator().execute(_word(_stpFor(5)), 10);
      // Same step count, different traces.
      expect(op5.steps, 1);
      expect(oneStep == op5, isFalse);

      final loaded = BabySimulator();
      loaded.load(_word(_stpFor(0)), 0);
      loaded.load(_word(99), 5);
      final withData = loaded.run(10);
      // Same traces, different final store.
      expect(withData.traces.length, oneStep.traces.length);
      for (var i = 0; i < withData.traces.length; i++) {
        expect(withData.traces[i], oneStep.traces[i]);
      }
      expect(oneStep == withData, isFalse);

      // Simulator and state equality.
      final a = BabySimulator();
      final b = BabySimulator();
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a == 'BabySimulator', isFalse);
      b.step();
      expect(a == b, isFalse);

      final stateA = BabyState(
        store: List<int>.filled(32, 1),
        accumulator: 2,
        ci: 3,
        halted: true,
      );
      final stateB = BabyState(
        store: List<int>.filled(32, 1),
        accumulator: 2,
        ci: 3,
        halted: true,
      );
      expect(stateA, stateB);
      expect(stateA.hashCode, stateB.hashCode);
      expect(
        stateA ==
            BabyState(
              store: List<int>.filled(32, 1),
              accumulator: 9,
              ci: 3,
              halted: true,
            ),
        isFalse,
      );
      expect(
        stateA ==
            BabyState(
              store: List<int>.filled(32, 1),
              accumulator: 2,
              ci: 4,
              halted: true,
            ),
        isFalse,
      );
      expect(
        stateA ==
            BabyState(
              store: List<int>.filled(32, 1),
              accumulator: 2,
              ci: 3,
              halted: false,
            ),
        isFalse,
      );
      final diffStore = List<int>.filled(32, 1);
      diffStore[0] = 2;
      expect(
        stateA ==
            BabyState(
              store: diffStore,
              accumulator: 2,
              ci: 3,
              halted: true,
            ),
        isFalse,
      );
      expect(stateA == 'BabyState', isFalse);

      // Error equality.
      expect(const Halted(), const Halted());
      expect(const Halted().hashCode, const Halted().hashCode);
      expect(const Halted() == const InvalidOrigin(0), isFalse);
      expect(
        const InvalidOrigin(1),
        const InvalidOrigin(1),
      );
      expect(
        const InvalidOrigin(1) == const InvalidOrigin(2),
        isFalse,
      );
      expect(
        const InvalidOrigin(1).hashCode,
        const InvalidOrigin(1).hashCode,
      );
      expect(
        const MaxStepsExceeded(1),
        const MaxStepsExceeded(1),
      );
      expect(
        const MaxStepsExceeded(1) == const MaxStepsExceeded(2),
        isFalse,
      );
      expect(
        const MaxStepsExceeded(1).hashCode,
        const MaxStepsExceeded(1).hashCode,
      );
    });

    test('jrp wraps forward across the line boundary', () {
      final store = List<int>.filled(storeWords, 0);
      store[0] = encodeInstruction(BabyFunction.jumpRelative, 28);
      store[28] = 30;
      store[31] = _stpFor(0);

      final result = BabySimulator().execute(_image(store), 10);
      expect(result.finalState.ci, 31);
      expect(result.steps, 2);
    });

    test('all mnemonics spell exactly', () {
      Uint8List programFor(BabyFunction function, int operand) {
        final store = List<int>.filled(storeWords, 0);
        store[0] = encodeInstruction(function, operand);
        store[1] = _stpFor(0);
        store[28] = 0;
        return _image(store);
      }

      final cases = {
        BabyFunction.jump: 'JMP 28',
        BabyFunction.jumpRelative: 'JRP 28',
        BabyFunction.loadNegative: 'LDN 28',
        BabyFunction.store: 'STO 28',
        BabyFunction.subtract: 'SUB 28',
        BabyFunction.alternateSubtract: 'SUB 28',
        BabyFunction.compare: 'CMP',
        BabyFunction.stop: 'STP',
      };
      for (final entry in cases.entries) {
        final simulator = BabySimulator();
        // A single step only observes the first trace, so jump
        // targets need no halting follow-up.
        if (entry.key == BabyFunction.jump ||
            entry.key == BabyFunction.jumpRelative) {
          final store = List<int>.filled(storeWords, 0);
          store[0] = encodeInstruction(entry.key, 28);
          store[1] = _stpFor(0);
          store[28] = 1;
          simulator.load(_image(store), 0);
        } else {
          simulator.load(programFor(entry.key, 28), 0);
        }
        final trace = simulator.step();
        expect(trace.mnemonic, entry.value);
        expect(trace.description, '${entry.value} @ line 0');
      }
    });
  });
}

Uint8List _image(List<int> store) {
  final bytes = <int>[];
  for (final value in store) {
    bytes.addAll(_word(value));
  }
  return Uint8List.fromList(bytes);
}
