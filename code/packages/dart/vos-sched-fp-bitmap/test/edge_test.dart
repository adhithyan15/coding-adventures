/// Edge-case, contract, and boundary tests for `vos-sched-fp-bitmap`.
library;

import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';
import 'package:coding_adventures_vos_sched_fp_bitmap/vos_sched_fp_bitmap.dart';
import 'package:test/test.dart';

FpBitmap _sched() => FpBitmap();

Bitmap _stateOf(int mask) {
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
    test('Bitmap debug is pinned bytewise', () {
      expect(_sched().init().toString(), 'Bitmap { mask: 0 }');
      expect(_stateOf(64).toString(), 'Bitmap { mask: 64 }');
      expect(_stateOf(0xff).toString(), 'Bitmap { mask: 255 }');
    });

    test('ghost debug is pinned bytewise', () {
      expect(Image(mask: 7).toString(), 'Image { mask: 7 }');
      expect(AbsW(w: 9).toString(), 'AbsW { w: 9 }');
      expect(CfgN(v: 8).toString(), 'CfgN { v: 8 }');
    });

    test('ghost entry points render', () {
      expect(vosGhostInit().toString(), 'Image { mask: 0 }');
      expect(vosGhostCfgN().toString(), 'CfgN { v: 8 }');
      expect(
        vosGhostAlphaW(Image(mask: 19)).toString(),
        'AbsW { w: 19 }',
      );
    });
  });

  group('leading-zero boundaries', () {
    test('single-bit masks dispatch their bit', () {
      for (var t = 0; t < 8; t++) {
        final (p, s2) = _sched().dispatch(_stateOf(1 << t));
        expect(p, Pick.run(t));
        expect(s2, _sched().init());
      }
    });

    test('full mask dispatches 7', () {
      final (p, s2) = _sched().dispatch(_stateOf(0xff));
      expect(p, Pick.run(7));
      expect(s2, _stateOf(0x7f));
    });

    test('ghost dispatch matches on boundaries', () {
      for (final mask in [0, 1, 2, 0x40, 0x80, 0x81, 0xff]) {
        final image = Image(mask: mask);
        final (p, s2) = _sched().dispatch(_stateOf(mask));
        expect(vosGhostDispatchOut(image), p);
        expect(vosGhostDispatchImg(image).mask, _alphaOf(s2));
      }
    });
  });

  group('state equality', () {
    test('same mask is equal', () {
      expect(_sched().init(), _sched().init());
      expect(_sched().init().hashCode, _sched().init().hashCode);
      expect(_stateOf(9), _stateOf(9));
      expect(_stateOf(9).hashCode, _stateOf(9).hashCode);
      expect(_stateOf(9), isNot(_stateOf(10)));
      expect(_sched().init() == 'bitmap', isFalse);
    });
  });

  group('ghost validation', () {
    test('payloads reject outside u8', () {
      expect(() => Image(mask: -1), throwsArgumentError);
      expect(() => Image(mask: 256), throwsArgumentError);
      expect(() => AbsW(w: -1), throwsArgumentError);
      expect(() => AbsW(w: 256), throwsArgumentError);
      expect(() => CfgN(v: -1), throwsArgumentError);
      expect(() => CfgN(v: 1 << 20), throwsArgumentError);
    });

    test('payload band edges accepted', () {
      expect(Image(mask: 0), Image(mask: 0));
      expect(Image(mask: 255).mask, 255);
      expect(AbsW(w: 0), AbsW(w: 0));
      expect(CfgN(v: 255).v, 255);
    });

    test('ghost equality and hash', () {
      expect(Image(mask: 3), Image(mask: 3));
      expect(Image(mask: 3).hashCode, Image(mask: 3).hashCode);
      expect(Image(mask: 3), isNot(Image(mask: 4)));
      expect(Image(mask: 3) == AbsW(w: 3), isFalse);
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
      final image = Image(mask: 0xaa);
      for (final bad in [-1, 300]) {
        expect(vosGhostInsertOut(image, bad), Upd.outOfRange);
        expect(vosGhostInsertImg(image, bad), image);
        expect(vosGhostRemoveOut(image, bad), Upd.outOfRange);
        expect(vosGhostRemoveImg(image, bad), image);
      }
    });
  });
}

/// The mask of a state, found by exhaustive search.
int _alphaOf(Bitmap s) {
  for (var m = 0; m <= 255; m++) {
    if (_stateOf(m) == s) {
      return m;
    }
  }
  throw StateError('no mask builds $s');
}
