/// Behavioral mirrors of the Rust `vos-sched-any` test suite:
/// the eight `#[test]`s in `tests/behaviour.rs` (the last
/// three are ghost-gated in the reference; the port ships the
/// evidence face unconditionally).
library;

import 'package:coding_adventures_vos_sched_any/vos_sched_any.dart';
import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';
import 'package:test/test.dart';

AnySched _sched() => AnySched();

/// The state whose ready set is exactly the bits of [mask], oracle 0.
State _stateOf(int mask) {
  var s = _sched().init();
  for (var t = 0; t < 8; t++) {
    if (mask >> t & 1 == 1) {
      final (u, next) = _sched().insert(s, t);
      expect(u, Upd.changed);
      s = next;
    }
  }
  return s;
}

/// A dispatch under test: `(mask, oracle) -> (pick, new mask, new oracle)`.
typedef _Dispatch = (Pick, int, int) Function(int mask, int c);

/// What the safety tier permits for a mask: `Idle` and each ready thread.
List<Pick> _permitted(int mask) => [
      Pick.idle,
      for (var t = 0; t < 8; t++)
        if (mask >> t & 1 == 1) Pick.run(t),
    ];

/// The mask after the permitted pick [p]: the chosen thread leaves.
int _after(int mask, Pick p) => switch (p) {
      PickIdle() => mask,
      PickRun(:final id) => mask & ~(1 << id),
    };

/// Sound: for every mask and oracle value the output is permitted, the chosen
/// thread (and only it) leaves, and the oracle is not moved.
bool _isSound(_Dispatch d) {
  for (var mask = 0; mask <= 255; mask++) {
    for (var c = 0; c <= 255; c++) {
      final (p, m2, c2) = d(mask, c);
      if (!(_permitted(mask).contains(p) && m2 == _after(mask, p) && c2 == c)) {
        return false;
      }
    }
  }
  return true;
}

/// Covering: every permitted output occurs for some oracle value.
bool _isCovering(_Dispatch d) {
  for (var mask = 0; mask <= 255; mask++) {
    for (final want in _permitted(mask)) {
      final witness = switch (want) {
        PickIdle() => 255,
        PickRun(:final id) => id,
      };
      if (d(mask, witness).$1 != want) {
        return false;
      }
    }
  }
  return true;
}

(Pick, int, int) _real(int mask, int c) {
  // The reference, written the obvious way: propose `c`, validate, default
  // to Idle.
  if (c < 8 && mask >> c & 1 == 1) {
    return (Pick.run(c), mask & ~(1 << c), c);
  } else {
    return (Pick.idle, mask, c);
  }
}

/// Ignores the oracle: always proposes the top ready thread.
(Pick, int, int) _oracleIgnoring(int mask, int c) {
  for (var t = 7; t >= 0; t--) {
    if (mask >> t & 1 == 1) {
      return (Pick.run(t), mask & ~(1 << t), c);
    }
  }
  return (Pick.idle, mask, c);
}

/// Skips validation: runs whatever thread the oracle names below 8, ready or not.
(Pick, int, int) _nonMember(int mask, int c) {
  if (c < 8) {
    return (Pick.run(c), mask & ~(1 << c), c);
  } else {
    return (Pick.idle, mask, c);
  }
}

/// Moves the oracle.
(Pick, int, int) _movesTheOracle(int mask, int c) {
  final (p, m, _) = _real(mask, c);
  return (p, m, (c + 1) & 0xff);
}

/// The production `dispatch`, driven through the ghost face
/// (the only way to set the oracle).
(Pick, int, int) _ghostDispatch(int mask, int choice) {
  final img = Image(mask: mask, choice: choice);
  final n = vosGhostDispatchImg(img);
  return (vosGhostDispatchOut(img), n.mask, n.choice);
}

void main() {
  group('mirrors', () {
    test('n is eight', () {
      expect(_sched().n, 8);
    });

    test('init is empty and dispatches idle', () {
      expect(_sched().init(), _stateOf(0));
      expect(
        _sched().dispatch(_sched().init()),
        (Pick.idle, _sched().init()),
      );
    });

    test('insert and remove match the reference for every state and id', () {
      for (var mask = 0; mask <= 255; mask++) {
        for (var t = 0; t <= 255; t++) {
          final (u, s2) = _sched().insert(_stateOf(mask), t);
          if (t >= 8) {
            expect((u, s2), (Upd.outOfRange, _stateOf(mask)));
          } else if (mask >> t & 1 == 1) {
            expect((u, s2), (Upd.unchanged, _stateOf(mask)));
          } else {
            expect((u, s2), (Upd.changed, _stateOf(mask | 1 << t)));
          }
          final (u2, s3) = _sched().remove(_stateOf(mask), t);
          if (t >= 8) {
            expect((u2, s3), (Upd.outOfRange, _stateOf(mask)));
          } else if (mask >> t & 1 == 0) {
            expect((u2, s3), (Upd.unchanged, _stateOf(mask)));
          } else {
            expect((u2, s3), (Upd.changed, _stateOf(mask & ~(1 << t))));
          }
        }
      }
    });

    test('the shipped oracle is zero so dispatch runs thread zero when ready',
        () {
      for (var mask = 0; mask <= 255; mask++) {
        final (p, s2) = _sched().dispatch(_stateOf(mask));
        if (mask & 1 == 1) {
          expect((p, s2), (Pick.run(0), _stateOf(mask & ~1)));
        } else {
          expect((p, s2), (Pick.idle, _stateOf(mask)));
        }
      }
    });

    test('the checks accept the reference dispatch and reject each mutant', () {
      expect(_isSound(_real) && _isCovering(_real), isTrue);
      // An oracle-ignoring dispatch is sound but not covering.
      expect(_isSound(_oracleIgnoring), isTrue);
      expect(_isCovering(_oracleIgnoring), isFalse);
      // A dispatch that returns a non-member is not sound (but covering).
      expect(_isSound(_nonMember), isFalse);
      expect(_isCovering(_nonMember), isTrue);
      expect(_isSound(_movesTheOracle), isFalse);
    });

    test('the wrappers forward and the oracle is writable only here', () {
      expect(vosGhostInit(), Image(mask: 0, choice: 0));
      expect(vosGhostCfgN(), CfgN(v: 8));
      for (final mask in [0, 1, 72, 255]) {
        for (final choice in [0, 3, 7, 8, 255]) {
          final img = Image(mask: mask, choice: choice);
          expect(vosGhostAlphaW(img), AbsW(w: mask));
          // alpha forgets the oracle: two images with the same mask are one
          // abstract state.
          expect(
            vosGhostAlphaW(img),
            vosGhostAlphaW(Image(mask: mask, choice: 1)),
          );
          for (final t in [0, 3, 7, 8, 255]) {
            final (u, _) = _sched().insert(_stateOf(mask), t);
            expect(vosGhostInsertOut(img, t), u);
            final (u2, _) = _sched().remove(_stateOf(mask), t);
            expect(vosGhostRemoveOut(img, t), u2);
            // insert and remove never read or move the oracle.
            expect(vosGhostInsertImg(img, t).choice, choice);
            expect(vosGhostRemoveImg(img, t).choice, choice);
          }
        }
      }
    });

    test(
        'the production dispatch is sound and covering for every mask and oracle',
        () {
      expect(_isSound(_ghostDispatch), isTrue);
      expect(_isCovering(_ghostDispatch), isTrue);
    });

    test('the hand written reference agrees with the production dispatch', () {
      for (var mask = 0; mask <= 255; mask++) {
        for (var c = 0; c <= 255; c++) {
          expect(
            _ghostDispatch(mask, c),
            _real(mask, c),
            reason: 'mask $mask oracle $c',
          );
        }
      }
    });
  });
}
