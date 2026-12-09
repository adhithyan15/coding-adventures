/// Property tests for `coding_adventures_game_input_frame`
/// over the in-lane `pbt` package: split/union laws, disjoint
/// commutativity, and passthrough invariants over random
/// walks. Fixed seeds. (The reference VER05 campaign is
/// mirrored separately.)
library;

import 'package:coding_adventures_game_input_frame/game_input_frame.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

import 'support.dart' as s;

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

void main() {
  group('properties', () {
    test('splitting preserves levels and unions edges', () {
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(9999)),
        Gen.integer(_b(0), _b(40)),
      );
      _check(
        'split union',
        checkProperty<(BigInt, BigInt)>(
          _b(19801),
          PbtOptions(numTests: 200, seed: _b(19801)),
          (rng) => gen.sample(rng),
          (t) {
            final rng = s.XorShift(
              BigInt.from(t.$1.toInt() + 1) * BigInt.from(1000003),
            );
            final previous = s.validState(rng);
            final changes = s.validChanges(rng, t.$2.toInt(), 7);
            final whole = reduceFrame(previous, rng.next(), changes);
            final split = changes.length ~/ 2;
            final first = reduceFrame(
              previous,
              whole.tick,
              changes.sublist(0, split),
            );
            final middle = InputState(
              playerId: first.playerId,
              heldButtons: first.heldButtons,
              axes: List.of(first.axes),
            );
            final second = reduceFrame(
              middle,
              whole.tick,
              changes.sublist(split),
            );
            return second.heldButtons == whole.heldButtons &&
                _axesEqual(second.axes, whole.axes) &&
                (first.pressedButtons | second.pressedButtons) ==
                    whole.pressedButtons &&
                (first.releasedButtons | second.releasedButtons) ==
                    whole.releasedButtons;
          },
        ),
      );
    });

    test('disjoint changes commute', () {
      _check(
        'commute',
        checkProperty<BigInt>(
          _b(19802),
          PbtOptions(numTests: 200, seed: _b(19802)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final rng = s.XorShift(
              BigInt.from(seed.toInt() + 1) * BigInt.from(7919),
            );
            final previous = s.validState(rng);
            // Disjoint button slots commute.
            final a = rng.below(64);
            var b = rng.below(64);
            if (b == a) {
              b = (b + 1) % 64;
            }
            final left = reduceFrame(previous, s.b(1), [
              s.button(a, true),
              s.button(b, true),
            ]);
            final right = reduceFrame(previous, s.b(1), [
              s.button(b, true),
              s.button(a, true),
            ]);
            if (left != right) {
              return false;
            }
            // A button and an axis commute.
            final c = rng.below(64);
            final d = rng.below(16);
            final v = rng.axisDraw();
            final l2 = reduceFrame(previous, s.b(1), [
              s.button(c, true),
              s.axis(d, v),
            ]);
            final r2 = reduceFrame(previous, s.b(1), [
              s.axis(d, v),
              s.button(c, true),
            ]);
            return l2 == r2;
          },
        ),
      );
    });

    test('player tick and untouched axes pass through', () {
      _check(
        'passthrough',
        checkProperty<BigInt>(
          _b(19803),
          PbtOptions(numTests: 200, seed: _b(19803)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final rng = s.XorShift(
              BigInt.from(seed.toInt() + 1) * BigInt.from(104729),
            );
            final previous = s.validState(rng);
            final tick = rng.next();
            final changes = s.validChanges(rng, rng.below(10), 7);
            final frame = reduceFrame(previous, tick, changes);
            if (frame.playerId != previous.playerId || frame.tick != tick) {
              return false;
            }
            // Untouched axis slots carry forward exactly.
            final touched = <int>{};
            for (final change in changes) {
              if (change is ActionAxis) {
                touched.add(change.actionId.value);
              }
            }
            for (var slot = 0; slot < 16; slot++) {
              if (!touched.contains(slot) &&
                  frame.axes[slot] != previous.axes[slot]) {
                return false;
              }
            }
            // Edge masks never exceed the held vocabulary.
            final vocab = previous.heldButtons | frame.heldButtons;
            if (frame.pressedButtons & ~vocab != BigInt.zero ||
                frame.releasedButtons & ~vocab != BigInt.zero) {
              return false;
            }
            return true;
          },
        ),
      );
    });
  });
}

bool _axesEqual(List<int> a, List<int> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}
