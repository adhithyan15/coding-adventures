/// Behavioral mirrors of `tests/domain_exhaustive.rs`: finite
/// exhaustive coverage of the identifier and axis-value domains.
library;

import 'package:coding_adventures_game_input_frame/game_input_frame.dart';
import 'package:test/test.dart';

import 'support.dart' as s;

InputState _priorState() => InputState(
      playerId: PlayerId(0xffffffff),
      heldButtons: BigInt.parse('8000000000000005', radix: 16),
      axes: List.filled(axisSlotCount, 17),
    );

void main() {
  group('mirrors exhaustive', () {
    test('all raw button ids have the exact validity and edge behavior', () {
      for (var rawId = 0; rawId <= 255; rawId++) {
        final previous = _priorState();
        final before = InputState(
          playerId: previous.playerId,
          heldButtons: previous.heldButtons,
          axes: List.of(previous.axes),
        );
        final changes = [s.button(rawId, true)];
        final beforeChanges = List.of(changes);
        final result = s.tryReduce(previous, s.u64max, changes);
        if (rawId < 64) {
          final bit = s.b(1) << rawId;
          final wasDown = before.heldButtons & bit != s.b(0);
          expect(
            result,
            ActionFrame(
              playerId: PlayerId(0xffffffff),
              tick: s.u64max,
              heldButtons: before.heldButtons | bit,
              pressedButtons: wasDown ? s.b(0) : bit,
              releasedButtons: s.b(0),
              axes: before.axes,
            ),
          );
          final frame = result as ActionFrame;
          expect(frame.playerId.value, 0xffffffff);
          expect(frame.tick, s.u64max);
        } else {
          expect(
            result,
            FrameError.invalidButtonActionId(
              changeIndex: 0,
              actionId: rawId,
            ),
          );
        }
        expect(previous, before);
        expect(changes, beforeChanges);
      }
    });

    test('all raw axis ids validate before the axis value', () {
      for (var rawId = 0; rawId <= 255; rawId++) {
        final previous = _priorState();
        final before = InputState(
          playerId: previous.playerId,
          heldButtons: previous.heldButtons,
          axes: List.of(previous.axes),
        );
        // The invalid value also pins slot-before-value precedence.
        final changes = [s.axis(rawId, -32768)];
        final beforeChanges = List.of(changes);
        final result = s.tryReduce(previous, s.b(23), changes);
        if (rawId < axisSlotCount) {
          expect(
            result,
            FrameError.invalidAxisValue(
              changeIndex: 0,
              axisSlot: rawId,
              value: -32768,
            ),
          );
        } else {
          expect(
            result,
            FrameError.invalidAxisActionId(
              changeIndex: 0,
              actionId: rawId,
            ),
          );
        }
        expect(previous, before);
        expect(changes, beforeChanges);
      }
    });

    test('all axis values are checked in every previous state slot', () {
      for (var slot = 0; slot < axisSlotCount; slot++) {
        for (var raw = -32768; raw <= 32767; raw++) {
          final valid = raw >= -32767 && raw <= 32767;
          final axes = List.filled(axisSlotCount, 17);
          axes[slot] = raw;
          final previous = s.state(0xffffffff, previousHeld(), axes);
          final before = InputState(
            playerId: previous.playerId,
            heldButtons: previous.heldButtons,
            axes: List.of(previous.axes),
          );
          final tick = BigInt.parse('0123456789abcdef', radix: 16);
          final result = s.tryReduce(previous, tick, []);
          if (valid) {
            expect(
              result,
              ActionFrame(
                playerId: PlayerId(0xffffffff),
                tick: tick,
                heldButtons: before.heldButtons,
                pressedButtons: s.b(0),
                releasedButtons: s.b(0),
                axes: before.axes,
              ),
            );
          } else {
            expect(
              result,
              FrameError.invalidPreviousAxisValue(
                axisSlot: slot,
                value: raw,
              ),
            );
          }
          expect(previous, before);
        }
      }
    });

    test('all axis values are checked in every axis update slot', () {
      for (var slot = 0; slot < axisSlotCount; slot++) {
        for (var raw = -32768; raw <= 32767; raw++) {
          final valid = raw >= -32767 && raw <= 32767;
          final previous = _priorState();
          final before = InputState(
            playerId: previous.playerId,
            heldButtons: previous.heldButtons,
            axes: List.of(previous.axes),
          );
          final changes = [s.axis(slot, raw)];
          final beforeChanges = List.of(changes);
          final tick = BigInt.parse('fedcba9876543210', radix: 16);
          final result = s.tryReduce(previous, tick, changes);
          if (valid) {
            final expectedAxes = List.of(before.axes);
            expectedAxes[slot] = raw;
            expect(
              result,
              ActionFrame(
                playerId: PlayerId(0xffffffff),
                tick: tick,
                heldButtons: before.heldButtons,
                pressedButtons: s.b(0),
                releasedButtons: s.b(0),
                axes: expectedAxes,
              ),
            );
          } else {
            expect(
              result,
              FrameError.invalidAxisValue(
                changeIndex: 0,
                axisSlot: slot,
                value: raw,
              ),
            );
          }
          expect(previous, before);
          expect(changes, beforeChanges);
        }
      }
    });

    test('invalid identifiers at event 255 are exact and atomic', () {
      final previous = _priorState();
      final before = InputState(
        playerId: previous.playerId,
        heldButtons: previous.heldButtons,
        axes: List.of(previous.axes),
      );

      final buttonChanges = List.filled(256, s.button(0, false));
      buttonChanges[255] = s.button(255, true);
      final beforeButtons = List.of(buttonChanges);
      expect(
        s.tryReduce(previous, s.b(5), buttonChanges),
        FrameError.invalidButtonActionId(changeIndex: 255, actionId: 255),
      );
      expect(previous, before);
      expect(buttonChanges, beforeButtons);

      final axisChanges = List.filled(256, s.button(0, false));
      axisChanges[255] = s.axis(255, -32768);
      final beforeAxes = List.of(axisChanges);
      expect(
        s.tryReduce(previous, s.b(5), axisChanges),
        FrameError.invalidAxisActionId(changeIndex: 255, actionId: 255),
      );
      expect(previous, before);
      expect(axisChanges, beforeAxes);
    });

    test('successful exhaustive cases return complete frames', () {
      final previous = InputState(
        playerId: PlayerId(9),
        heldButtons: s.b(0),
        axes: List.filled(axisSlotCount, 0),
      );
      expect(
        reduceFrame(previous, s.u64max, []),
        ActionFrame(
          playerId: PlayerId(9),
          tick: s.u64max,
          heldButtons: s.b(0),
          pressedButtons: s.b(0),
          releasedButtons: s.b(0),
          axes: List.filled(axisSlotCount, 0),
        ),
      );
    });
  });
}

BigInt previousHeld() => BigInt.parse('8000000000000005', radix: 16);
