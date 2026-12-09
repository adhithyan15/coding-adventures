/// Edge-case, contract, and boundary tests for `game-input-frame`.
library;

import 'package:coding_adventures_game_input_frame/game_input_frame.dart';
import 'package:test/test.dart';

import 'support.dart' as s;

void main() {
  group('constants', () {
    test('profile constants', () {
      expect(buttonSlotCount, 64);
      expect(axisSlotCount, 16);
      expect(maxChanges, 256);
      expect(minAxisValue, -32767);
      expect(maxAxisValue, 32767);
    });
  });

  group('debug spellings', () {
    test('ids render', () {
      expect(PlayerId(5).toString(), 'PlayerId(5)');
      expect(PlayerId(0xffffffff).toString(), 'PlayerId(4294967295)');
      expect(ButtonActionId(63).toString(), 'ButtonActionId(63)');
      expect(AxisActionId(15).toString(), 'AxisActionId(15)');
    });

    test('state and frame render', () {
      final state = InputState(
        playerId: PlayerId(1),
        heldButtons: s.b(3),
        axes: List.filled(16, 0),
      );
      expect(
        state.toString(),
        'InputState { player_id: PlayerId(1), held_buttons: 3, '
        'axes: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] }',
      );
      final frame = reduceFrame(state, s.b(9), []);
      expect(
        frame.toString(),
        'ActionFrame { player_id: PlayerId(1), tick: 9, held_buttons: 3, '
        'pressed_buttons: 0, released_buttons: 0, '
        'axes: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] }',
      );
    });

    test('changes render', () {
      expect(
        ActionChange.button(ButtonActionId(5), true).toString(),
        'Button { action_id: ButtonActionId(5), down: true }',
      );
      expect(
        ActionChange.axis(AxisActionId(2), -42).toString(),
        'Axis { action_id: AxisActionId(2), value: -42 }',
      );
    });

    test('errors render', () {
      expect(FrameError.tooManyChanges.toString(), 'TooManyChanges');
      expect(
        FrameError.invalidPreviousAxisValue(
          axisSlot: 3,
          value: -32768,
        ).toString(),
        'InvalidPreviousAxisValue { axis_slot: 3, value: -32768 }',
      );
      expect(
        FrameError.invalidButtonActionId(
          changeIndex: 0,
          actionId: 64,
        ).toString(),
        'InvalidButtonActionId { change_index: 0, action_id: 64 }',
      );
      expect(
        FrameError.invalidAxisActionId(
          changeIndex: 1,
          actionId: 16,
        ).toString(),
        'InvalidAxisActionId { change_index: 1, action_id: 16 }',
      );
      expect(
        FrameError.invalidAxisValue(
          changeIndex: 2,
          axisSlot: 15,
          value: -32768,
        ).toString(),
        'InvalidAxisValue { change_index: 2, axis_slot: 15, value: -32768 }',
      );
    });
  });

  group('construction validation', () {
    test('ids reject outside their widths', () {
      expect(() => PlayerId(-1), throwsArgumentError);
      expect(() => PlayerId(0x100000000), throwsArgumentError);
      expect(() => ButtonActionId(-1), throwsArgumentError);
      expect(() => ButtonActionId(256), throwsArgumentError);
      expect(() => AxisActionId(-1), throwsArgumentError);
      expect(() => AxisActionId(256), throwsArgumentError);
      expect(PlayerId(0).value, 0);
      expect(ButtonActionId(255).value, 255);
    });

    test('masks reject outside u64', () {
      expect(
        () => InputState(
          playerId: PlayerId(0),
          heldButtons: BigInt.from(-1),
          axes: List.filled(16, 0),
        ),
        throwsArgumentError,
      );
      expect(
        () => InputState(
          playerId: PlayerId(0),
          heldButtons: s.u64max + BigInt.one,
          axes: List.filled(16, 0),
        ),
        throwsArgumentError,
      );
      expect(
        () => reduceFrame(
          s.state(0, s.b(0)),
          BigInt.from(-1),
          [],
        ),
        throwsArgumentError,
      );
      expect(
        () => reduceFrame(
          s.state(0, s.b(0)),
          s.u64max + BigInt.one,
          [],
        ),
        throwsArgumentError,
      );
    });

    test('frames reject wrong axes length', () {
      for (final bad in [15, 17]) {
        expect(
          () => ActionFrame(
            playerId: PlayerId(0),
            tick: s.b(0),
            heldButtons: s.b(0),
            pressedButtons: s.b(0),
            releasedButtons: s.b(0),
            axes: List.filled(bad, 0),
          ),
          throwsArgumentError,
        );
      }
    });

    test('axes reject wrong length and range', () {
      expect(
        () => InputState(
          playerId: PlayerId(0),
          heldButtons: s.b(0),
          axes: List.filled(15, 0),
        ),
        throwsArgumentError,
      );
      expect(
        () => InputState(
          playerId: PlayerId(0),
          heldButtons: s.b(0),
          axes: List.filled(17, 0),
        ),
        throwsArgumentError,
      );
      final bad = List.filled(16, 0);
      bad[7] = 32768;
      expect(
        () => InputState(
          playerId: PlayerId(0),
          heldButtons: s.b(0),
          axes: bad,
        ),
        throwsArgumentError,
      );
      bad[7] = -32769;
      expect(
        () => InputState(
          playerId: PlayerId(0),
          heldButtons: s.b(0),
          axes: bad,
        ),
        throwsArgumentError,
      );
      // i16::MIN is constructible (the reducer reports it).
      bad[7] = -32768;
      expect(
        InputState(
          playerId: PlayerId(0),
          heldButtons: s.b(0),
          axes: bad,
        ).axes[7],
        -32768,
      );
    });

    test('axis changes reject outside i16', () {
      expect(
        () => ActionChange.axis(AxisActionId(0), 32768),
        throwsArgumentError,
      );
      expect(
        () => ActionChange.axis(AxisActionId(0), -32769),
        throwsArgumentError,
      );
      expect(
        ActionChange.axis(AxisActionId(0), -32768),
        isA<ActionAxis>(),
      );
    });

    test('constructors copy caller axes', () {
      final axes = List.filled(16, 0);
      final state = InputState(
        playerId: PlayerId(0),
        heldButtons: s.b(0),
        axes: axes,
      );
      axes[0] = 5;
      expect(state.axes[0], 0);
    });
  });

  group('equality', () {
    test('ids', () {
      expect(PlayerId(3), PlayerId(3));
      expect(PlayerId(3).hashCode, PlayerId(3).hashCode);
      expect(PlayerId(3), isNot(PlayerId(4)));
      expect(PlayerId(3) == ButtonActionId(3), isFalse);
      expect(ButtonActionId(3), ButtonActionId(3));
      expect(ButtonActionId(3).hashCode, ButtonActionId(3).hashCode);
      expect(ButtonActionId(3), isNot(ButtonActionId(4)));
      expect(ButtonActionId(3) == AxisActionId(3), isFalse);
      expect(AxisActionId(3), AxisActionId(3));
      expect(AxisActionId(3).hashCode, AxisActionId(3).hashCode);
      expect(AxisActionId(3), isNot(AxisActionId(4)));
      expect(AxisActionId(3) == 3, isFalse);
    });

    test('states', () {
      final a = s.state(1, s.b(2));
      final b = s.state(1, s.b(2));
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a, isNot(s.state(2, s.b(2))));
      expect(a, isNot(s.state(1, s.b(3))));
      final axes = List.filled(16, 0);
      axes[4] = 1;
      expect(a, isNot(s.state(1, s.b(2), axes)));
      expect(a == 'state', isFalse);
    });

    test('changes', () {
      expect(s.button(1, true), s.button(1, true));
      expect(s.button(1, true).hashCode, s.button(1, true).hashCode);
      expect(s.button(1, true), isNot(s.button(2, true)));
      expect(s.button(1, true), isNot(s.button(1, false)));
      expect(s.button(1, true), isNot(s.axis(1, 1)));
      expect(s.axis(1, 2), s.axis(1, 2));
      expect(s.axis(1, 2).hashCode, s.axis(1, 2).hashCode);
      expect(s.axis(1, 2), isNot(s.axis(1, 3)));
      expect(s.axis(1, 2), isNot(s.axis(2, 2)));
    });

    test('frames', () {
      final a = reduceFrame(s.state(1, s.b(0)), s.b(7), [s.button(0, true)]);
      final b = reduceFrame(s.state(1, s.b(0)), s.b(7), [s.button(0, true)]);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(
        a,
        isNot(reduceFrame(s.state(2, s.b(0)), s.b(7), [s.button(0, true)])),
      );
      expect(
        a,
        isNot(reduceFrame(s.state(1, s.b(0)), s.b(8), [s.button(0, true)])),
      );
      expect(
        a,
        isNot(reduceFrame(s.state(1, s.b(0)), s.b(7), [s.button(1, true)])),
      );
      expect(a == 'frame', isFalse);
    });

    test('errors', () {
      FrameError error(int which) => switch (which) {
            0 => FrameError.tooManyChanges,
            1 => FrameError.invalidPreviousAxisValue(axisSlot: 1, value: 2),
            2 => FrameError.invalidButtonActionId(changeIndex: 1, actionId: 2),
            3 => FrameError.invalidAxisActionId(changeIndex: 1, actionId: 2),
            _ => FrameError.invalidAxisValue(
                changeIndex: 1,
                axisSlot: 2,
                value: 3,
              ),
          };
      for (var i = 0; i < 5; i++) {
        expect(error(i), error(i));
        expect(error(i).hashCode, error(i).hashCode);
      }
      expect(FrameError.tooManyChanges, FrameError.tooManyChanges);
      expect(
        FrameError.tooManyChanges.hashCode,
        FrameError.tooManyChanges.hashCode,
      );
      expect(
        FrameError.tooManyChanges,
        isNot(
          FrameError.invalidPreviousAxisValue(axisSlot: 0, value: -32768),
        ),
      );
      expect(
        FrameError.invalidPreviousAxisValue(axisSlot: 1, value: 2),
        FrameError.invalidPreviousAxisValue(axisSlot: 1, value: 2),
      );
      expect(
        FrameError.invalidPreviousAxisValue(axisSlot: 1, value: 2),
        isNot(
          FrameError.invalidPreviousAxisValue(axisSlot: 1, value: 3),
        ),
      );
      expect(
        FrameError.invalidButtonActionId(changeIndex: 1, actionId: 2),
        FrameError.invalidButtonActionId(changeIndex: 1, actionId: 2),
      );
      expect(
        FrameError.invalidButtonActionId(changeIndex: 1, actionId: 2),
        isNot(
          FrameError.invalidButtonActionId(changeIndex: 1, actionId: 3),
        ),
      );
      expect(
        FrameError.invalidAxisActionId(changeIndex: 1, actionId: 2),
        FrameError.invalidAxisActionId(changeIndex: 1, actionId: 2),
      );
      expect(
        FrameError.invalidAxisValue(
          changeIndex: 1,
          axisSlot: 2,
          value: 3,
        ),
        FrameError.invalidAxisValue(
          changeIndex: 1,
          axisSlot: 2,
          value: 3,
        ),
      );
      expect(
        FrameError.invalidAxisValue(
          changeIndex: 1,
          axisSlot: 2,
          value: 3,
        ),
        isNot(
          FrameError.invalidAxisValue(
            changeIndex: 1,
            axisSlot: 2,
            value: 4,
          ),
        ),
      );
      expect(FrameError.tooManyChanges == 'err', isFalse);
    });
  });

  group('sealed exhaustiveness', () {
    test('switches cover every variant', () {
      String renderChange(ActionChange c) => switch (c) {
            ActionButton(:final down) => 'button:$down',
            ActionAxis(:final value) => 'axis:$value',
          };
      String renderError(FrameError e) => switch (e) {
            FrameTooManyChanges() => 'many',
            FrameInvalidPreviousAxisValue() => 'prev',
            FrameInvalidButtonActionId() => 'button',
            FrameInvalidAxisActionId() => 'axis-id',
            FrameInvalidAxisValue() => 'axis-value',
          };
      expect(renderChange(s.button(0, true)), 'button:true');
      expect(renderChange(s.axis(0, 1)), 'axis:1');
      expect(renderError(FrameError.tooManyChanges), 'many');
      expect(
        renderError(
          FrameError.invalidPreviousAxisValue(axisSlot: 0, value: 0),
        ),
        'prev',
      );
      expect(
        renderError(
          FrameError.invalidButtonActionId(changeIndex: 0, actionId: 0),
        ),
        'button',
      );
      expect(
        renderError(
          FrameError.invalidAxisActionId(changeIndex: 0, actionId: 0),
        ),
        'axis-id',
      );
      expect(
        renderError(
          FrameError.invalidAxisValue(
            changeIndex: 0,
            axisSlot: 0,
            value: 0,
          ),
        ),
        'axis-value',
      );
    });
  });

  group('error channel', () {
    test('errors are throwable exceptions', () {
      expect(
        () => reduceFrame(
          s.state(0, s.b(0)),
          s.b(0),
          List.filled(maxChanges + 1, s.button(0, false)),
        ),
        throwsA(
          predicate<FrameError>(
            (e) => e == FrameError.tooManyChanges,
            'TooManyChanges',
          ),
        ),
      );
      try {
        reduceFrame(s.state(0, s.b(0)), s.b(0), [s.button(64, true)]);
        fail('must throw');
      } on FrameInvalidButtonActionId catch (e) {
        expect(e.changeIndex, 0);
        expect(e.actionId, 64);
      }
    });
  });
}
