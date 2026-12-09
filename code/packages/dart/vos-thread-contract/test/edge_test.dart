/// Edge-case, contract, and boundary tests for `vos-thread-contract`.
library;

import 'package:coding_adventures_vos_thread_contract/vos_thread_contract.dart';
import 'package:test/test.dart';

void main() {
  group('debug spellings', () {
    test('Config debug is pinned bytewise', () {
      expect(
        const Config(high0: true, tag0: false, tag1: true).toString(),
        'Config { high0: true, tag0: false, tag1: true }',
      );
      expect(
        const Config(high0: false, tag0: false, tag1: false).toString(),
        'Config { high0: false, tag0: false, tag1: false }',
      );
    });

    test('all eight configs spell distinctly', () {
      final seen = <String>{};
      for (var bits = 0; bits < 8; bits++) {
        final c = Config(
          high0: bits & 1 != 0,
          tag0: bits & 2 != 0,
          tag1: bits & 4 != 0,
        );
        seen.add(c.toString());
      }
      expect(seen.length, 8);
    });

    test('Reply debug is pinned bytewise', () {
      expect(Reply.created(2).toString(), 'Created(2)');
      expect(Reply.created(0).toString(), 'Created(0)');
      expect(Reply.created(255).toString(), 'Created(255)');
      expect(Reply.changed.toString(), 'Changed');
      expect(Reply.unchanged.toString(), 'Unchanged');
      expect(Reply.outOfRange.toString(), 'OutOfRange');
      expect(Reply.invalidTransition.toString(), 'InvalidTransition');
    });

    test('RunTarget debug is pinned bytewise', () {
      expect(RunTarget.noSlot.toString(), 'NoSlot');
      expect(RunTarget.slot(0).toString(), 'Slot(0)');
      expect(RunTarget.slot(255).toString(), 'Slot(255)');
    });
  });

  group('validation', () {
    test('Reply.created rejects outside u8', () {
      expect(() => Reply.created(-1), throwsArgumentError);
      expect(() => Reply.created(256), throwsArgumentError);
      expect(() => Reply.created(1 << 40), throwsArgumentError);
    });

    test('RunTarget.slot rejects outside u8', () {
      expect(() => RunTarget.slot(-1), throwsArgumentError);
      expect(() => RunTarget.slot(256), throwsArgumentError);
      expect(() => RunTarget.slot(-(1 << 40)), throwsArgumentError);
    });

    test('payload factories accept the full u8 band', () {
      for (var i = 0; i < 256; i++) {
        expect(Reply.created(i).toString(), 'Created($i)');
        expect(RunTarget.slot(i).toString(), 'Slot($i)');
      }
    });
  });

  group('equality', () {
    test('Config equality and hash', () {
      const a = Config(high0: true, tag0: false, tag1: true);
      const b = Config(high0: true, tag0: false, tag1: true);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(
        a == const Config(high0: false, tag0: false, tag1: true),
        isFalse,
      );
      expect(
        a == const Config(high0: true, tag0: true, tag1: true),
        isFalse,
      );
      expect(
        a == const Config(high0: true, tag0: false, tag1: false),
        isFalse,
      );
      expect(a == 'config', isFalse);
    });

    test('Reply equality and hash', () {
      expect(Reply.created(5), Reply.created(5));
      expect(Reply.created(5).hashCode, Reply.created(5).hashCode);
      expect(Reply.created(5), isNot(Reply.created(6)));
      expect(Reply.created(0), isNot(Reply.changed));
      expect(Reply.changed, Reply.changed);
      expect(Reply.unchanged, Reply.unchanged);
      expect(Reply.outOfRange, Reply.outOfRange);
      expect(Reply.invalidTransition, Reply.invalidTransition);
      expect(Reply.changed.hashCode, Reply.changed.hashCode);
      expect(Reply.unchanged.hashCode, Reply.unchanged.hashCode);
      expect(Reply.outOfRange.hashCode, Reply.outOfRange.hashCode);
      expect(
          Reply.invalidTransition.hashCode, Reply.invalidTransition.hashCode);
      expect(Reply.changed, isNot(Reply.unchanged));
      expect(Reply.changed, isNot(Reply.outOfRange));
      expect(Reply.changed, isNot(Reply.invalidTransition));
      expect(Reply.unchanged, isNot(Reply.outOfRange));
      expect(Reply.unchanged, isNot(Reply.invalidTransition));
      expect(Reply.outOfRange, isNot(Reply.invalidTransition));
      expect(Reply.changed == RunTarget.noSlot, isFalse);
    });

    test('RunTarget equality and hash', () {
      expect(RunTarget.noSlot, RunTarget.noSlot);
      expect(RunTarget.noSlot.hashCode, RunTarget.noSlot.hashCode);
      expect(RunTarget.slot(4), RunTarget.slot(4));
      expect(RunTarget.slot(4).hashCode, RunTarget.slot(4).hashCode);
      expect(RunTarget.slot(4), isNot(RunTarget.slot(5)));
      expect(RunTarget.noSlot, isNot(RunTarget.slot(0)));
      expect(RunTarget.slot(0), isNot(RunTarget.noSlot));
      expect(RunTarget.noSlot == Reply.unchanged, isFalse);
      expect(RunTarget.slot(1) == 1, isFalse);
    });
  });

  group('sealed exhaustiveness', () {
    test('switches cover every variant', () {
      String renderReply(Reply r) => switch (r) {
            ReplyCreated(:final id) => 'created:$id',
            ReplyChanged() => 'changed',
            ReplyUnchanged() => 'unchanged',
            ReplyOutOfRange() => 'out-of-range',
            ReplyInvalidTransition() => 'invalid',
          };
      String renderTarget(RunTarget t) => switch (t) {
            RunNoSlot() => 'no-slot',
            RunSlot(:final id) => 'slot:$id',
          };
      expect(renderReply(Reply.created(7)), 'created:7');
      expect(renderReply(Reply.changed), 'changed');
      expect(renderReply(Reply.unchanged), 'unchanged');
      expect(renderReply(Reply.outOfRange), 'out-of-range');
      expect(renderReply(Reply.invalidTransition), 'invalid');
      expect(renderTarget(RunTarget.noSlot), 'no-slot');
      expect(renderTarget(RunTarget.slot(2)), 'slot:2');
    });
  });
}
