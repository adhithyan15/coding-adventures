library;

// SPDX-License-Identifier: Apache-2.0
//
// The most-general scheduler, for evidence only (VOS-012a).
//
// The state is the ready set (one byte) plus one more byte,
// `choice`: the oracle. `dispatch` proposes the oracle's
// thread, validates it (`t < 8` and bit `t` set), defaults to
// `Idle` otherwise, and clears the bit when a thread runs.
// `insert` and `remove` keep the oracle and do not depend on
// it; no operation moves it.
//
// This package is all the safety tier's choices at once: sound
// (only permitted answers) and covering (every permitted
// answer occurs for some oracle value). It is not a scheduler
// to boot.
//
// The evidence-only ghost face mirrors the exact state shape
// and is the only code that can write the oracle. In the
// reference it sits behind a Cargo feature absent from
// ordinary builds; Dart has no features, so it ships as
// ordinary library API, documented as evidence-only.
//
// Fidelity notes: [State]'s fields stay private — production
// states arise only through [AnySched] (whose oracle therefore
// always reads 0). Thread ids are total over ints: anything
// outside `0..8` answers out-of-range. Ghost payloads validate
// the `u8` band.

import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';

/// The scheduler state: the ready set and the oracle register.
final class State {
  const State._(this._mask, this._choice);

  /// Bit `t` is set when thread `t` is ready.
  final int _mask;

  /// The oracle: the thread `dispatch` proposes.
  final int _choice;

  // Proof of mask-only comparison: every production State
  // carries choice 0 by induction (init sets 0; insert,
  // remove, and dispatch preserve it verbatim), so mask
  // equality is full equality on all constructible states. A
  // choice conjunct would add a branch whose false side no
  // test can reach; the reference's derived PartialEq agrees
  // on every reachable input.
  @override
  bool operator ==(Object other) => other is State && other._mask == _mask;

  @override
  int get hashCode => _mask;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'State { mask: $_mask, choice: $_choice }';
}

/// The implementation marker: the type that carries the `Sched` impl.
final class AnySched implements Sched<State> {
  @override
  int get n => 8;

  /// No thread is ready, and the oracle starts at 0.
  @override
  State init() => const State._(0, 0);

  /// Thread `t` becomes ready. Already ready: `Unchanged`.
  /// Outside `0..8`: `OutOfRange`, state untouched. The oracle
  /// is carried over: this operation never reads it.
  @override
  (Upd, State) insert(State s, int t) {
    if (t < 0 || t >= n) {
      return (Upd.outOfRange, s);
    }
    final bit = _bitOf(t);
    if (s._mask & bit != 0) {
      return (Upd.unchanged, s);
    } else {
      return (Upd.changed, State._(s._mask | bit, s._choice));
    }
  }

  /// Thread `t` stops being ready. Not ready: `Unchanged`.
  /// Outside `0..8`: `OutOfRange`, state untouched.
  @override
  (Upd, State) remove(State s, int t) {
    if (t < 0 || t >= n) {
      return (Upd.outOfRange, s);
    }
    final bit = _bitOf(t);
    if (s._mask & bit == 0) {
      return (Upd.unchanged, s);
    } else {
      return (Upd.changed, State._(s._mask & ~bit, s._choice));
    }
  }

  /// Propose the oracle's thread, validate it, default to
  /// `Idle`; running a thread removes it from the ready set.
  /// The oracle is unchanged.
  @override
  (Pick, State) dispatch(State s) {
    final t = s._choice;
    if (t < n && s._mask & _bitOf(t) != 0) {
      return (
        Pick.run(t),
        State._(s._mask & ~_bitOf(t), s._choice),
      );
    } else {
      return (Pick.idle, s);
    }
  }
}

/// The mask with only bit `t` set, for `t < 8`.
int _bitOf(int t) => 1 << t;

void _checkU8(int value, String name) {
  if (value < 0 || value > 255) {
    throw ArgumentError.value(value, name, 'must be a u8 (0..255)');
  }
}

/// The state with its fields public: exactly the fields of [State].
final class Image {
  /// Mirror with the given fields; throws [ArgumentError] outside `u8`.
  factory Image({required int mask, required int choice}) {
    _checkU8(mask, 'mask');
    _checkU8(choice, 'choice');
    return Image._(mask, choice);
  }

  const Image._(this.mask, this.choice);

  /// The ready-set bitmap.
  final int mask;

  /// The oracle byte.
  final int choice;

  @override
  bool operator ==(Object other) =>
      other is Image && other.mask == mask && other.choice == choice;

  @override
  int get hashCode => Object.hash(mask, choice);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Image { mask: $mask, choice: $choice }';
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
  final state = AnySched().init();
  return Image._(state._mask, state._choice);
}

/// `insert`, first projection: the answer.
Upd vosGhostInsertOut(Image s, int t) {
  final (o, _) = AnySched().insert(State._(s.mask, s.choice), t);
  return o;
}

/// `insert`, second projection: the new state.
Image vosGhostInsertImg(Image s, int t) {
  final (_, next) = AnySched().insert(State._(s.mask, s.choice), t);
  return Image._(next._mask, next._choice);
}

/// `remove`, first projection: the answer.
Upd vosGhostRemoveOut(Image s, int t) {
  final (o, _) = AnySched().remove(State._(s.mask, s.choice), t);
  return o;
}

/// `remove`, second projection: the new state.
Image vosGhostRemoveImg(Image s, int t) {
  final (_, next) = AnySched().remove(State._(s.mask, s.choice), t);
  return Image._(next._mask, next._choice);
}

/// `dispatch`, first projection: the choice.
Pick vosGhostDispatchOut(Image s) {
  final (o, _) = AnySched().dispatch(State._(s.mask, s.choice));
  return o;
}

/// `dispatch`, second projection: the new state.
Image vosGhostDispatchImg(Image s) {
  final (_, next) = AnySched().dispatch(State._(s.mask, s.choice));
  return Image._(next._mask, next._choice);
}

/// The abstraction: the mask read as "bit i is thread i"; the oracle is dropped.
AbsW vosGhostAlphaW(Image s) => AbsW._(s.mask);

/// The configuration constant, read from the trait.
CfgN vosGhostCfgN() => CfgN._(AnySched().n);
