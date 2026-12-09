/// Behavioral mirrors of the Rust `manchester_baby_simulator`
/// test suite: each `test` below matches one `#[test]` in
/// `tests/simulator.rs`.
library;

import 'dart:typed_data';

import 'package:coding_adventures_manchester_baby_simulator/manchester_baby_simulator.dart';
import 'package:test/test.dart';

int _stp = encodeInstruction(BabyFunction.stop, 0);

Uint8List _word(int value) => Uint8List.fromList([
      value & 0xff,
      (value >> 8) & 0xff,
      (value >> 16) & 0xff,
      (value >> 24) & 0xff,
    ]);

Uint8List _image(List<int> store) {
  final bytes = <int>[];
  for (final value in store) {
    bytes.addAll(_word(value));
  }
  return Uint8List.fromList(bytes);
}

int _instruction(BabyFunction function, int operand) =>
    encodeInstruction(function, operand);

void main() {
  group('mirrors', () {
    test('construction matches the power on state', () {
      final simulator = BabySimulator();
      final state = simulator.getState();

      expect(BabySimulator(), simulator);
      expect(state.store, List<int>.filled(storeWords, 0));
      expect(state.accumulator, 0);
      expect(state.ci, 31);
      expect(state.halted, isFalse);
    });

    test('load decodes complete little endian words', () {
      final simulator = BabySimulator();
      final loaded = simulator.load(
        Uint8List.fromList([0x78, 0x56, 0x34, 0x12, 0xaa]),
        4,
      );

      expect(loaded, 1);
      expect(simulator.getState().store[4], 0x12345678);
      expect(simulator.getState().store[5], 0);
    });

    test('load stops at the store boundary', () {
      final simulator = BabySimulator();
      final program = Uint8List.fromList([
        ..._word(11),
        ..._word(12),
        ..._word(13),
      ]);

      expect(simulator.load(program, 31), 1);
      expect(simulator.getState().store[31], 11);
    });

    test('load rejects an origin outside the store', () {
      final simulator = BabySimulator();

      try {
        simulator.load(_word(1), storeWords);
        fail('expected an error');
      } on BabyError catch (error) {
        expect(error, const InvalidOrigin(storeWords));
      }
    });

    test('stop halts in one step and returns a trace', () {
      final simulator = BabySimulator();
      simulator.load(_word(_stp), 0);

      final trace = simulator.step();
      expect(trace.pcBefore, 31);
      expect(trace.pcAfter, 0);
      expect(trace.instruction, _stp);
      expect(trace.mnemonic, 'STP');
      expect(trace.description.contains('line 0'), isTrue);
      expect(simulator.getState().halted, isTrue);
    });

    test('stepping a halted machine is an error', () {
      final simulator = BabySimulator();
      simulator.load(_word(_stp), 0);
      simulator.step();

      try {
        simulator.step();
        fail('expected an error');
      } on BabyError catch (error) {
        expect(error, const Halted());
      }
    });

    test('ldn negates with 32 bit wrapping', () {
      final store = List<int>.filled(storeWords, 0);
      store[0] = _instruction(BabyFunction.loadNegative, 28);
      store[1] = _stp;
      store[28] = 42;

      final result = BabySimulator().execute(_image(store), 10);
      expect(result.finalState.accumulator, 0xffffffd6);
      expect(result.finalState.accumulatorSigned, -42);
    });

    test('ldn of minimum integer wraps to itself', () {
      final store = List<int>.filled(storeWords, 0);
      store[0] = _instruction(BabyFunction.loadNegative, 28);
      store[1] = _stp;
      store[28] = 0x80000000;

      final result = BabySimulator().execute(_image(store), 10);
      expect(result.finalState.accumulator, 0x80000000);
      expect(result.finalState.accumulatorSigned, -2147483648);
    });

    test('sto can modify code or data', () {
      final store = List<int>.filled(storeWords, 0);
      store[0] = _instruction(BabyFunction.loadNegative, 28);
      store[1] = _instruction(BabyFunction.store, 29);
      store[2] = _stp;
      store[28] = 42;
      store[29] = 99;

      final result = BabySimulator().execute(_image(store), 10);
      expect(result.finalState.store[29], 0xffffffd6);
      expect(result.finalState.accumulator, 0xffffffd6);
    });

    test('both subtract encodings are equivalent', () {
      int run(BabyFunction function) {
        final store = List<int>.filled(storeWords, 0);
        store[0] = _instruction(function, 28);
        store[1] = _stp;
        store[28] = 7;
        return BabySimulator()
            .execute(_image(store), 10)
            .finalState
            .accumulator;
      }

      expect(run(BabyFunction.subtract), 0xfffffff9);
      expect(
        run(BabyFunction.alternateSubtract),
        run(BabyFunction.subtract),
      );
    });

    test('cmp skips the next instruction for a negative accumulator', () {
      final store = List<int>.filled(storeWords, 0);
      store[0] = _instruction(BabyFunction.loadNegative, 28);
      store[1] = _instruction(BabyFunction.compare, 0);
      store[2] = _instruction(BabyFunction.store, 31);
      store[3] = _stp;
      store[28] = 1;

      final result = BabySimulator().execute(_image(store), 10);
      expect(result.finalState.ci, 3);
      expect(result.finalState.store[31], 0);
    });

    test('cmp does not skip for zero or positive values', () {
      for (final data in [0, 0xffffffff]) {
        final store = List<int>.filled(storeWords, 0);
        store[0] = _instruction(BabyFunction.loadNegative, 28);
        store[1] = _instruction(BabyFunction.compare, 0);
        store[2] = _stp;
        store[3] = _instruction(BabyFunction.store, 31);
        store[28] = data;

        final result = BabySimulator().execute(_image(store), 10);
        expect(result.finalState.ci, 2);
      }
    });

    test('jmp uses the low five bits and obeys preincrement fetch', () {
      final store = List<int>.filled(storeWords, 0);
      store[0] = _instruction(BabyFunction.jump, 28);
      store[1] = _instruction(BabyFunction.store, 31);
      store[2] = _stp;
      store[28] = 0x22; // low five bits are 2; next fetch is therefore line 3
      store[3] = _stp;

      final result = BabySimulator().execute(_image(store), 10);
      expect(result.finalState.ci, 3);
      expect(result.steps, 2);
    });

    test('jrp accepts a twos complement backward displacement', () {
      final store = List<int>.filled(storeWords, 0);
      store[0] = _instruction(BabyFunction.jumpRelative, 28);
      store[28] = 0xffffffff; // -1: return CI to 31, then preincrement to 0

      try {
        BabySimulator().execute(_image(store), 7);
        fail('expected an error');
      } on BabyError catch (error) {
        expect(error, const MaxStepsExceeded(7));
      }
    });

    test('control instruction wraps from line 31 to line 0', () {
      final simulator = BabySimulator();
      simulator.load(_word(_stp), 0);

      expect(simulator.step().pcAfter, 0);
    });

    test('execute resets previous machine state', () {
      final simulator = BabySimulator();
      final first = List<int>.filled(storeWords, 0);
      first[0] = _instruction(BabyFunction.loadNegative, 28);
      first[1] = _stp;
      first[28] = 5;
      simulator.execute(_image(first), 10);

      final result = simulator.execute(_word(_stp), 10);
      expect(result.finalState.accumulator, 0);
      expect(result.finalState.store[28], 0);
    });

    test('reset clears store registers and halt state', () {
      final simulator = BabySimulator();
      simulator.load(_word(_stp), 0);
      simulator.step();
      simulator.reset();

      expect(simulator.getState(), BabySimulator().getState());
    });

    test('state snapshots are owned and stable', () {
      final simulator = BabySimulator();
      final before = simulator.getState();
      simulator.load(_word(0xdeadbeef), 0);

      expect(before.store[0], 0);
      expect(simulator.getState().store[0], 0xdeadbeef);
    });

    test('present instruction reads the word at ci', () {
      final simulator = BabySimulator();
      simulator.load(_word(_stp), 0);
      simulator.step();

      expect(simulator.getState().presentInstruction, _stp);
    });

    test('manually constructed state cannot index outside the store', () {
      final store = List<int>.filled(storeWords, 0);
      store[31] = 0x12345678;
      final state = BabyState(
        store: store,
        accumulator: 0,
        ci: 255,
        halted: false,
      );

      expect(state.presentInstruction, 0x12345678);
    });

    test('countdown program exercises a backward loop', () {
      final store = List<int>.filled(storeWords, 0);
      store[0] = _instruction(BabyFunction.loadNegative, 28);
      store[1] = _instruction(BabyFunction.subtract, 29);
      store[2] = _instruction(BabyFunction.compare, 0);
      store[3] = _stp;
      store[4] = _instruction(BabyFunction.jumpRelative, 30);
      store[28] = 3;
      store[29] = 0xffffffff;
      store[30] = 0xfffffffc;

      final result = BabySimulator().execute(_image(store), 100);
      expect(result.finalState.accumulator, 0);
      expect(result.finalState.ci, 3);
      expect(result.traces.length, result.steps);
    });

    test('errors have actionable messages', () {
      expect(
        '${const Halted()}',
        'the Manchester Baby is halted',
      );
      expect(
        '${const InvalidOrigin(32)}'.contains('32'),
        isTrue,
      );
      expect(
        '${const MaxStepsExceeded(9)}'.contains('9'),
        isTrue,
      );
    });
  });
}
