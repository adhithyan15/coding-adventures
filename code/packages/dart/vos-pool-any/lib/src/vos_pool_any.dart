library;

// SPDX-License-Identifier: Apache-2.0
//
// Every safe pool allocation choice, for evidence only.
//
// The state is a free-id bitmap plus a private full-byte
// oracle register. Allocation uses the oracle when it names a
// free id, otherwise it falls back to the lowest free id. Both
// operations preserve the raw register. This package exists to
// exercise the safety contract over every allowed choice; it is
// not a shippable allocator.
//
// The evidence-only ghost face mirrors the exact state shape
// and forwards each production operation. In the reference it
// sits behind a Cargo feature absent from ordinary builds;
// Dart has no features, so it ships as ordinary library API,
// documented as evidence-only.
//
// Fidelity notes: [State]'s fields stay private — production
// states arise only through [AnyPool] (whose oracle therefore
// always reads 0; nonzero oracles enter only through ghost
// [Image]s). [AnyPool.free] is total over ints: anything
// outside 0..7 answers [Free.outOfRange]. Ghost payloads
// validate the `u8` band; ghost `free` forwards to the total
// production `free`.

import 'package:coding_adventures_vos_pool_contract/vos_pool_contract.dart';

/// One-byte free-id bitmap and full-byte allocation oracle.
final class State {
  const State._(this._mask, this._lastchoice);

  /// Bit `i` is set exactly when identifier `i` is free.
  final int _mask;

  /// Raw oracle byte, never normalized by an operation.
  final int _lastchoice;

  // Proof of mask-only comparison: every production State
  // carries lastchoice 0 by induction (init sets 0; alloc and
  // free preserve it verbatim), so mask equality is full
  // equality on all constructible states. A lastchoice
  // conjunct would add a branch whose false side no test can
  // reach; the reference's derived PartialEq agrees on every
  // reachable input.
  @override
  bool operator ==(Object other) => other is State && other._mask == _mask;

  @override
  int get hashCode => _mask;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'State { mask: $_mask, lastchoice: $_lastchoice }';
}

/// Marker implementing the evidence-only any tier of the fixed pool contract.
final class AnyPool implements Pool<State> {
  @override
  int get b => 8;

  /// Start with all eight ids free and the raw oracle at zero.
  @override
  State init() => const State._(0xff, 0);

  /// Use a free oracle choice or fall back to the lowest free id.
  @override
  (Alloc, State) alloc(State state) {
    if (state._mask == 0) {
      return (Alloc.empty, state);
    }
    final oracleBit = _bitFor(state._lastchoice);
    if (oracleBit != null && state._mask & oracleBit != 0) {
      return (
        Alloc.id(state._lastchoice),
        State._(state._mask & ~oracleBit, state._lastchoice),
      );
    }
    // Proof: mask != 0 (checked above) and mask <= 255 (byte
    // invariant: init/all ops/ghost validation preserve it), so
    // at least one of bits 0..7 is set and the chain finds it.
    // The reference's trailing None arm is unreachable.
    final lowest = _lowestAvailable(state._mask)!;
    return (
      Alloc.id(lowest.$1),
      State._(state._mask & ~lowest.$2, state._lastchoice),
    );
  }

  /// Return one valid id to the free set, preserving the raw oracle byte.
  @override
  (Free, State) free(State state, int id) {
    final bit = _bitFor(id);
    if (bit == null) {
      return (Free.outOfRange, state);
    }
    return _freeBit(state, bit);
  }
}

int? _bitFor(int id) {
  switch (id) {
    case 0:
      return 0x01;
    case 1:
      return 0x02;
    case 2:
      return 0x04;
    case 3:
      return 0x08;
    case 4:
      return 0x10;
    case 5:
      return 0x20;
    case 6:
      return 0x40;
    case 7:
      return 0x80;
    default:
      return null;
  }
}

(int, int)? _lowestAvailable(int mask) {
  if (mask & 0x01 != 0) {
    return (0, 0x01);
  }
  if (mask & 0x02 != 0) {
    return (1, 0x02);
  }
  if (mask & 0x04 != 0) {
    return (2, 0x04);
  }
  if (mask & 0x08 != 0) {
    return (3, 0x08);
  }
  if (mask & 0x10 != 0) {
    return (4, 0x10);
  }
  if (mask & 0x20 != 0) {
    return (5, 0x20);
  }
  if (mask & 0x40 != 0) {
    return (6, 0x40);
  }
  if (mask & 0x80 != 0) {
    return (7, 0x80);
  }
  return null;
}

(Free, State) _freeBit(State state, int bit) {
  if (state._mask & bit != 0) {
    return (Free.unchanged, state);
  } else {
    return (Free.freed, State._(state._mask | bit, state._lastchoice));
  }
}

void _checkU8(int value, String name) {
  if (value < 0 || value > 255) {
    throw ArgumentError.value(value, name, 'must be a u8 (0..255)');
  }
}

/// Public-field mirror of the exact implementation state shape.
final class Image {
  /// Mirror with the given fields; throws [ArgumentError] outside `u8`.
  factory Image({required int mask, required int lastchoice}) {
    _checkU8(mask, 'mask');
    _checkU8(lastchoice, 'lastchoice');
    return Image._(mask, lastchoice);
  }

  const Image._(this.mask, this.lastchoice);

  /// The free-id bitmap.
  final int mask;

  /// The raw oracle byte.
  final int lastchoice;

  @override
  bool operator ==(Object other) =>
      other is Image && other.mask == mask && other.lastchoice == lastchoice;

  @override
  int get hashCode => Object.hash(mask, lastchoice);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Image { mask: $mask, lastchoice: $lastchoice }';
}

/// One-byte abstraction consumed by the Warrant decoder.
final class AbsW {
  /// Abstraction of the given byte; throws [ArgumentError] outside `u8`.
  factory AbsW({required int w}) {
    _checkU8(w, 'w');
    return AbsW._(w);
  }

  const AbsW._(this.w);

  /// The byte.
  final int w;

  @override
  bool operator ==(Object other) => other is AbsW && other.w == w;

  @override
  int get hashCode => w;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'AbsW { w: $w }';
}

/// One-byte record for the contract's fixed shape constant.
final class CfgB {
  /// Record of the given value; throws [ArgumentError] outside `u8`.
  factory CfgB({required int v}) {
    _checkU8(v, 'v');
    return CfgB._(v);
  }

  const CfgB._(this.v);

  /// The shape constant.
  final int v;

  @override
  bool operator ==(Object other) => other is CfgB && other.v == v;

  @override
  int get hashCode => v;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'CfgB { v: $v }';
}

/// `init`, represented as the exact public image.
Image vosGhostInit() {
  final state = AnyPool().init();
  return Image._(state._mask, state._lastchoice);
}

/// Allocation's result projection.
Alloc vosGhostAllocOut(Image state) {
  final (out, _) = AnyPool().alloc(State._(state.mask, state.lastchoice));
  return out;
}

/// Allocation's successor projection, forwarding the oracle byte unchanged.
Image vosGhostAllocImg(Image state) {
  final (_, next) = AnyPool().alloc(State._(state.mask, state.lastchoice));
  return Image._(next._mask, next._lastchoice);
}

/// Free's result projection.
Free vosGhostFreeOut(Image state, int id) {
  final (out, _) = AnyPool().free(State._(state.mask, state.lastchoice), id);
  return out;
}

/// Free's successor projection, forwarding the oracle byte unchanged.
Image vosGhostFreeImg(Image state, int id) {
  final (_, next) = AnyPool().free(State._(state.mask, state.lastchoice), id);
  return Image._(next._mask, next._lastchoice);
}

/// Abstraction drops the oracle and keeps the bitmap.
AbsW vosGhostAlphaW(Image state) => AbsW._(state.mask);

/// Read the shape constant from the contract implementation.
CfgB vosGhostCfgB() => CfgB._(AnyPool().b);
