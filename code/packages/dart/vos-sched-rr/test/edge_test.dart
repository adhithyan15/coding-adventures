/// Edge-case, contract, and boundary tests for `vos-sched-rr`.
library;

import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';
import 'package:coding_adventures_vos_sched_rr/vos_sched_rr.dart';
import 'package:test/test.dart';

RoundRobin _sched() => RoundRobin();

Rr _stateOf(int mask, int ptr) {
  assert(ptr < 8);
  var s = _sched().init();
  if (ptr != 0) {
    final served = ptr - 1;
    s = _sched().insert(s, served).$2;
    s = _sched().dispatch(s).$2;
  }
  for (var t = 0; t < 8; t++) {
    if (mask >> t & 1 == 1) {
      s = _sched().insert(s, t).$2;
    }
  }
  return s;
}

void main() {
  group('debug spellings', () {
    test('Rr debug is pinned bytewise', () {
      expect(_sched().init().toString(), 'Rr { mask: 0, ptr: 0 }');
      expect(_stateOf(72, 3).toString(), 'Rr { mask: 72, ptr: 3 }');
    });

    test('ghost debug is pinned bytewise', () {
      expect(
        Image(mask: 72, ptr: 200).toString(),
        'Image { mask: 72, ptr: 200 }',
      );
      expect(AbsW(w: 72).toString(), 'AbsW { w: 72 }');
      expect(CfgN(v: 8).toString(), 'CfgN { v: 8 }');
    });

    test('ghost entry points render', () {
      expect(vosGhostInit().toString(), 'Image { mask: 0, ptr: 0 }');
      expect(vosGhostCfgN().toString(), 'CfgN { v: 8 }');
      expect(
        vosGhostAlphaW(Image(mask: 72, ptr: 200)).toString(),
        'AbsW { w: 72 }',
      );
    });
  });

  group('scan semantics', () {
    test('worked example from the docs', () {
      // mask 0x4a (threads 6, 3, 1), ptr 2: scan 2,3,... picks 3.
      final (p, s2) = _sched().dispatch(_stateOf(0x4a, 2));
      expect(p, Pick.run(3));
      expect(s2, _stateOf(0x42, 4));
    });

    test('hostile pointer reduces before use', () {
      // ptr 200 & 7 = 0: scan from 0 over {4} picks 4.
      final image = Image(mask: 0x10, ptr: 200);
      expect(vosGhostDispatchOut(image), Pick.run(4));
      expect(vosGhostDispatchImg(image), Image(mask: 0, ptr: 5));
    });

    test('empty mask leaves hostile pointers alone', () {
      final image = Image(mask: 0, ptr: 200);
      expect(vosGhostDispatchOut(image), Pick.idle);
      expect(vosGhostDispatchImg(image), image);
    });
  });

  group('state equality', () {
    test('same mask and pointer is equal', () {
      expect(_sched().init(), _sched().init());
      expect(_sched().init().hashCode, _sched().init().hashCode);
      expect(_stateOf(9, 3), _stateOf(9, 3));
      expect(_stateOf(9, 3).hashCode, _stateOf(9, 3).hashCode);
    });

    test('differing mask or pointer is unequal', () {
      expect(_stateOf(9, 3), isNot(_stateOf(10, 3)));
      expect(_stateOf(9, 3), isNot(_stateOf(9, 4)));
      expect(_stateOf(9, 3), isNot(_stateOf(10, 4)));
      expect(_sched().init() == 'rr', isFalse);
    });
  });

  group('ghost validation', () {
    test('payloads reject outside u8', () {
      expect(() => Image(mask: -1, ptr: 0), throwsArgumentError);
      expect(() => Image(mask: 256, ptr: 0), throwsArgumentError);
      expect(() => Image(mask: 0, ptr: -1), throwsArgumentError);
      expect(() => Image(mask: 0, ptr: 256), throwsArgumentError);
      expect(() => AbsW(w: -1), throwsArgumentError);
      expect(() => AbsW(w: 256), throwsArgumentError);
      expect(() => CfgN(v: -1), throwsArgumentError);
      expect(() => CfgN(v: 1 << 20), throwsArgumentError);
    });

    test('payload band edges accepted', () {
      expect(Image(mask: 0, ptr: 0), Image(mask: 0, ptr: 0));
      expect(Image(mask: 255, ptr: 255).ptr, 255);
      expect(AbsW(w: 0), AbsW(w: 0));
      expect(CfgN(v: 255).v, 255);
    });

    test('ghost equality and hash', () {
      expect(Image(mask: 3, ptr: 4), Image(mask: 3, ptr: 4));
      expect(
        Image(mask: 3, ptr: 4).hashCode,
        Image(mask: 3, ptr: 4).hashCode,
      );
      expect(Image(mask: 3, ptr: 4), isNot(Image(mask: 5, ptr: 4)));
      expect(Image(mask: 3, ptr: 4), isNot(Image(mask: 3, ptr: 6)));
      expect(Image(mask: 3, ptr: 4) == AbsW(w: 3), isFalse);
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
      final state = _stateOf(0xaa, 3);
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
      final image = Image(mask: 0xaa, ptr: 3);
      for (final bad in [-1, 300]) {
        expect(vosGhostInsertOut(image, bad), Upd.outOfRange);
        expect(vosGhostInsertImg(image, bad), image);
        expect(vosGhostRemoveOut(image, bad), Upd.outOfRange);
        expect(vosGhostRemoveImg(image, bad), image);
      }
    });
  });
}
