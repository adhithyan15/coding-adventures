/// Behavioral mirror of `tests/runtime_capability.rs`: the five
/// capability-gate checks, without the Linux sandbox runner
/// (host-specific evidence infrastructure, not reducer behavior).
library;

import 'package:coding_adventures_game_input_frame/game_input_frame.dart';
import 'package:test/test.dart';

import 'support.dart' as s;

void main() {
  group('mirrors capability', () {
    test('capability gate checks', () {
      final previous = InputState(
        playerId: PlayerId(0xffffffff),
        heldButtons: s.b(0),
        axes: List.filled(16, 0),
      );
      final changes = [
        s.button(63, true),
        s.button(63, false),
        s.axis(15, -32767),
      ];
      final frame = reduceFrame(previous, s.u64max, changes);
      expect(frame.tick, s.u64max);
      expect(frame.pressedButtons, s.b(1) << 63);
      expect(frame.releasedButtons, s.b(1) << 63);
      expect(frame.axes[15], -32767);

      expect(
        s.tryReduce(previous, s.b(0), [s.axis(15, -32768)]),
        FrameError.invalidAxisValue(
          changeIndex: 0,
          axisSlot: 15,
          value: -32768,
        ),
      );
    });
  });
}
