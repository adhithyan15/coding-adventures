library;

// SPDX-License-Identifier: Apache-2.0
//
// A fixed-id pool in one byte (VOS-C01c).
//
// A set bit means its identifier is free. `init` starts with
// every id free; `alloc` chooses and clears the lowest set bit;
// `free` sets one valid bit. The byte stores only membership,
// so each abstract free set has one concrete state.
//
// The implementation is pinned to B = 8 by
// `vos-pool-contract`. Its operations are by-value and total,
// written with fixed byte masks, so their behavior and cost do
// not depend on an unchecked shift or a runtime bit-scan
// helper.
//
// The evidence-only ghost face mirrors the private field and
// forwards each production operation. In the reference it sits
// behind a Cargo feature absent from ordinary builds; Dart has
// no features, so it ships as ordinary library API,
// documented as evidence-only.
//
// Fidelity notes: [Bitmap]'s mask stays private — states arise
// only through [BitmapPool]. The unrolled lowest-bit chain is
// transcribed as written (no bit-scan helper). [BitmapPool.free]
// is total over ints: anything outside 0..7 answers
// [Free.outOfRange], matching "all invalid bytes are no-ops".
// Ghost [Image]/[AbsW]/[CfgB] payloads validate the `u8` band
// (the reference type-bounds them); ghost `free` forwards to
// the total production `free`, so out-of-band ids are
// out-of-range no-ops there too.

import 'package:coding_adventures_vos_pool_contract/vos_pool_contract.dart';

/// The pool's one-byte bitmap. Bit `i` is set exactly when id `i` is free.
final class Bitmap {
  const Bitmap._(this._freeMask);

  final int _freeMask;

  @override
  bool operator ==(Object other) =>
      other is Bitmap && other._freeMask == _freeMask;

  @override
  int get hashCode => _freeMask;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Bitmap { free_mask: $_freeMask }';
}

/// Marker type that implements the fixed `B = 8` pool interface.
final class BitmapPool implements Pool<Bitmap> {
  @override
  int get b => 8;

  /// Every identifier starts in the free set: `1111_1111`.
  @override
  Bitmap init() => const Bitmap._(0xff);

  /// Return the lowest free id and clear exactly its bit.
  @override
  (Alloc, Bitmap) alloc(Bitmap state) {
    final mask = state._freeMask;
    if (mask & 0x01 != 0) {
      return (Alloc.id(0), Bitmap._(mask & ~0x01));
    }
    if (mask & 0x02 != 0) {
      return (Alloc.id(1), Bitmap._(mask & ~0x02));
    }
    if (mask & 0x04 != 0) {
      return (Alloc.id(2), Bitmap._(mask & ~0x04));
    }
    if (mask & 0x08 != 0) {
      return (Alloc.id(3), Bitmap._(mask & ~0x08));
    }
    if (mask & 0x10 != 0) {
      return (Alloc.id(4), Bitmap._(mask & ~0x10));
    }
    if (mask & 0x20 != 0) {
      return (Alloc.id(5), Bitmap._(mask & ~0x20));
    }
    if (mask & 0x40 != 0) {
      return (Alloc.id(6), Bitmap._(mask & ~0x40));
    }
    if (mask & 0x80 != 0) {
      return (Alloc.id(7), Bitmap._(mask & ~0x80));
    }
    return (Alloc.empty, state);
  }

  /// Return one valid id to the free set; all invalid ids are no-ops.
  @override
  (Free, Bitmap) free(Bitmap state, int id) {
    switch (id) {
      case 0:
        return _freeBit(state, 0x01);
      case 1:
        return _freeBit(state, 0x02);
      case 2:
        return _freeBit(state, 0x04);
      case 3:
        return _freeBit(state, 0x08);
      case 4:
        return _freeBit(state, 0x10);
      case 5:
        return _freeBit(state, 0x20);
      case 6:
        return _freeBit(state, 0x40);
      case 7:
        return _freeBit(state, 0x80);
      default:
        return (Free.outOfRange, state);
    }
  }
}

/// Add one known-valid id to the free set, preserving every other bit.
(Free, Bitmap) _freeBit(Bitmap state, int bit) {
  if (state._freeMask & bit != 0) {
    return (Free.unchanged, state);
  } else {
    return (Free.freed, Bitmap._(state._freeMask | bit));
  }
}

/// Public-field mirror of the production state for the evidence harness.
final class Image {
  /// Mirror with the given mask; throws [ArgumentError] outside `u8`.
  factory Image({required int freeMask}) {
    if (freeMask < 0 || freeMask > 255) {
      throw ArgumentError.value(
        freeMask,
        'freeMask',
        'must be a u8 (0..255)',
      );
    }
    return Image._(freeMask);
  }

  const Image._(this.freeMask);

  /// The free mask.
  final int freeMask;

  @override
  bool operator ==(Object other) =>
      other is Image && other.freeMask == freeMask;

  @override
  int get hashCode => freeMask;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Image { free_mask: $freeMask }';
}

/// One-word interim abstraction consumed by the Warrant `dec` model.
final class AbsW {
  /// Abstraction of the given byte; throws [ArgumentError] outside `u8`.
  factory AbsW({required int w}) {
    if (w < 0 || w > 255) {
      throw ArgumentError.value(w, 'w', 'must be a u8 (0..255)');
    }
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

/// One-word record for the trait's fixed shape constant.
final class CfgB {
  /// Record of the given value; throws [ArgumentError] outside `u8`.
  factory CfgB({required int v}) {
    if (v < 0 || v > 255) {
      throw ArgumentError.value(v, 'v', 'must be a u8 (0..255)');
    }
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

/// `init`, represented as the evidence state image.
Image vosGhostInit() {
  final state = BitmapPool().init();
  return Image._(state._freeMask);
}

/// `alloc`, first projection: its enum result.
Alloc vosGhostAllocOut(Image state) {
  final (out, _) = BitmapPool().alloc(Bitmap._(state.freeMask));
  return out;
}

/// `alloc`, second projection: its successor image.
Image vosGhostAllocImg(Image state) {
  final (_, next) = BitmapPool().alloc(Bitmap._(state.freeMask));
  return Image._(next._freeMask);
}

/// `free`, first projection: its enum result.
Free vosGhostFreeOut(Image state, int id) {
  final (out, _) = BitmapPool().free(Bitmap._(state.freeMask), id);
  return out;
}

/// `free`, second projection: its successor image.
Image vosGhostFreeImg(Image state, int id) {
  final (_, next) = BitmapPool().free(Bitmap._(state.freeMask), id);
  return Image._(next._freeMask);
}

/// Read the image's byte for Warrant's Boolean-field decoder.
AbsW vosGhostAlphaW(Image state) => AbsW._(state.freeMask);

/// Read the fixed contract configuration from the production trait.
CfgB vosGhostCfgB() => CfgB._(BitmapPool().b);
