/// Behavioral mirrors of `tests/unit.rs`: the eight unit tests.
library;

import 'package:coding_adventures_game_input_frame/game_input_frame.dart';
import 'package:test/test.dart';

import 'support.dart' as s;

void main() {
  group('mirrors unit', () {
    test('full width ids masks ticks and all button slots are preserved', () {
      final previous = s.state(0xffffffff, s.b(0));
      final changes = [
        for (var slot = 0; slot < 64; slot++) s.button(slot, true)
      ];
      final frame = reduceFrame(previous, s.u64max, changes);
      expect(frame.playerId.value, 0xffffffff);
      expect(frame.tick, s.u64max);
      expect(frame.heldButtons, s.u64max);
      expect(frame.pressedButtons, s.u64max);
      expect(frame.releasedButtons, s.b(0));
    });

    test('empty batch preserves levels and has no edges', () {
      final axes = List.filled(16, 0);
      axes[0] = -32767;
      axes[15] = 32767;
      final previous = s.state(23, s.b(1) | (s.b(1) << 63), axes);
      final frame = reduceFrame(previous, s.b(0), []);
      expect(
        frame,
        ActionFrame(
          playerId: PlayerId(23),
          tick: s.b(0),
          heldButtons: previous.heldButtons,
          pressedButtons: s.b(0),
          releasedButtons: s.b(0),
          axes: previous.axes,
        ),
      );
    });

    test('duplicates are noops and taps record both transition edges', () {
      final previous = s.state(1, s.b(0));
      final frame = reduceFrame(previous, s.b(4), [
        s.button(5, false),
        s.button(5, true),
        s.button(5, true),
        s.button(5, false),
        s.button(5, true),
      ]);
      expect(frame.heldButtons, s.b(1) << 5);
      expect(frame.pressedButtons, s.b(1) << 5);
      expect(frame.releasedButtons, s.b(1) << 5);

      final previousDown = s.state(1, s.b(1) << 5);
      final frame2 = reduceFrame(previousDown, s.b(5), [
        s.button(5, true),
        s.button(5, false),
        s.button(5, false),
      ]);
      expect(frame2.heldButtons, s.b(0));
      expect(frame2.pressedButtons, s.b(0));
      expect(frame2.releasedButtons, s.b(1) << 5);
    });

    test('axes accept symmetric extrema carry forward and last update wins',
        () {
      final axes = List.filled(16, 0);
      axes[3] = 12;
      final previous = s.state(8, s.b(0), axes);
      final frame = reduceFrame(previous, s.b(9), [
        s.axis(0, -32767),
        s.axis(3, 32767),
        s.axis(3, -42),
      ]);
      expect(frame.axes[0], -32767);
      expect(frame.axes[1], 0);
      expect(frame.axes[3], -42);
      expect(frame.axes[15], 0);
    });

    test('count boundaries are exact and 257 precedes invalid state and change',
        () {
      final noops = List.filled(maxChanges - 1, s.button(0, false));
      reduceFrame(s.state(0, s.b(0)), s.b(1), noops);
      final atLimit = List.filled(maxChanges, s.button(0, false));
      reduceFrame(s.state(0, s.b(0)), s.b(1), atLimit);

      final overLimit = List.filled(maxChanges + 1, s.button(0, false));
      overLimit[maxChanges] = s.button(64, true);
      final badAxes = List.filled(16, 0);
      badAxes[0] = -32768;
      final invalid = s.state(0, s.b(0), badAxes);
      expect(
        s.tryReduce(invalid, s.b(1), overLimit),
        FrameError.tooManyChanges,
      );
    });

    test('last admitted index and raw invalid ids are reported portably', () {
      final changes = [
        ...List.filled(maxChanges - 1, s.button(0, false)),
        s.button(255, true),
      ];
      expect(
        s.tryReduce(s.state(0, s.b(0)), s.b(0), changes),
        FrameError.invalidButtonActionId(changeIndex: 255, actionId: 255),
      );
      expect(
        s.tryReduce(s.state(0, s.b(0)), s.b(0), [s.axis(16, -32768)]),
        FrameError.invalidAxisActionId(changeIndex: 0, actionId: 16),
      );
    });

    test(
        'validation precedence is state slot then change order slot then value',
        () {
      final axes = List.filled(16, 0);
      axes[9] = -32768;
      axes[3] = -32768;
      final previous = s.state(0, s.b(0), axes);
      expect(
        s.tryReduce(previous, s.b(0), [s.button(64, true)]),
        FrameError.invalidPreviousAxisValue(axisSlot: 3, value: -32768),
      );

      final clean = s.state(0, s.b(0));
      expect(
        s.tryReduce(clean, s.b(0), [s.axis(16, -32768)]),
        FrameError.invalidAxisActionId(changeIndex: 0, actionId: 16),
      );
      expect(
        s.tryReduce(clean, s.b(0), [s.axis(15, -32768)]),
        FrameError.invalidAxisValue(
          changeIndex: 0,
          axisSlot: 15,
          value: -32768,
        ),
      );
      expect(
        s.tryReduce(clean, s.b(0), [
          s.button(0, true),
          s.axis(15, -32768),
          s.button(64, true),
        ]),
        FrameError.invalidAxisValue(
          changeIndex: 1,
          axisSlot: 15,
          value: -32768,
        ),
      );
    });

    test('refused and successful reductions leave borrowed inputs unchanged',
        () {
      InputState previous = s.state(1, s.b(1) << 63);
      final changes = [s.button(63, false), s.axis(0, -32768)];
      final previousBefore = InputState(
        playerId: previous.playerId,
        heldButtons: previous.heldButtons,
        axes: List.of(previous.axes),
      );
      final changesBefore = List.of(changes);
      expect(
        s.tryReduce(previous, s.b(9), changes),
        FrameError.invalidAxisValue(
          changeIndex: 1,
          axisSlot: 0,
          value: -32768,
        ),
      );
      expect(previous, previousBefore);
      expect(changes, changesBefore);
      reduceFrame(previous, s.b(9), changes.sublist(0, 1));
      expect(previous, previousBefore);
      expect(changes, changesBefore);
    });
  });
}
