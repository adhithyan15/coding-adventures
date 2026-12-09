/// Edge-case, contract, and boundary tests for `vos-sched-contract`.
library;

import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';
import 'package:test/test.dart';

void main() {
  group('debug spellings', () {
    test('Upd debug is pinned bytewise', () {
      expect(Upd.changed.toString(), 'Changed');
      expect(Upd.unchanged.toString(), 'Unchanged');
      expect(Upd.outOfRange.toString(), 'OutOfRange');
    });

    test('Pick debug is pinned bytewise', () {
      expect(Pick.idle.toString(), 'Idle');
      expect(Pick.run(0).toString(), 'Run(0)');
      expect(Pick.run(3).toString(), 'Run(3)');
      expect(Pick.run(255).toString(), 'Run(255)');
    });
  });

  group('validation', () {
    test('Pick.run rejects outside u8', () {
      expect(() => Pick.run(-1), throwsArgumentError);
      expect(() => Pick.run(256), throwsArgumentError);
      expect(() => Pick.run(1 << 40), throwsArgumentError);
      expect(() => Pick.run(-(1 << 40)), throwsArgumentError);
    });

    test('Pick.run accepts the full u8 band', () {
      for (var i = 0; i < 256; i++) {
        expect(Pick.run(i).toString(), 'Run($i)');
      }
    });
  });

  group('equality', () {
    test('Upd equality and hash', () {
      expect(Upd.changed, Upd.changed);
      expect(Upd.unchanged, Upd.unchanged);
      expect(Upd.outOfRange, Upd.outOfRange);
      expect(Upd.changed.hashCode, Upd.changed.hashCode);
      expect(Upd.unchanged.hashCode, Upd.unchanged.hashCode);
      expect(Upd.outOfRange.hashCode, Upd.outOfRange.hashCode);
      expect(Upd.changed, isNot(Upd.unchanged));
      expect(Upd.changed, isNot(Upd.outOfRange));
      expect(Upd.unchanged, isNot(Upd.outOfRange));
      expect(Upd.changed == Pick.idle, isFalse);
      expect(Upd.unchanged == 'Unchanged', isFalse);
    });

    test('Pick equality and hash', () {
      expect(Pick.idle, Pick.idle);
      expect(Pick.idle.hashCode, Pick.idle.hashCode);
      expect(Pick.run(6), Pick.run(6));
      expect(Pick.run(6).hashCode, Pick.run(6).hashCode);
      expect(Pick.run(6), isNot(Pick.run(7)));
      expect(Pick.idle, isNot(Pick.run(0)));
      expect(Pick.run(0), isNot(Pick.idle));
      expect(Pick.idle == Upd.changed, isFalse);
      expect(Pick.run(1) == 1, isFalse);
    });
  });

  group('sealed exhaustiveness', () {
    test('switches cover every variant', () {
      String renderUpd(Upd u) => switch (u) {
            UpdChanged() => 'changed',
            UpdUnchanged() => 'unchanged',
            UpdOutOfRange() => 'out-of-range',
          };
      String renderPick(Pick p) => switch (p) {
            PickIdle() => 'idle',
            PickRun(:final id) => 'run:$id',
          };
      expect(renderUpd(Upd.changed), 'changed');
      expect(renderUpd(Upd.unchanged), 'unchanged');
      expect(renderUpd(Upd.outOfRange), 'out-of-range');
      expect(renderPick(Pick.idle), 'idle');
      expect(renderPick(Pick.run(5)), 'run:5');
    });
  });
}
