library;

// SPDX-License-Identifier: Apache-2.0
//
// Deterministic per-player input levels for one caller-assigned
// simulation tick.
//
// The reducer begins after a host has normalized input. It
// owns no devices, clock, player registry, or allocation: one
// fixed-size snapshot and at most 256 ordered changes are
// enough to build a complete frame.
//
// Fidelity notes: 64-bit masks and ticks are [BigInt] (the
// full `u64` range is observable, including all-bits-set
// masks); `u32`/`u8`/`i16` carriers are `int`s validated at
// construction ([ArgumentError] outside the reference width).
// Refusals are [FrameError] values, thrown (the reference
// returns them; Dart has no `Result`, and throwing keeps the
// refusal atomic with no partial frame). Bit operations mask
// nothing: slots are always below 64 at the call sites. Axis
// levels admit the full `i16` range at construction and refuse
// only `i16::MIN` during reduction, exactly like the
// reference's two layers (type, then `valid_axis_value`).

/// Number of stable button slots in the v1 profile.
const buttonSlotCount = 64;

/// Number of stable absolute-axis slots in the v1 profile.
const axisSlotCount = 16;

/// Largest ordered change batch accepted by the bounded reducer.
const maxChanges = 256;

/// Lowest valid axis level; `i16::MIN` is refused.
const minAxisValue = -32767;

/// Highest valid axis level.
const maxAxisValue = 32767;

void _checkU8(int value, String name) {
  if (value < 0 || value > 255) {
    throw ArgumentError.value(value, name, 'must be a u8 (0..255)');
  }
}

void _checkU32(int value, String name) {
  if (value < 0 || value > 0xffffffff) {
    throw ArgumentError.value(value, name, 'must be a u32 (0..4294967295)');
  }
}

void _checkU64(BigInt value, String name) {
  if (value < BigInt.zero || value > _mask64) {
    throw ArgumentError.value(value, name, 'must be a u64 (0..2^64 - 1)');
  }
}

void _checkI16(int value, String name) {
  if (value < -32768 || value > 32767) {
    throw ArgumentError.value(value, name, 'must be an i16 (-32768..32767)');
  }
}

final BigInt _mask64 = (BigInt.one << 64) - BigInt.one;

/// An opaque player key. The full `u32` range is valid and preserved verbatim.
final class PlayerId {
  /// Wrap any player key without allocating or reserving it.
  factory PlayerId(int value) {
    _checkU32(value, 'value');
    return PlayerId._(value);
  }

  const PlayerId._(this.value);

  /// The exact key supplied by the caller.
  final int value;

  @override
  bool operator ==(Object other) => other is PlayerId && other.value == value;

  @override
  int get hashCode => value;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'PlayerId($value)';
}

/// A raw button slot. Values outside `0..=63` remain
/// representable so the reducer can report them as ordered
/// input errors instead of rejecting them during construction.
final class ButtonActionId {
  /// Wrap a raw button slot.
  factory ButtonActionId(int value) {
    _checkU8(value, 'value');
    return ButtonActionId._(value);
  }

  const ButtonActionId._(this.value);

  /// The raw slot.
  final int value;

  @override
  bool operator ==(Object other) =>
      other is ButtonActionId && other.value == value;

  @override
  int get hashCode => value;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'ButtonActionId($value)';
}

/// A raw axis slot. Values outside `0..=15` are retained for
/// reducer errors.
final class AxisActionId {
  /// Wrap a raw axis slot.
  factory AxisActionId(int value) {
    _checkU8(value, 'value');
    return AxisActionId._(value);
  }

  const AxisActionId._(this.value);

  /// The raw slot.
  final int value;

  @override
  bool operator ==(Object other) =>
      other is AxisActionId && other.value == value;

  @override
  int get hashCode => value;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'AxisActionId($value)';
}

// Proof: both lists always hold exactly `axisSlotCount`
// levels — every construction site (the `InputState` and
// `ActionFrame` factories, plus `List.of` copies in the
// reducer) validates or preserves the length — so no length
// check is needed here.
bool _axesEqual(List<int> a, List<int> b) {
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

/// The prior logical levels for one player. Axis slots are
/// absolute levels; every element must be in the symmetric
/// range `-32767..=32767` to reduce (though the full `i16`
/// range is constructible, so the reducer can report it).
final class InputState {
  /// Snapshot the given levels (the axes list is copied).
  factory InputState({
    required PlayerId playerId,
    required BigInt heldButtons,
    required List<int> axes,
  }) {
    _checkU64(heldButtons, 'heldButtons');
    if (axes.length != axisSlotCount) {
      throw ArgumentError.value(
        axes,
        'axes',
        'must hold exactly $axisSlotCount levels',
      );
    }
    for (var i = 0; i < axes.length; i++) {
      _checkI16(axes[i], 'axes[$i]');
    }
    return InputState._(
      playerId: playerId,
      heldButtons: heldButtons,
      axes: List.of(axes),
    );
  }

  const InputState._({
    required this.playerId,
    required this.heldButtons,
    required this.axes,
  });

  /// The player.
  final PlayerId playerId;

  /// The held button mask.
  final BigInt heldButtons;

  /// The absolute axis levels.
  final List<int> axes;

  @override
  bool operator ==(Object other) =>
      other is InputState &&
      other.playerId == playerId &&
      other.heldButtons == heldButtons &&
      _axesEqual(other.axes, axes);

  @override
  int get hashCode => Object.hash(playerId, heldButtons, Object.hashAll(axes));

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() =>
      'InputState { player_id: $playerId, held_buttons: $heldButtons, '
      'axes: [${axes.join(', ')}] }';
}

/// One already-normalized logical action level update.
sealed class ActionChange {
  const ActionChange._();

  /// Set a stable button slot to the requested level.
  factory ActionChange.button(ButtonActionId actionId, bool down) =>
      ActionButton(actionId, down);

  /// Replace an axis slot with an absolute level, not a delta.
  ///
  /// Throws [ArgumentError] when [value] is outside `i16`.
  factory ActionChange.axis(AxisActionId actionId, int value) {
    _checkI16(value, 'value');
    return ActionAxis._(actionId, value);
  }
}

/// Set a stable button slot to the requested level.
final class ActionButton extends ActionChange {
  const ActionButton(this.actionId, this.down) : super._();

  /// The raw button slot.
  final ButtonActionId actionId;

  /// The requested level.
  final bool down;

  @override
  bool operator ==(Object other) =>
      other is ActionButton && other.actionId == actionId && other.down == down;

  @override
  int get hashCode => Object.hash(actionId, down);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Button { action_id: $actionId, down: $down }';
}

/// Replace an axis slot with an absolute level, not a delta.
final class ActionAxis extends ActionChange {
  const ActionAxis._(this.actionId, this.value) : super._();

  /// The raw axis slot.
  final AxisActionId actionId;

  /// The absolute level.
  final int value;

  @override
  bool operator ==(Object other) =>
      other is ActionAxis && other.actionId == actionId && other.value == value;

  @override
  int get hashCode => Object.hash(actionId, value);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Axis { action_id: $actionId, value: $value }';
}

/// The complete logical snapshot after one ordered input batch.
final class ActionFrame {
  /// Snapshot the given levels (the axes list is copied).
  factory ActionFrame({
    required PlayerId playerId,
    required BigInt tick,
    required BigInt heldButtons,
    required BigInt pressedButtons,
    required BigInt releasedButtons,
    required List<int> axes,
  }) {
    _checkU64(tick, 'tick');
    _checkU64(heldButtons, 'heldButtons');
    _checkU64(pressedButtons, 'pressedButtons');
    _checkU64(releasedButtons, 'releasedButtons');
    if (axes.length != axisSlotCount) {
      throw ArgumentError.value(
        axes,
        'axes',
        'must hold exactly $axisSlotCount levels',
      );
    }
    for (var i = 0; i < axes.length; i++) {
      _checkI16(axes[i], 'axes[$i]');
    }
    return ActionFrame._(
      playerId: playerId,
      tick: tick,
      heldButtons: heldButtons,
      pressedButtons: pressedButtons,
      releasedButtons: releasedButtons,
      axes: List.of(axes),
    );
  }

  const ActionFrame._({
    required this.playerId,
    required this.tick,
    required this.heldButtons,
    required this.pressedButtons,
    required this.releasedButtons,
    required this.axes,
  });

  /// The player.
  final PlayerId playerId;

  /// The caller-assigned tick.
  final BigInt tick;

  /// The held button mask.
  final BigInt heldButtons;

  /// Buttons pressed during this batch.
  final BigInt pressedButtons;

  /// Buttons released during this batch.
  final BigInt releasedButtons;

  /// The absolute axis levels.
  final List<int> axes;

  @override
  bool operator ==(Object other) =>
      other is ActionFrame &&
      other.playerId == playerId &&
      other.tick == tick &&
      other.heldButtons == heldButtons &&
      other.pressedButtons == pressedButtons &&
      other.releasedButtons == releasedButtons &&
      _axesEqual(other.axes, axes);

  @override
  int get hashCode => Object.hash(
        playerId,
        tick,
        heldButtons,
        pressedButtons,
        releasedButtons,
        Object.hashAll(axes),
      );

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'ActionFrame { player_id: $playerId, tick: $tick, '
      'held_buttons: $heldButtons, pressed_buttons: $pressedButtons, '
      'released_buttons: $releasedButtons, axes: [${axes.join(', ')}] }';
}

/// A refusal with portable, fixed-width details.
///
/// Thrown by [reduceFrame]; catch and switch to handle each case.
sealed class FrameError implements Exception {
  const FrameError._();

  /// The v1 bound is fixed, so no host-sized count is needed in the payload.
  static const tooManyChanges = FrameTooManyChanges();

  /// A prior axis level outside `-32767..=32767`.
  factory FrameError.invalidPreviousAxisValue({
    required int axisSlot,
    required int value,
  }) {
    _checkU8(axisSlot, 'axisSlot');
    _checkI16(value, 'value');
    return FrameInvalidPreviousAxisValue._(axisSlot, value);
  }

  /// A button slot outside `0..=63`.
  factory FrameError.invalidButtonActionId({
    required int changeIndex,
    required int actionId,
  }) {
    _checkU8(changeIndex, 'changeIndex');
    _checkU8(actionId, 'actionId');
    return FrameInvalidButtonActionId._(changeIndex, actionId);
  }

  /// An axis slot outside `0..=15`.
  factory FrameError.invalidAxisActionId({
    required int changeIndex,
    required int actionId,
  }) {
    _checkU8(changeIndex, 'changeIndex');
    _checkU8(actionId, 'actionId');
    return FrameInvalidAxisActionId._(changeIndex, actionId);
  }

  /// An axis value outside `-32767..=32767`.
  factory FrameError.invalidAxisValue({
    required int changeIndex,
    required int axisSlot,
    required int value,
  }) {
    _checkU8(changeIndex, 'changeIndex');
    _checkU8(axisSlot, 'axisSlot');
    _checkI16(value, 'value');
    return FrameInvalidAxisValue._(changeIndex, axisSlot, value);
  }
}

/// The batch holds more than [maxChanges] changes.
final class FrameTooManyChanges extends FrameError {
  const FrameTooManyChanges() : super._();

  @override
  bool operator ==(Object other) => other is FrameTooManyChanges;

  @override
  int get hashCode => 0;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'TooManyChanges';
}

/// A prior axis level outside `-32767..=32767`.
final class FrameInvalidPreviousAxisValue extends FrameError {
  const FrameInvalidPreviousAxisValue._(this.axisSlot, this.value) : super._();

  /// The offending slot.
  final int axisSlot;

  /// The offending value.
  final int value;

  @override
  bool operator ==(Object other) =>
      other is FrameInvalidPreviousAxisValue &&
      other.axisSlot == axisSlot &&
      other.value == value;

  @override
  int get hashCode => Object.hash(axisSlot, value);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() =>
      'InvalidPreviousAxisValue { axis_slot: $axisSlot, value: $value }';
}

/// A button slot outside `0..=63`.
final class FrameInvalidButtonActionId extends FrameError {
  const FrameInvalidButtonActionId._(this.changeIndex, this.actionId)
      : super._();

  /// The zero-based change index.
  final int changeIndex;

  /// The raw slot.
  final int actionId;

  @override
  bool operator ==(Object other) =>
      other is FrameInvalidButtonActionId &&
      other.changeIndex == changeIndex &&
      other.actionId == actionId;

  @override
  int get hashCode => Object.hash(changeIndex, actionId);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() =>
      'InvalidButtonActionId { change_index: $changeIndex, action_id: $actionId }';
}

/// An axis slot outside `0..=15`.
final class FrameInvalidAxisActionId extends FrameError {
  const FrameInvalidAxisActionId._(this.changeIndex, this.actionId) : super._();

  /// The zero-based change index.
  final int changeIndex;

  /// The raw slot.
  final int actionId;

  @override
  bool operator ==(Object other) =>
      other is FrameInvalidAxisActionId &&
      other.changeIndex == changeIndex &&
      other.actionId == actionId;

  @override
  int get hashCode => Object.hash(changeIndex, actionId);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() =>
      'InvalidAxisActionId { change_index: $changeIndex, action_id: $actionId }';
}

/// An axis value outside `-32767..=32767`.
final class FrameInvalidAxisValue extends FrameError {
  const FrameInvalidAxisValue._(this.changeIndex, this.axisSlot, this.value)
      : super._();

  /// The zero-based change index.
  final int changeIndex;

  /// The axis slot.
  final int axisSlot;

  /// The offending value.
  final int value;

  @override
  bool operator ==(Object other) =>
      other is FrameInvalidAxisValue &&
      other.changeIndex == changeIndex &&
      other.axisSlot == axisSlot &&
      other.value == value;

  @override
  int get hashCode => Object.hash(changeIndex, axisSlot, value);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() =>
      'InvalidAxisValue { change_index: $changeIndex, axis_slot: $axisSlot, '
      'value: $value }';
}

/// Reduce one caller-ticked batch into a complete action frame.
///
/// Validation has observable precedence: batch length first,
/// then prior axes in ascending slot order, then each change in
/// slice order (slot before value). All mutation happens in
/// local copies, so refusal cannot expose a partial frame.
///
/// Throws the corresponding [FrameError] on refusal.
ActionFrame reduceFrame(
  InputState previous,
  BigInt tick,
  List<ActionChange> changes,
) {
  _checkU64(tick, 'tick');
  if (changes.length > maxChanges) {
    throw FrameError.tooManyChanges;
  }

  final axes = List.of(previous.axes);
  for (var axisSlot = 0; axisSlot < axes.length; axisSlot++) {
    final value = axes[axisSlot];
    if (!_validAxisValue(value)) {
      throw FrameError.invalidPreviousAxisValue(
        axisSlot: axisSlot,
        value: value,
      );
    }
  }

  var heldButtons = previous.heldButtons;
  var pressedButtons = BigInt.zero;
  var releasedButtons = BigInt.zero;

  for (var changeIndex = 0; changeIndex < changes.length; changeIndex++) {
    final change = changes[changeIndex];
    switch (change) {
      case ActionButton(:final actionId, :final down):
        final slot = actionId.value;
        if (slot >= buttonSlotCount) {
          throw FrameError.invalidButtonActionId(
            changeIndex: changeIndex,
            actionId: slot,
          );
        }
        final wasDown = _bitIsSet(heldButtons, slot);
        if (down && !wasDown) {
          heldButtons = _setBit(heldButtons, slot);
          pressedButtons = _setBit(pressedButtons, slot);
        } else if (!down && wasDown) {
          heldButtons = _clearBit(heldButtons, slot);
          releasedButtons = _setBit(releasedButtons, slot);
        }
      case ActionAxis(:final actionId, :final value):
        final slot = actionId.value;
        if (slot >= axisSlotCount) {
          throw FrameError.invalidAxisActionId(
            changeIndex: changeIndex,
            actionId: slot,
          );
        }
        if (!_validAxisValue(value)) {
          throw FrameError.invalidAxisValue(
            changeIndex: changeIndex,
            axisSlot: slot,
            value: value,
          );
        }
        axes[slot] = value;
    }
  }

  return ActionFrame(
    playerId: previous.playerId,
    tick: tick,
    heldButtons: heldButtons,
    pressedButtons: pressedButtons,
    releasedButtons: releasedButtons,
    axes: axes,
  );
}

/// Whether [value] is in the symmetric v1 range: `i16` already
/// enforces the upper endpoint; only its asymmetric minimum
/// lies outside.
bool _validAxisValue(int value) => value != -32768;

/// Return whether a button slot is currently held.
bool _bitIsSet(BigInt mask, int slot) =>
    mask & (BigInt.one << slot) != BigInt.zero;

/// Turn on one button's light while preserving every other slot.
BigInt _setBit(BigInt mask, int slot) => mask | (BigInt.one << slot);

/// Turn off one button's light while preserving every other slot.
BigInt _clearBit(BigInt mask, int slot) => mask & ~(BigInt.one << slot);
