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

void registerCombinationalTests(Suite suite) {
  suite
    ..add('combinational/multiplexers/mux2-and-mux4-lsb-first', (ctx) {
      expect(mux2(0, 1, 0)).toBe(0);
      expect(mux2(0, 1, 1)).toBe(1);
      final inputs = [0, 1, 0, 1];
      for (var index = 0; index < 4; index++) {
        expect(
          mux4(inputs[0], inputs[1], inputs[2], inputs[3], [
            index & 1,
            index >> 1,
          ]),
        ).toBe(inputs[index]);
      }
      return const Pass();
    })
    ..add('combinational/multiplexers/muxN-selects-2-8-16', (ctx) {
      expect(muxN([1, 0], [0])).toBe(1);
      expect(mux8([0, 0, 0, 0, 0, 1, 0, 0], [1, 0, 1])).toBe(1);
      final inputs = List<Bit>.generate(16, (index) => index == 13 ? 1 : 0);
      expect(muxN(inputs, [1, 0, 1, 1])).toBe(1);
      return const Pass();
    })
    ..add('combinational/multiplexers/muxN-validates-shape-and-signals', (ctx) {
      _expectThrowsArgumentError(() => muxN([0, 1, 0], [0, 1]));
      _expectThrowsArgumentError(() => muxN([0, 1, 0, 1], [0]));
      _expectThrowsArgumentError(() => muxN([0, 2], [0]));
      return const Pass();
    })
    ..add('combinational/routing/demux-routes-single-output', (ctx) {
      expect(demux(1, [0])).toEqual([1, 0]);
      expect(demux(1, [1, 0])).toEqual([0, 1, 0, 0]);
      expect(demuxN(1, [1, 1], 4)).toEqual([0, 0, 0, 1]);
      expect(demux(0, [1, 1])).toEqual([0, 0, 0, 0]);
      return const Pass();
    })
    ..add('combinational/routing/decoder-one-hot-patterns', (ctx) {
      for (var index = 0; index < 8; index++) {
        final bits = [index & 1, (index >> 1) & 1, (index >> 2) & 1];
        final output = decoder(bits);
        expect(output.where((bit) => bit == 1).length).toBe(1);
        expect(output[index]).toBe(1);
      }
      return const Pass();
    })
    ..add('combinational/routing/encoder-inverse-of-decoder', (ctx) {
      for (var index = 0; index < 8; index++) {
        final oneHot = List<Bit>.filled(8, 0)..[index] = 1;
        expect(encoder(oneHot)).toEqual([
          index & 1,
          (index >> 1) & 1,
          (index >> 2) & 1,
        ]);
      }
      return const Pass();
    })
    ..add('combinational/routing/encoder-requires-one-hot-power-of-two', (ctx) {
      _expectThrowsArgumentError(() => encoder([0, 0, 0, 0]));
      _expectThrowsArgumentError(() => encoder([1, 1, 0, 0]));
      _expectThrowsArgumentError(() => encoder([1, 0, 0]));
      return const Pass();
    })
    ..add('combinational/routing/priority-encoder-highest-active', (ctx) {
      for (final testCase in [
        (inputs: [0, 0, 0, 0], encoded: [0, 0], valid: 0),
        (inputs: [1, 1, 1, 0], encoded: [0, 1], valid: 1),
        (inputs: [1, 0, 0, 1], encoded: [1, 1], valid: 1),
      ]) {
        final result = priorityEncoder(testCase.inputs);
        expect(result.$1).toEqual(testCase.encoded);
        expect(result.$2).toBe(testCase.valid);
      }
      return const Pass();
    })
    ..add('combinational/routing/tri-state-high-impedance-null', (ctx) {
      expect(triState(1, 1)).toBe(1);
      expect(triState(0, 1)).toBe(0);
      expect(triState(1, 0)).toBeNull();
      return const Pass();
    });
}

Future<void> main(List<String> args) async {
  final suite = Suite();
  registerCombinationalTests(suite);
  exitCode = await runMain(suite, args);
}
