library;

// SPDX-License-Identifier: Apache-2.0
//
// A fixed-priority scheduler in one byte (VOS-011).
//
// The ready set is one byte. Bit `t` is set when thread `t`
// is ready; a larger id is a higher priority. `dispatch`
// finds the highest set bit (`7 - clz8(mask)`) and clears it.
// The leading-zero count is a three-stage binary search with
// no loop, so its cost is visible in the source.
//
// Every operation is total: a thread id outside `0..8` is
// answered `Upd.outOfRange` and the state is returned
// unchanged.
//
// The evidence-only ghost face mirrors the private field and
// forwards each production operation. In the reference it sits
// behind a Cargo feature absent from ordinary builds; Dart has
// no features, so it ships as ordinary library API,
// documented as evidence-only.
//
// Fidelity notes: [Bitmap]'s mask stays private — states
// arise only through [FpBitmap]. `wrapping_shl` maps to
// `<<` masked to a byte; `!bit` maps to `~bit` (equal on
// non-negative operands). Thread ids are total over ints:
// anything outside `0..8` (including negatives, which the
// reference type cannot express) answers out-of-range, matching
// the documented "every operation is total". Ghost payloads
// validate the `u8` band.

import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';

/// The scheduler state: the ready set as a bitmap.
final class Bitmap {
  const Bitmap._(this._mask);

  final int _mask;

  @override
  bool operator ==(Object other) => other is Bitmap && other._mask == _mask;

  @override
  int get hashCode => _mask;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Bitmap { mask: $_mask }';
}

/// The implementation marker: the type that carries the `Sched` impl.
final class FpBitmap implements Sched<Bitmap> {
  @override
  int get n => 8;

  /// No thread is ready: the empty set is the zero byte.
  @override
  Bitmap init() => const Bitmap._(0);

  /// Thread `t` becomes ready. Already ready: `Unchanged`.
  /// Outside `0..8`: `OutOfRange`, state untouched.
  @override
  (Upd, Bitmap) insert(Bitmap s, int t) {
    if (t < 0 || t >= n) {
      return (Upd.outOfRange, s);
    }
    final bit = _bitOf(t);
    if (s._mask & bit != 0) {
      return (Upd.unchanged, s);
    } else {
      return (Upd.changed, Bitmap._(s._mask | bit));
    }
  }

  /// Thread `t` stops being ready. Not ready: `Unchanged`.
  /// Outside `0..8`: `OutOfRange`, state untouched.
  @override
  (Upd, Bitmap) remove(Bitmap s, int t) {
    if (t < 0 || t >= n) {
      return (Upd.outOfRange, s);
    }
    final bit = _bitOf(t);
    if (s._mask & bit == 0) {
      return (Upd.unchanged, s);
    } else {
      return (Upd.changed, Bitmap._(s._mask & ~bit));
    }
  }

  /// Choose the highest-priority ready thread and remove it;
  /// `Idle` when none is ready.
  @override
  (Pick, Bitmap) dispatch(Bitmap s) {
    if (s._mask == 0) {
      return (Pick.idle, s);
    }
    final top = 7 - _clz8(s._mask);
    return (
      Pick.run(top),
      Bitmap._(s._mask & ~_bitOf(top)),
    );
  }
}

/// Leading zeros of a byte as a three-stage binary search.
///
/// Each stage asks "are the top `k` bits all zero?". If so the
/// answer gets `k` larger and the byte is shifted left by `k`.
/// Transcribed from the reference `const fn`, including the
/// byte-masking `wrapping_shl` semantics.
int _clz8(int x) {
  var v = x & 0xff;
  final e4 = v >> 4 == 0 ? 1 : 0;
  v = (v << (e4 << 2)) & 0xff;
  final e2 = v >> 6 == 0 ? 1 : 0;
  v = (v << (e2 << 1)) & 0xff;
  final e1 = v >> 7 == 0 ? 1 : 0;
  v = (v << e1) & 0xff;
  return (e4 << 2) + (e2 << 1) + e1 + (v == 0 ? 1 : 0);
}

/// The mask with only bit `t` set, for `t < 8`.
int _bitOf(int t) => 1 << t;

void _checkU8(int value, String name) {
  if (value < 0 || value > 255) {
    throw ArgumentError.value(value, name, 'must be a u8 (0..255)');
  }
}

/// The state with its field public: exactly the fields of [Bitmap].
final class Image {
  /// Mirror with the given mask; throws [ArgumentError] outside `u8`.
  factory Image({required int mask}) {
    _checkU8(mask, 'mask');
    return Image._(mask);
  }

  const Image._(this.mask);

  /// The ready-set bitmap.
  final int mask;

  @override
  bool operator ==(Object other) => other is Image && other.mask == mask;

  @override
  int get hashCode => mask;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Image { mask: $mask }';
}

/// The abstraction `alpha`, as a one-field record of an integer.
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

/// The configuration constant `N`, as a one-field record of an integer.
final class CfgN {
  /// Record of the given value; throws [ArgumentError] outside `u8`.
  factory CfgN({required int v}) {
    _checkU8(v, 'v');
    return CfgN._(v);
  }

  const CfgN._(this.v);

  /// The shape constant.
  final int v;

  @override
  bool operator ==(Object other) => other is CfgN && other.v == v;

  @override
  int get hashCode => v;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'CfgN { v: $v }';
}

/// `init`, as an image.
Image vosGhostInit() {
  final state = FpBitmap().init();
  return Image._(state._mask);
}

/// `insert`, first projection: the answer.
Upd vosGhostInsertOut(Image s, int t) {
  final (o, _) = FpBitmap().insert(Bitmap._(s.mask), t);
  return o;
}

/// `insert`, second projection: the new state.
Image vosGhostInsertImg(Image s, int t) {
  final (_, next) = FpBitmap().insert(Bitmap._(s.mask), t);
  return Image._(next._mask);
}

/// `remove`, first projection: the answer.
Upd vosGhostRemoveOut(Image s, int t) {
  final (o, _) = FpBitmap().remove(Bitmap._(s.mask), t);
  return o;
}

/// `remove`, second projection: the new state.
Image vosGhostRemoveImg(Image s, int t) {
  final (_, next) = FpBitmap().remove(Bitmap._(s.mask), t);
  return Image._(next._mask);
}

/// `dispatch`, first projection: the choice.
Pick vosGhostDispatchOut(Image s) {
  final (o, _) = FpBitmap().dispatch(Bitmap._(s.mask));
  return o;
}

/// `dispatch`, second projection: the new state.
Image vosGhostDispatchImg(Image s) {
  final (_, next) = FpBitmap().dispatch(Bitmap._(s.mask));
  return Image._(next._mask);
}

/// The abstraction: the mask itself, read as "bit i is thread i".
AbsW vosGhostAlphaW(Image s) => AbsW._(s.mask);

/// The configuration constant, read from the trait.
CfgN vosGhostCfgN() => CfgN._(FpBitmap().n);
