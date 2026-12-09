/// Behavioral mirrors of `tests/property_fuzz.rs` tests 1–3:
/// seeded xorshift model comparisons (same seeds and streams
/// as the reference tests).
library;

import 'package:coding_adventures_game_input_frame/game_input_frame.dart';
import 'package:test/test.dart';

import 'support.dart' as s;

final BigInt _propertySeed = BigInt.parse('47424c3035504254', radix: 16);
final BigInt _typedFuzzSeed = BigInt.parse('47424c303546555a', radix: 16);
const _casesPerStratum = 256;
const _strata = 8;
const _typedFuzzCases = 4096;

void main() {
  group('mirrors fuzz model', () {
    test('supplemental stratified model checks match independent reference',
        () {
      final rng = s.XorShift(_propertySeed);
      final seen = List.filled(_strata, 0);
      for (var stratum = 0; stratum < _strata; stratum++) {
        for (var caseIndex = 0; caseIndex < _casesPerStratum; caseIndex++) {
          final previous = s.validState(rng);
          final int count;
          if (stratum == 0) {
            count = 0;
          } else if (stratum >= 1 && stratum <= 5) {
            count = rng.below(32);
          } else if (stratum == 6) {
            count = [255, 256][caseIndex % 2];
          } else {
            count = rng.below(maxChanges + 1);
          }
          final changes = s.validChanges(rng, count, stratum);
          final tick = caseIndex % 17 == 0 ? s.u64max : rng.next();
          final expected = s.referenceReduce(previous, tick, changes);
          final actual = s.tryReduce(previous, tick, changes);
          expect(actual, expected, reason: 'stratum=$stratum, case=$caseIndex');
          if (actual is ActionFrame) {
            // Splitting an ordered sequence preserves final levels; edge
            // summaries from both pieces combine by set union.
            final split = changes.length ~/ 2;
            final first =
                reduceFrame(previous, tick, changes.sublist(0, split));
            final middle = InputState(
              playerId: first.playerId,
              heldButtons: first.heldButtons,
              axes: List.of(first.axes),
            );
            final second = reduceFrame(middle, tick, changes.sublist(split));
            expect(second.heldButtons, actual.heldButtons);
            expect(second.axes, actual.axes);
            expect(
              first.pressedButtons | second.pressedButtons,
              actual.pressedButtons,
            );
            expect(
              first.releasedButtons | second.releasedButtons,
              actual.releasedButtons,
            );
          }
          seen[stratum] += 1;
        }
      }
      expect(seen, List.filled(_strata, _casesPerStratum));
    });

    test(
        'supplemental arbitrary typed smoke matches reference and keeps refusals atomic',
        () {
      final rng = s.XorShift(_typedFuzzSeed);
      var accepted = 0;
      var refused = 0;
      for (var caseIndex = 0; caseIndex < _typedFuzzCases; caseIndex++) {
        final previous = s.arbitraryState(rng);
        final count = rng.below(maxChanges + 2);
        final changes = [
          for (var i = 0; i < count; i++) s.arbitraryChange(rng)
        ];
        final priorBefore = InputState(
          playerId: previous.playerId,
          heldButtons: previous.heldButtons,
          axes: List.of(previous.axes),
        );
        final changesBefore = List.of(changes);
        final tick = caseIndex % 13 == 0 ? s.u64max : rng.next();
        final expected = s.referenceReduce(previous, tick, changes);
        final actual = s.tryReduce(previous, tick, changes);
        expect(actual, expected, reason: 'fuzz case $caseIndex');
        expect(previous, priorBefore,
            reason: 'reducer mutated state at $caseIndex');
        expect(changes, changesBefore,
            reason: 'reducer mutated changes at $caseIndex');
        if (actual is ActionFrame) {
          accepted += 1;
        } else {
          refused += 1;
        }
      }
      expect(accepted > 0 && refused > 0, isTrue);
    });

    test('disjoint action changes commute and players remain isolated', () {
      final previous = InputState(
        playerId: PlayerId(0xffffffff),
        heldButtons: s.b(0),
        axes: List.filled(16, 0),
      );
      final left = [s.button(63, true), s.axis(15, -32767)];
      final right = [s.axis(15, -32767), s.button(63, true)];
      final frameLeft = reduceFrame(previous, s.u64max, left);
      final frameRight = reduceFrame(previous, s.u64max, right);
      expect(frameLeft, frameRight);
      expect(frameLeft.playerId.value, 0xffffffff);
      expect(frameLeft.tick, s.u64max);
    });
  });
}
