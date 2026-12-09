library;

// SPDX-License-Identifier: Apache-2.0
//
// A round-robin scheduler in two bytes (VOS-012b).
//
// `mask` is the ready set (bit `t` set when thread `t` is
// ready); `ptr` is the rotation pointer, the thread id where
// the next scan starts. `dispatch` scans from `ptr`, picks
// the first ready thread, clears its bit, and moves the
// pointer one past it — the thread that just ran is the last
// one the next scan reaches.
//
// The scan is loop-free: rotate the mask right by `p`, take
// the lowest set bit of the rotation, locate it with a
// three-stage `clz8`. Every operation is total: an out-of-range
// thread id answers `Upd.outOfRange`, an empty mask answers
// `Pick.idle`, and a pointer outside `0..8` is reduced `& 7`
// before use.
//
// The evidence-only ghost face mirrors the exact state shape.
// In the reference it sits behind a Cargo feature absent from
// ordinary builds; Dart has no features, so it ships as
// ordinary library API, documented as evidence-only.
//
// Fidelity notes: [Rr]'s fields stay private — states arise
// only through [RoundRobin]. `wrapping_shl/shr` map to shifts
// with byte/moduled amounts; `!bit` maps to `~bit` (equal on
// non-negative operands); `isolate_lowest_one` maps to
// `r & (-r & 0xff)`. The rotation is exact for every `u8`
// pointer, matching the wrapping amounts. Thread ids are
// total over ints. Ghost payloads validate the `u8` band.

import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';

/// The scheduler state: the ready set and the rotation pointer.
final class Rr {
  const Rr._(this._mask, this._ptr);

  final int _mask;
  final int _ptr;

  @override
  bool operator ==(Object other) =>
      other is Rr && other._mask == _mask && other._ptr == _ptr;

  @override
  int get hashCode => Object.hash(_mask, _ptr);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Rr { mask: $_mask, ptr: $_ptr }';
}

/// The implementation marker: the type that carries the `Sched` impl.
final class RoundRobin implements Sched<Rr> {
  @override
  int get n => 8;

  /// No thread is ready, and the scan starts at thread 0.
  @override
  Rr init() => const Rr._(0, 0);

  /// Thread `t` becomes ready. Already ready: `Unchanged`.
  /// Outside `0..8`: `OutOfRange`, state untouched. The pointer
  /// is never moved.
  @override
  (Upd, Rr) insert(Rr s, int t) {
    if (t < 0 || t >= n) {
      return (Upd.outOfRange, s);
    }
    final bit = _bitOf(t);
    if (s._mask & bit != 0) {
      return (Upd.unchanged, s);
    } else {
      return (Upd.changed, Rr._(s._mask | bit, s._ptr));
    }
  }

  /// Thread `t` stops being ready. Not ready: `Unchanged`.
  /// Outside `0..8`: `OutOfRange`, state untouched. The pointer
  /// is never moved.
  @override
  (Upd, Rr) remove(Rr s, int t) {
    if (t < 0 || t >= n) {
      return (Upd.outOfRange, s);
    }
    final bit = _bitOf(t);
    if (s._mask & bit == 0) {
      return (Upd.unchanged, s);
    } else {
      return (Upd.changed, Rr._(s._mask & ~bit, s._ptr));
    }
  }

  /// Choose the first ready thread at or after the pointer
  /// (wrapping at 8), remove it and move the pointer one past
  /// it; `Idle` and no change when none is ready.
  @override
  (Pick, Rr) dispatch(Rr s) {
    if (s._mask == 0) {
      return (Pick.idle, s);
    }
    final p = s._ptr & 7;
    final r = _rotr8(s._mask, p);
    // `r != 0` because the mask is non-zero and a rotation
    // keeps its bits, so `low != 0` and `7 - clz8(low)` is in
    // 0..8; Pick.run's validation would fail loud if the proof
    // ever broke.
    final low = r & (-r & 0xff);
    final offset = 7 - _clz8(low);
    final t = (p + offset) & 7;
    return (
      Pick.run(t),
      Rr._(s._mask & ~_bitOf(t), (t + 1) & 7),
    );
  }
}

/// Leading zeros of a byte as a three-stage binary search.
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

/// The mask rotated right by `p`: bit `i` of the result is bit
/// `(p + i) & 7` of the mask. Exact for every `u8` pointer,
/// matching the reference wrapping amounts.
int _rotr8(int mask, int p) {
  final r = p & 0xff;
  return ((mask >> (r % 8)) | (mask << ((8 - r) % 8))) & 0xff;
}

void _checkU8(int value, String name) {
  if (value < 0 || value > 255) {
    throw ArgumentError.value(value, name, 'must be a u8 (0..255)');
  }
}

/// The state with its fields public: exactly the fields of [Rr].
final class Image {
  /// Mirror with the given fields; throws [ArgumentError] outside `u8`.
  factory Image({required int mask, required int ptr}) {
    _checkU8(mask, 'mask');
    _checkU8(ptr, 'ptr');
    return Image._(mask, ptr);
  }

  const Image._(this.mask, this.ptr);

  /// The ready-set bitmap.
  final int mask;

  /// The rotation pointer.
  final int ptr;

  @override
  bool operator ==(Object other) =>
      other is Image && other.mask == mask && other.ptr == ptr;

  @override
  int get hashCode => Object.hash(mask, ptr);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Image { mask: $mask, ptr: $ptr }';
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
  final state = RoundRobin().init();
  return Image._(state._mask, state._ptr);
}

/// `insert`, first projection: the answer.
Upd vosGhostInsertOut(Image s, int t) {
  final (o, _) = RoundRobin().insert(Rr._(s.mask, s.ptr), t);
  return o;
}

/// `insert`, second projection: the new state.
Image vosGhostInsertImg(Image s, int t) {
  final (_, next) = RoundRobin().insert(Rr._(s.mask, s.ptr), t);
  return Image._(next._mask, next._ptr);
}

/// `remove`, first projection: the answer.
Upd vosGhostRemoveOut(Image s, int t) {
  final (o, _) = RoundRobin().remove(Rr._(s.mask, s.ptr), t);
  return o;
}

/// `remove`, second projection: the new state.
Image vosGhostRemoveImg(Image s, int t) {
  final (_, next) = RoundRobin().remove(Rr._(s.mask, s.ptr), t);
  return Image._(next._mask, next._ptr);
}

/// `dispatch`, first projection: the choice.
Pick vosGhostDispatchOut(Image s) {
  final (o, _) = RoundRobin().dispatch(Rr._(s.mask, s.ptr));
  return o;
}

/// `dispatch`, second projection: the new state.
Image vosGhostDispatchImg(Image s) {
  final (_, next) = RoundRobin().dispatch(Rr._(s.mask, s.ptr));
  return Image._(next._mask, next._ptr);
}

/// The abstraction: the mask read as "bit i is thread i"; the pointer is dropped.
AbsW vosGhostAlphaW(Image s) => AbsW._(s.mask);

/// The configuration constant, read from the trait.
CfgN vosGhostCfgN() => CfgN._(RoundRobin().n);
