/// Documentation tests for `coding_adventures_game_input_frame`:
/// the README snippet, exactly as written.
library;

import 'package:coding_adventures_game_input_frame/game_input_frame.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final previous = InputState(
        playerId: PlayerId(1),
        heldButtons: BigInt.zero,
        axes: List.filled(16, 0),
      );
      final frame = reduceFrame(previous, BigInt.from(7), [
        ActionChange.button(ButtonActionId(5), true),
      ]);
      expect(frame.tick, BigInt.from(7));
      expect(frame.heldButtons, BigInt.one << 5);
      expect(frame.pressedButtons, BigInt.one << 5);
    });
  });
}
