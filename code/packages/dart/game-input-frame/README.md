# coding_adventures_game_input_frame

A Dart port of the `game-input-frame` Rust crate:
deterministic per-player input levels for one caller-assigned
simulation tick. One fixed-size snapshot and at most 256
ordered changes build a complete frame with held, pressed,
and released button masks plus absolute axis levels.

```dart
import 'package:coding_adventures_game_input_frame/game_input_frame.dart';

final previous = InputState(
  playerId: PlayerId(1),
  heldButtons: BigInt.zero,
  axes: List.filled(16, 0),
);
final frame = reduceFrame(previous, BigInt.from(7), [
  ActionChange.button(ButtonActionId(5), true),
]);
```

Masks and ticks are `BigInt` (the full `u64` range is
observable); `u32`/`u8`/`i16` carriers validate at
construction. Refusals throw a `FrameError` — catch and
switch to handle each case.
