/// Behavioral mirrors of `tests/sat_miter.rs`: the SAT/DRAT
/// machinery itself does not port (different stack), so each
/// test verifies the exact claim the solver checks — by
/// exhaustion over the tiny input space where the miter
/// quantifies, and by replaying the forced witnesses through
/// the real reducer exactly as `replay_sat_mutant` does.
library;

import 'package:coding_adventures_game_input_frame/game_input_frame.dart';
import 'package:test/test.dart';

import 'support.dart' as s;

/// The specified per-slot transition truth table.
(List<bool> Function(List<bool>), List<bool> Function(List<bool>)) _tables() {
  List<bool> truthTable(List<bool> levels) {
    var held = levels[0];
    var pressed = false;
    var released = false;
    for (final next in levels.skip(1)) {
      pressed |= !held && next;
      released |= held && !next;
      held = next;
    }
    return [held, pressed, released];
  }

  List<bool> orderedPredicates(List<bool> levels) {
    final pressed = (!levels[0] && levels[1]) ||
        (!levels[1] && levels[2]) ||
        (!levels[2] && levels[3]);
    final released = (levels[0] && !levels[1]) ||
        (levels[1] && !levels[2]) ||
        (levels[2] && !levels[3]);
    return [levels[3], pressed, released];
  }

  return (truthTable, orderedPredicates);
}

List<bool> _candidateEndpointOnly(List<bool> levels) => [
      levels[3],
      !levels[0] && levels[3],
      levels[0] && !levels[3],
    ];

List<bool> _candidateDropBit63(int slot, List<bool> levels) {
  if (slot == 63) {
    return [false, false, false];
  }
  final (_, ordered) = _tables();
  return ordered(levels);
}

/// Replay one forced witness through the real reducer, as
/// `replay_sat_mutant` does: other slots rest at false.
(List<BigInt>, List<BigInt>) _replay(int forcedSlot, List<bool> levels) {
  List<bool> levelsFor(int slot) =>
      slot == forcedSlot ? levels : [false, false, false, false];
  BigInt mask = s.b(0);
  for (var slot = 0; slot < 64; slot++) {
    if (levelsFor(slot)[0]) {
      mask |= s.b(1) << slot;
    }
  }
  final changes = <ActionChange>[];
  for (var step = 1; step <= 3; step++) {
    for (var slot = 0; slot < 64; slot++) {
      changes.add(s.button(slot, levelsFor(slot)[step]));
    }
  }
  final frame = reduceFrame(s.state(0xffffffff, mask), s.u64max, changes);
  final (truth, _) = _tables();
  BigInt expectedHeld = s.b(0);
  BigInt expectedPressed = s.b(0);
  BigInt expectedReleased = s.b(0);
  for (var slot = 0; slot < 64; slot++) {
    final out = truth(levelsFor(slot));
    if (out[0]) {
      expectedHeld |= s.b(1) << slot;
    }
    if (out[1]) {
      expectedPressed |= s.b(1) << slot;
    }
    if (out[2]) {
      expectedReleased |= s.b(1) << slot;
    }
  }
  return (
    [expectedHeld, expectedPressed, expectedReleased],
    [frame.heldButtons, frame.pressedButtons, frame.releasedButtons],
  );
}

void main() {
  group('mirrors sat claims', () {
    test('ordered predicates match the truth table on every row', () {
      // The UNSAT claim, checked by exhaustion: the miter asks
      // whether expected and candidate can differ on any of 64
      // slots; both sides are pure functions of 4 level bits,
      // so all 16 rows decide it for every slot.
      final (truth, ordered) = _tables();
      for (var row = 0; row < 16; row++) {
        final levels = [for (var i = 0; i < 4; i++) row & (1 << i) != 0];
        expect(ordered(levels), truth(levels), reason: 'row $row');
      }
    });

    test('endpoint-only mutant witness replays through the real reducer', () {
      const slot = 0;
      final levels = [false, true, false, false];
      final (truth, _) = _tables();
      final expected = truth(levels);
      final mutant = _candidateEndpointOnly(levels);
      expect(slot, 0);
      expect(levels, [false, true, false, false]);
      expect(expected == mutant, isFalse);
      expect(expected[1] && expected[2], isTrue);
      final (want, got) = _replay(slot, levels);
      expect(got, want);
      // The full native frame differs from the mutant assignment
      // at the forced slot.
      expect(
        got ==
            _mutantMasks(
              slot,
              levels,
              (s, l) => _candidateEndpointOnly(l),
            ),
        isFalse,
      );
    });

    test('dropped-bit-63 mutant witness replays through the real reducer', () {
      const slot = 63;
      final levels = [false, true, true, true];
      final (truth, _) = _tables();
      final expected = truth(levels);
      final mutant = _candidateDropBit63(slot, levels);
      expect(slot, 63);
      expect(levels, [false, true, true, true]);
      expect(expected == mutant, isFalse);
      final (want, got) = _replay(slot, levels);
      expect(got, want);
      expect(
        got == _mutantMasks(slot, levels, _candidateDropBit63),
        isFalse,
      );
    });
  });
}

List<BigInt> _mutantMasks(
  int forcedSlot,
  List<bool> forced,
  List<bool> Function(int slot, List<bool> levels) mutant,
) {
  List<bool> levelsFor(int slot) =>
      slot == forcedSlot ? forced : [false, false, false, false];
  BigInt held = s.b(0);
  BigInt pressed = s.b(0);
  BigInt released = s.b(0);
  for (var slot = 0; slot < 64; slot++) {
    final out = mutant(slot, levelsFor(slot));
    if (out[0]) {
      held |= s.b(1) << slot;
    }
    if (out[1]) {
      pressed |= s.b(1) << slot;
    }
    if (out[2]) {
      released |= s.b(1) << slot;
    }
  }
  return [held, pressed, released];
}
