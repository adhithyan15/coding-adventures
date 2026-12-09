/// Edge-case, contract, and boundary tests for `vos-sched-any`.
library;

import 'package:coding_adventures_vos_sched_any/vos_sched_any.dart';
import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';
import 'package:test/test.dart';

AnySched _sched() => AnySched();

State _stateOf(int mask) {
  var s = _sched().init();
  for (var t = 0; t < 8; t++) {
    if (mask >> t & 1 == 1) {
      s = _sched().insert(s, t).$2;
    }
  }
  return s;
}

void main() {
  group('debug spellings', () {
    test('State debug is pinned bytewise', () {
      expect(
        _sched().init().toString(),
        'State { mask: 0, choice: 0 }',
      );
      expect(
        _stateOf(72).toString(),
        'State { mask: 72, choice: 0 }',
      );
    });

    test('ghost debug is pinned bytewise', () {
      expect(
        Image(mask: 72, choice: 0).toString(),
        'Image { mask: 72, choice: 0 }',
      );
      expect(AbsW(w: 72).toString(), 'AbsW { w: 72 }');
      expect(CfgN(v: 8).toString(), 'CfgN { v: 8 }');
    });

    test('ghost entry points render', () {
      expect(
        vosGhostInit().toString(),
        'Image { mask: 0, choice: 0 }',
      );
      expect(vosGhostCfgN().toString(), 'CfgN { v: 8 }');
      expect(
        vosGhostAlphaW(Image(mask: 72, choice: 200)).toString(),
        'AbsW { w: 72 }',
      );
    });
  });

  group('oracle dispatch', () {
    test('worked example from the docs', () {
      // mask 0x48: threads 6 and 3 ready.
      expect(
        vosGhostDispatchOut(Image(mask: 0x48, choice: 6)),
        Pick.run(6),
      );
      expect(
        vosGhostDispatchImg(Image(mask: 0x48, choice: 6)),
        Image(mask: 0x08, choice: 6),
      );
      expect(
        vosGhostDispatchOut(Image(mask: 0x48, choice: 3)),
        Pick.run(3),
      );
      expect(
        vosGhostDispatchImg(Image(mask: 0x48, choice: 3)),
        Image(mask: 0x40, choice: 3),
      );
      // 5 is not ready: validation fails.
      expect(
        vosGhostDispatchOut(Image(mask: 0x48, choice: 5)),
        Pick.idle,
      );
      expect(
        vosGhostDispatchImg(Image(mask: 0x48, choice: 5)),
        Image(mask: 0x48, choice: 5),
      );
      // 255 is the Idle witness.
      expect(
        vosGhostDispatchOut(Image(mask: 0x48, choice: 255)),
        Pick.idle,
      );
      expect(
        vosGhostDispatchImg(Image(mask: 0xff, choice: 255)),
        Image(mask: 0xff, choice: 255),
      );
    });

    test('production oracle stays zero forever', () {
      var state = _stateOf(0xff);
      for (var i = 0; i < 4; i++) {
        state = _sched().dispatch(state).$2;
      }
      state = _sched().insert(state, 1).$2;
      state = _sched().remove(state, 7).$2;
      expect(state.toString(), startsWith('State { mask: '));
      expect(state.toString(), endsWith(', choice: 0 }'));
    });

    test('insert and remove preserve the oracle', () {
      final image = Image(mask: 0x48, choice: 200);
      expect(vosGhostInsertImg(image, 0).choice, 200);
      expect(vosGhostInsertImg(image, 99).choice, 200);
      expect(vosGhostRemoveImg(image, 6).choice, 200);
      expect(vosGhostRemoveImg(image, 99).choice, 200);
      expect(vosGhostDispatchImg(image).choice, 200);
    });
  });

  group('state equality', () {
    test('same mask is equal', () {
      expect(_sched().init(), _sched().init());
      expect(_sched().init().hashCode, _sched().init().hashCode);
      expect(_stateOf(9), _stateOf(9));
      expect(_stateOf(9).hashCode, _stateOf(9).hashCode);
      expect(_stateOf(9), isNot(_stateOf(10)));
      expect(_sched().init() == 'state', isFalse);
    });
  });

  group('ghost validation', () {
    test('payloads reject outside u8', () {
      expect(() => Image(mask: -1, choice: 0), throwsArgumentError);
      expect(() => Image(mask: 256, choice: 0), throwsArgumentError);
      expect(() => Image(mask: 0, choice: -1), throwsArgumentError);
      expect(() => Image(mask: 0, choice: 256), throwsArgumentError);
      expect(() => AbsW(w: -1), throwsArgumentError);
      expect(() => AbsW(w: 256), throwsArgumentError);
      expect(() => CfgN(v: -1), throwsArgumentError);
      expect(() => CfgN(v: 1 << 20), throwsArgumentError);
    });

    test('payload band edges accepted', () {
      expect(Image(mask: 0, choice: 0), Image(mask: 0, choice: 0));
      expect(Image(mask: 255, choice: 255).choice, 255);
      expect(AbsW(w: 0), AbsW(w: 0));
      expect(CfgN(v: 255).v, 255);
    });

    test('ghost equality and hash', () {
      expect(Image(mask: 3, choice: 4), Image(mask: 3, choice: 4));
      expect(
        Image(mask: 3, choice: 4).hashCode,
        Image(mask: 3, choice: 4).hashCode,
      );
      expect(Image(mask: 3, choice: 4), isNot(Image(mask: 5, choice: 4)));
      expect(Image(mask: 3, choice: 4), isNot(Image(mask: 3, choice: 6)));
      expect(Image(mask: 3, choice: 4) == AbsW(w: 3), isFalse);
      expect(AbsW(w: 3), AbsW(w: 3));
      expect(AbsW(w: 3).hashCode, AbsW(w: 3).hashCode);
      expect(AbsW(w: 3), isNot(AbsW(w: 4)));
      expect(AbsW(w: 3) == 3, isFalse);
      expect(CfgN(v: 8), CfgN(v: 8));
      expect(CfgN(v: 8).hashCode, CfgN(v: 8).hashCode);
      expect(CfgN(v: 8), isNot(CfgN(v: 7)));
      expect(CfgN(v: 8) == 'cfg', isFalse);
    });
  });

  group('total ids', () {
    test('out-of-band ids are out-of-range no-ops', () {
      final state = _stateOf(0xaa);
      for (final bad in [-1, -256, 256, 1 << 40]) {
        final (u1, s1) = _sched().insert(state, bad);
        expect(u1, Upd.outOfRange);
        expect(s1, state);
        final (u2, s2) = _sched().remove(state, bad);
        expect(u2, Upd.outOfRange);
        expect(s2, state);
      }
    });

    test('ghost forwards out-of-band ids too', () {
      final image = Image(mask: 0xaa, choice: 7);
      for (final bad in [-1, 300]) {
        expect(vosGhostInsertOut(image, bad), Upd.outOfRange);
        expect(vosGhostInsertImg(image, bad), image);
        expect(vosGhostRemoveOut(image, bad), Upd.outOfRange);
        expect(vosGhostRemoveImg(image, bad), image);
      }
    });
  });
}
