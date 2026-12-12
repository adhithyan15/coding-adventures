import 'dart:io';

import 'package:coding_adventures_logic_gates/coding_adventures_logic_gates.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

void _expectThrowsArgumentError(void Function() body) {
  try {
    body();
  } on ArgumentError {
    return;
  }
  throw BootstrapAssertionError('expected ArgumentError to be thrown');
}

void registerSequentialTests(Suite suite) {
  suite
    ..add('sequential/latches-and-flip-flops/sr-latch', (ctx) {
      expect(srLatch(1, 0) == (1, 0)).toBeTruthy();
      expect(srLatch(0, 1) == (0, 1)).toBeTruthy();
      expect(srLatch(0, 0, q: 1, qBar: 0) == (1, 0)).toBeTruthy();
      expect(srLatch(0, 0, q: 0, qBar: 1) == (0, 1)).toBeTruthy();
      expect(srLatch(1, 1) == (0, 0)).toBeTruthy();
      return const Pass();
    })
    ..add('sequential/latches-and-flip-flops/d-latch', (ctx) {
      expect(dLatch(1, 1) == (1, 0)).toBeTruthy();
      expect(dLatch(0, 1, q: 1, qBar: 0) == (0, 1)).toBeTruthy();
      expect(dLatch(0, 0, q: 1, qBar: 0) == (1, 0)).toBeTruthy();
      return const Pass();
    })
    ..add('sequential/latches-and-flip-flops/d-flip-flop', (ctx) {
      final low = dFlipFlop(1, 0);
      expect(low.$1).toBe(0);
      expect(low.$3.masterQ).toBe(1);
      final high = dFlipFlop(1, 1, state: low.$3);
      expect(high.$1).toBe(1);
      expect(high.$2).toBe(0);
      return const Pass();
    })
    ..add('sequential/latches-and-flip-flops/invalid-signals-rejected', (ctx) {
      _expectThrowsArgumentError(() => srLatch(2, 0));
      _expectThrowsArgumentError(() => dLatch(0, 2));
      _expectThrowsArgumentError(() => dFlipFlop(0, -1));
      return const Pass();
    })
    ..add('sequential/register/captures-and-holds', (ctx) {
      const data = [1, 0, 1, 1];
      final low = register(data, 0);
      final high = register(data, 1, state: low.$2);
      expect(high.$1).toEqual(data);
      final hold = register([0, 0, 0, 0], 0, state: high.$2);
      expect(hold.$1).toEqual(data);
      return const Pass();
    })
    ..add('sequential/register/validates-data-width-state', (ctx) {
      _expectThrowsArgumentError(() => register([], 0));
      _expectThrowsArgumentError(() => register([1, 2], 0));
      _expectThrowsArgumentError(() => register([1, 0], 0, width: 3));
      _expectThrowsArgumentError(
        () => register([1, 0], 0, state: [const FlipFlopState()]),
      );
      return const Pass();
    })
    ..add('sequential/shift-register/shifts-right', (ctx) {
      List<FlipFlopState>? state;
      for (final bit in [1, 0, 1, 1]) {
        final low = shiftRegister(bit, 0, state: state, width: 4);
        final high = shiftRegister(bit, 1, state: low.$3, width: 4);
        state = high.$3;
      }
      expect(state!.map((item) => item.slaveQ).toList()).toEqual([1, 1, 0, 1]);
      final low = shiftRegister(0, 0, state: state, width: 4);
      final high = shiftRegister(0, 1, state: low.$3, width: 4);
      expect(high.$2).toBe(1);
      expect(high.$1).toEqual([0, 1, 1, 0]);
      return const Pass();
    })
    ..add('sequential/shift-register/shifts-left', (ctx) {
      final low = shiftRegister(1, 0, width: 4, direction: 'left');
      final high = shiftRegister(
        1,
        1,
        state: low.$3,
        width: 4,
        direction: 'left',
      );
      expect(high.$1).toEqual([0, 0, 0, 1]);
      expect(high.$2).toBe(0);
      return const Pass();
    })
    ..add('sequential/shift-register/validates-direction-width-state', (ctx) {
      _expectThrowsArgumentError(() => shiftRegister(0, 0, width: 0));
      _expectThrowsArgumentError(() => shiftRegister(0, 0, direction: 'up'));
      _expectThrowsArgumentError(
        () => shiftRegister(0, 0, state: [const FlipFlopState()], width: 2),
      );
      return const Pass();
    })
    ..add('sequential/counter/counts-resets-wraps', (ctx) {
      CounterState? state;
      final values = <List<Bit>>[];
      for (var tick = 0; tick < 4; tick++) {
        final low = counter(0, state: state, width: 3);
        final high = counter(1, state: low.$2, width: 3);
        state = high.$2;
        values.add(high.$1);
      }
      expect(values).toEqual([
        [1, 0, 0],
        [0, 1, 0],
        [1, 1, 0],
        [0, 0, 1],
      ]);

      final resetLow = counter(0, reset: 1, state: state, width: 3);
      final resetHigh = counter(1, reset: 1, state: resetLow.$2, width: 3);
      expect(resetHigh.$1).toEqual([0, 0, 0]);

      state = null;
      for (var tick = 0; tick < 8; tick++) {
        final low = counter(0, state: state, width: 3);
        final high = counter(1, state: low.$2, width: 3);
        state = high.$2;
      }
      expect(state!.value).toEqual([0, 0, 0]);
      return const Pass();
    })
    ..add('sequential/counter/clock-low-holds-value', (ctx) {
      final state = CounterState(
        value: [1, 0],
        ffState: const [FlipFlopState(), FlipFlopState()],
      );
      final result = counter(0, state: state, width: 2);
      expect(result.$2.value).toEqual([1, 0]);
      return const Pass();
    })
    ..add('sequential/counter/validates-width-and-state-shape', (ctx) {
      _expectThrowsArgumentError(() => counter(0, width: 0));
      _expectThrowsArgumentError(
        () => counter(
          0,
          width: 2,
          state: CounterState(value: [0], ffState: const [FlipFlopState()]),
        ),
      );
      return const Pass();
    });
}

Future<void> main(List<String> args) async {
  final suite = Suite();
  registerSequentialTests(suite);
  exitCode = await runMain(suite, args);
}
