/// Shared helpers for the `game-input-frame` behavioral mirrors:
/// BigInt shorthands, builders, the xorshift reference-model
/// harness (same seeds and streams as the reference tests),
/// the SplitMix64 engine-case harness, and the binary case
/// codec. Imported by mirror files; not a test itself.
library;

import 'package:coding_adventures_game_input_frame/game_input_frame.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';

BigInt b(int v) => BigInt.from(v);
BigInt get u64max => (BigInt.one << 64) - BigInt.one;
BigInt get u64mask => u64max;

InputState state(int player, BigInt heldButtons, [List<int>? axes]) =>
    InputState(
      playerId: PlayerId(player),
      heldButtons: heldButtons,
      axes: axes ?? List.filled(axisSlotCount, 0),
    );

ActionChange button(int slot, bool down) =>
    ActionChange.button(ButtonActionId(slot), down);

ActionChange axis(int slot, int value) =>
    ActionChange.axis(AxisActionId(slot), value);

/// Run the reducer, catching refusals as values (mirrors the
/// reference `Result` comparison shape).
Object? tryReduce(
    InputState previous, BigInt tick, List<ActionChange> changes) {
  try {
    return reduceFrame(previous, tick, changes);
  } on FrameError catch (e) {
    return e;
  }
}

/// The reference xorshift generator, transcribed exactly
/// (probe-verified identical streams).
class XorShift {
  XorShift(this._s);
  BigInt _s;
  static final _m = (BigInt.one << 64) - BigInt.one;

  BigInt next() {
    var v = _s;
    v ^= (v << 13) & _m;
    v ^= v >> 7;
    v ^= (v << 17) & _m;
    _s = v & _m;
    return _s;
  }

  int below(int n) => (next() % BigInt.from(n)).toInt();

  int axisDraw() => asI16(next()).clamp(-32767, 32767);
}

int asU8(BigInt v) => (v & BigInt.from(0xff)).toInt();
int asU32(BigInt v) => (v & BigInt.from(0xffffffff)).toInt();

int asI16(BigInt v) {
  final lo = (v & BigInt.from(0xffff)).toInt();
  return lo >= 0x8000 ? lo - 0x10000 : lo;
}

/// Independent reference reducer: one Boolean per slot plus
/// rise/fall counts (never the port's mask helpers).
Object? referenceReduce(
  InputState previous,
  BigInt tick,
  List<ActionChange> changes,
) {
  if (changes.length > maxChanges) {
    return FrameError.tooManyChanges;
  }
  for (var slot = 0; slot < previous.axes.length; slot++) {
    final value = previous.axes[slot];
    if (value == -32768) {
      return FrameError.invalidPreviousAxisValue(
        axisSlot: slot,
        value: value,
      );
    }
  }

  final held = [
    for (var slot = 0; slot < buttonSlotCount; slot++)
      previous.heldButtons & (BigInt.one << slot) != BigInt.zero,
  ];
  final axes = List.of(previous.axes);
  final riseCount = List.filled(buttonSlotCount, 0);
  final fallCount = List.filled(buttonSlotCount, 0);

  for (var index = 0; index < changes.length; index++) {
    final change = changes[index];
    if (change is ActionButton) {
      final slot = change.actionId.value;
      if (slot >= buttonSlotCount) {
        return FrameError.invalidButtonActionId(
          changeIndex: index,
          actionId: change.actionId.value,
        );
      }
      final before = held[slot];
      if (!before && change.down) {
        riseCount[slot] += 1;
      } else if (before && !change.down) {
        fallCount[slot] += 1;
      }
      held[slot] = change.down;
    } else if (change is ActionAxis) {
      final slot = change.actionId.value;
      if (slot >= axisSlotCount) {
        return FrameError.invalidAxisActionId(
          changeIndex: index,
          actionId: change.actionId.value,
        );
      }
      if (change.value == -32768) {
        return FrameError.invalidAxisValue(
          changeIndex: index,
          axisSlot: slot,
          value: change.value,
        );
      }
      axes[slot] = change.value;
    }
  }

  BigInt maskOf(List<int> counts) {
    var m = BigInt.zero;
    for (var slot = 0; slot < counts.length; slot++) {
      if (counts[slot] != 0) {
        m |= BigInt.one << slot;
      }
    }
    return m;
  }

  var heldButtons = BigInt.zero;
  for (var slot = 0; slot < buttonSlotCount; slot++) {
    if (held[slot]) {
      heldButtons |= BigInt.one << slot;
    }
  }

  return ActionFrame(
    playerId: previous.playerId,
    tick: tick,
    heldButtons: heldButtons,
    pressedButtons: maskOf(riseCount),
    releasedButtons: maskOf(fallCount),
    axes: axes,
  );
}

InputState validState(XorShift rng) => InputState(
      playerId: PlayerId(asU32(rng.next())),
      heldButtons: rng.next(),
      axes: [for (var i = 0; i < axisSlotCount; i++) rng.axisDraw()],
    );

List<ActionChange> validChanges(XorShift rng, int count, int stratum) => [
      for (var index = 0; index < count; index++)
        switch (stratum) {
          0 => button(rng.below(64), rng.next() & BigInt.one != BigInt.zero),
          1 => axis(rng.below(16), rng.axisDraw()),
          2 => button(rng.below(64), index % 2 == 0),
          3 => index % 2 == 0
              ? button(rng.below(64), rng.next() & BigInt.one != BigInt.zero)
              : axis(rng.below(16), rng.axisDraw()),
          4 => button(
              index % 2 == 0 ? 0 : 63, rng.next() & BigInt.one != BigInt.zero),
          5 => axis(index % 2 == 0 ? 0 : 15, rng.axisDraw()),
          6 => index % 3 == 0
              ? button(63, index % 2 == 0)
              : axis(15, rng.axisDraw()),
          _ => switch (rng.below(3)) {
              0 =>
                button(rng.below(64), rng.next() & BigInt.one != BigInt.zero),
              _ => axis(rng.below(16), rng.axisDraw()),
            },
        },
    ];

InputState arbitraryState(XorShift rng) => InputState(
      playerId: PlayerId(asU32(rng.next())),
      heldButtons: rng.next(),
      axes: [for (var i = 0; i < axisSlotCount; i++) asI16(rng.next())],
    );

ActionChange arbitraryChange(XorShift rng) {
  final slot = asU8(rng.next());
  if (rng.below(2) == 0) {
    return button(slot, rng.next() & BigInt.one != BigInt.zero);
  } else {
    return axis(slot, asI16(rng.next()));
  }
}

/// A VER05/VER06 engine case.
class EngineCase {
  EngineCase(
      {required this.previous, required this.tick, required this.changes});

  final InputState previous;
  final BigInt tick;
  final List<ActionChange> changes;

  EngineCase truncate(int count) => EngineCase(
        previous: previous,
        tick: tick,
        changes: changes.sublist(0, count),
      );

  @override
  String toString() => 'EngineCase(changes: $changes)';
}

EngineCase engineCase(SplitMix64 rng) {
  final player = asU32(genU64(rng));
  final held = genU64(rng);
  final axes = [
    for (var i = 0; i < axisSlotCount; i++) rng.bounded(65535) - 32767,
  ];
  final previous = InputState(
    playerId: PlayerId(player),
    heldButtons: held,
    axes: axes,
  );
  final invalid = rng.bounded(10) == 0;
  final count = invalid && rng.bounded(2) == 0
      ? maxChanges + 1
      : rng.bounded(maxChanges + 1);
  final changes = <ActionChange>[];
  for (var i = 0; i < count; i++) {
    final kind = rng.bounded(2);
    final int slot;
    if (invalid && rng.bounded(8) == 0) {
      slot = 64 + (genU8(rng) % 192);
    } else if (kind == 0) {
      slot = rng.bounded(64);
    } else {
      slot = rng.bounded(16);
    }
    if (kind == 0) {
      changes.add(button(slot, genBool(rng)));
    } else {
      final value =
          invalid && rng.bounded(8) == 0 ? -32768 : rng.bounded(65535) - 32767;
      changes.add(axis(slot, value));
    }
  }
  return EngineCase(previous: previous, tick: genU64(rng), changes: changes);
}

EngineCase validEngineCase(SplitMix64 rng) {
  final previous = InputState(
    playerId: PlayerId(asU32(genU64(rng))),
    heldButtons: genU64(rng),
    axes: [for (var i = 0; i < axisSlotCount; i++) rng.bounded(65535) - 32767],
  );
  final count = rng.bounded(maxChanges + 1);
  final changes = [
    for (var i = 0; i < count; i++)
      rng.bounded(2) == 0
          ? button(rng.bounded(64), genBool(rng))
          : axis(rng.bounded(16), rng.bounded(65535) - 32767),
  ];
  return EngineCase(previous: previous, tick: genU64(rng), changes: changes);
}

/// Deliberately small binary framing for the VER06 campaign (not a public ABI).
List<int> encodeEngineCase(EngineCase kase) {
  final bytes = <int>[];
  void u32le(int v) {
    for (var i = 0; i < 4; i++) {
      bytes.add((v >> (8 * i)) & 0xff);
    }
  }

  void u64le(BigInt v) {
    for (var i = 0; i < 8; i++) {
      bytes.add(((v >> (8 * i)) & BigInt.from(0xff)).toInt());
    }
  }

  void i16le(int v) {
    final u = v & 0xffff;
    bytes.add(u & 0xff);
    bytes.add((u >> 8) & 0xff);
  }

  u32le(kase.previous.playerId.value);
  u64le(kase.tick);
  u64le(kase.previous.heldButtons);
  for (final value in kase.previous.axes) {
    i16le(value);
  }
  final count = kase.changes.length;
  bytes.add(count & 0xff);
  bytes.add((count >> 8) & 0xff);
  for (final change in kase.changes) {
    if (change is ActionButton) {
      bytes.add(0);
      bytes.add(change.actionId.value);
      bytes.add(change.down ? 1 : 0);
      bytes.add(0);
    } else if (change is ActionAxis) {
      bytes.add(1);
      bytes.add(change.actionId.value);
      i16le(change.value);
    }
  }
  return bytes;
}

int _u16le(List<int> bytes, int offset) =>
    bytes[offset] | (bytes[offset + 1] << 8);

int _u32le(List<int> bytes, int offset) =>
    bytes[offset] |
    (bytes[offset + 1] << 8) |
    (bytes[offset + 2] << 16) |
    (bytes[offset + 3] << 24);

BigInt _u64le(List<int> bytes, int offset) {
  var v = BigInt.zero;
  for (var i = 0; i < 8; i++) {
    v |= BigInt.from(bytes[offset + i]) << (8 * i);
  }
  return v;
}

int _i16le(List<int> bytes, int offset) {
  final u = _u16le(bytes, offset);
  return u >= 0x8000 ? u - 0x10000 : u;
}

/// Decode a campaign input, or null when malformed.
EngineCase? decodeEngineCase(List<int> bytes) {
  const header = 54;
  if (bytes.length < header) {
    return null;
  }
  final player = _u32le(bytes, 0);
  final tick = _u64le(bytes, 4);
  final held = _u64le(bytes, 12);
  final axes = [
    for (var slot = 0; slot < axisSlotCount; slot++)
      _i16le(bytes, 20 + slot * 2)
  ];
  final count = _u16le(bytes, 52);
  if (count > maxChanges || bytes.length != header + count * 4) {
    return null;
  }
  final changes = <ActionChange>[];
  for (var index = 0; index < count; index++) {
    final base = header + index * 4;
    final tag = bytes[base];
    if (tag == 0 && bytes[base + 2] <= 1 && bytes[base + 3] == 0) {
      changes.add(button(bytes[base + 1], bytes[base + 2] == 1));
    } else if (tag == 1) {
      changes.add(axis(bytes[base + 1], _i16le(bytes, base + 2)));
    } else {
      return null;
    }
  }
  return EngineCase(
    previous: InputState(
      playerId: PlayerId(player),
      heldButtons: held,
      axes: axes,
    ),
    tick: tick,
    changes: changes,
  );
}
