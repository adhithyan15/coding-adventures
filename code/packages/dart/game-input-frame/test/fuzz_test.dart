/// Fuzz campaign for `coding_adventures_game_input_frame`
/// over the in-lane `fuzz` package: hostile u64-band values
/// and change streams must match the reference model and be
/// deterministic. Fixed seeds. (The reference VER06 campaign
/// is mirrored separately.)
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart' as fz;
import 'package:coding_adventures_game_input_frame/game_input_frame.dart';
import 'package:test/test.dart';

import 'support.dart' as s;

int _at(Uint8List input, int k) => input[k % input.length];

BigInt _u64(Uint8List input, int Function() b) {
  var v = BigInt.zero;
  for (var i = 0; i < 8; i++) {
    v |= BigInt.from(b()) << (8 * i);
  }
  return v;
}

int _i16(Uint8List input, int Function() b) {
  final u = b() | (b() << 8);
  return u >= 0x8000 ? u - 0x10000 : u;
}

fz.FuzzOutcome _target(Uint8List input, fz.CoverageBitmap cov) {
  if (input.isEmpty) {
    return const fz.OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  var j = 0;
  int b() {
    final v = _at(input, j);
    j++;
    return v;
  }

  String run() {
    final mark = j;
    j = 0;
    try {
      // Hostile prior state: full-width player/held, any axes.
      final player = (b() << 24) | (b() << 16) | (b() << 8) | b();
      final previous = InputState(
        playerId: PlayerId(player),
        heldButtons: b() % 5 == 0 ? s.u64max : _u64(input, b),
        axes: [for (var i = 0; i < 16; i++) _i16(input, b)],
      );
      final tick = b() % 5 == 0 ? s.u64max : _u64(input, b);
      // Hostile change stream with boundary-heavy ids.
      final count = b() % 20 == 0 ? 256 + (b() % 3) : b() % 40;
      final changes = <ActionChange>[];
      for (var i = 0; i < count; i++) {
        cov.recordEdge(32 + (b() % 16));
        if (b() % 2 == 0) {
          final slot = switch (b() % 6) {
            0 => 63,
            1 => 64,
            2 => 255,
            3 => 0,
            _ => b(),
          };
          changes.add(s.button(slot, b() % 2 == 0));
        } else {
          final slot = switch (b() % 6) {
            0 => 15,
            1 => 16,
            2 => 255,
            3 => 0,
            _ => b(),
          };
          final value = switch (b() % 6) {
            0 => -32768,
            1 => -32767,
            2 => 32767,
            3 => 0,
            _ => _i16(input, b),
          };
          changes.add(s.axis(slot, value));
        }
      }
      final actual = s.tryReduce(previous, tick, changes);
      final expected = s.referenceReduce(previous, tick, changes);
      if (actual != expected) {
        return 'MODEL-MISMATCH:$actual:$expected';
      }
      return 'ok:$actual';
    } finally {
      j = mark;
    }
  }

  try {
    final a = run();
    final b2 = run();
    if (a != b2) {
      return const fz.OutcomeCrash('nondeterministic', ['run']);
    }
    if (a.startsWith('MODEL-MISMATCH')) {
      return const fz.OutcomeCrash('model-mismatch', ['model']);
    }
    return const fz.OutcomePass();
  } on ArgumentError {
    return const fz.OutcomePass();
  }
}

void main() {
  group('fuzz', () {
    test('hostile inputs match the reference model', () {
      final report = fz.fuzzTarget(
        [
          Uint8List.fromList([63, 1, 15, 255, 255, 0, 16, 0]),
          Uint8List.fromList(List.filled(12, 0xff)),
          Uint8List.fromList([0, 64, 8, 16, 255, 255, 1, 0]),
        ],
        fz.FuzzOptions(maxIterations: 600, seed: BigInt.from(19807)),
        _target,
      );
      expect(
        report.crashes,
        isEmpty,
        reason: 'crashes: ${report.crashes.map((c) => c.signature).join(',')}',
      );
      expect(report.totalEdges, greaterThan(0));
    });
  });
}
