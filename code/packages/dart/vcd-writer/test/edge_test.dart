/// Edge-case, contract, and boundary tests for `vcd_writer`.
library;

import 'package:coding_adventures_vcd_writer/vcd_writer.dart';
import 'package:test/test.dart';

void main() {
  group('preamble', () {
    test('byte-exact preamble', () {
      final vcd = VcdWriter('1ps');
      vcd.endDefinitions();
      expect(
        vcd.finish(),
        '\$date 2026-06-13 00:00:00 UTC \$end\n'
        '\$version Silicon-Stack VCD Writer 0.1.0 \$end\n'
        '\$timescale 1ps \$end\n'
        '\$enddefinitions \$end\n',
      );
    });
  });

  group('scopes', () {
    test('kinds render literally', () {
      final vcd = VcdWriter('1ps');
      vcd.openScopeKind('a', 'begin');
      vcd.openScopeKind('b', 'fork');
      vcd.openScopeKind('c', 'function');
      vcd.openScopeKind('d', 'task');
      vcd.openScopeKind('e', 'anything at all');
      vcd.endDefinitions();
      final text = vcd.finish();
      expect(text.contains('\$scope begin a \$end'), isTrue);
      expect(text.contains('\$scope fork b \$end'), isTrue);
      expect(text.contains('\$scope function c \$end'), isTrue);
      expect(text.contains('\$scope task d \$end'), isTrue);
      expect(text.contains('\$scope anything at all e \$end'), isTrue);
      expect('\$upscope \$end'.allMatches(text).length, 5);
    });

    test('endDefinitions auto-closes open scopes', () {
      final vcd = VcdWriter('1ps');
      vcd.openScope('a');
      vcd.openScope('b');
      vcd.endDefinitions();
      final text = vcd.finish();
      expect('\$upscope \$end'.allMatches(text).length, 2);
      expect(
        text.indexOf('\$upscope \$end'),
        lessThan(text.indexOf('\$enddefinitions \$end')),
      );
    });

    test('closeScope past zero still emits and stays at zero', () {
      final vcd = VcdWriter('1ps');
      vcd.closeScope();
      vcd.closeScope();
      vcd.endDefinitions();
      expect('\$upscope \$end'.allMatches(vcd.finish()).length, 2);
    });
  });

  group('endDefinitions', () {
    test('double emission', () {
      final vcd = VcdWriter('1ps');
      vcd.endDefinitions();
      vcd.endDefinitions();
      expect('\$enddefinitions \$end'.allMatches(vcd.finish()).length, 2);
    });
  });

  group('timestamps', () {
    test('duplicate time emits once', () {
      final vcd = VcdWriter('1ps');
      vcd.declare('x', 1, 'wire');
      vcd.endDefinitions();
      vcd.time(7);
      vcd.time(7);
      expect('#7'.allMatches(vcd.finish()).length, 1);
    });

    test('time auto ends definitions', () {
      final vcd = VcdWriter('1ps');
      vcd.declare('x', 1, 'wire');
      vcd.time(0);
      final text = vcd.finish();
      expect(text.contains('\$enddefinitions \$end'), isTrue);
      expect(text.contains('#0'), isTrue);
    });

    test('monotonicity is documentary only', () {
      final vcd = VcdWriter('1ps');
      vcd.declare('x', 1, 'wire');
      vcd.endDefinitions();
      vcd.time(10);
      vcd.time(5);
      final text = vcd.finish();
      expect(text.contains('#10'), isTrue);
      expect(text.contains('#5'), isTrue);
    });

    test('negative time rejected', () {
      final vcd = VcdWriter('1ps');
      vcd.endDefinitions();
      expect(() => vcd.time(-1), throwsArgumentError);
    });

    test('time beyond i64::MAX rejected', () {
      final vcd = VcdWriter('1ps');
      vcd.endDefinitions();
      expect(() => vcd.time(9223372036854775807 + 1), throwsArgumentError);
    });

    test('time i64::MAX accepted and pinned', () {
      final vcd = VcdWriter('1ps');
      vcd.declare('x', 1, 'wire');
      vcd.endDefinitions();
      vcd.time(9223372036854775807);
      expect(vcd.finish().contains('#9223372036854775807'), isTrue);
    });
  });

  group('dumpvars', () {
    test('dumpInitial defaults missing ids to 0 and stamps time 0', () {
      final vcd = VcdWriter('1ps');
      final covered = vcd.declare('c', 1, 'wire');
      final missing = vcd.declare('m', 4, 'wire');
      vcd.endDefinitions();
      vcd.dumpInitial({covered: 1});
      final text = vcd.finish();
      expect(text.contains('\$dumpvars'), isTrue);
      expect(text.contains('#0'), isTrue);
      expect(text.contains('1$covered'), isTrue);
      expect(text.contains('b0 $missing'), isTrue);
    });

    test('dumpInitial arms the no-duplicate filter', () {
      final vcd = VcdWriter('1ps');
      final id = vcd.declare('x', 1, 'wire');
      vcd.endDefinitions();
      vcd.dumpInitial({id: 1});
      vcd.time(3);
      vcd.valueChange(id, 1); // already 1 from dump — suppressed
      final text = vcd.finish();
      expect('1$id'.allMatches(text).length, 1);
    });

    test('dumpInitial without explicit time still stamps #0', () {
      final vcd = VcdWriter('1ps');
      vcd.declare('x', 1, 'wire');
      vcd.endDefinitions();
      vcd.dumpInitial(const {});
      expect(vcd.finish().contains('#0'), isTrue);
    });
  });

  group('values', () {
    test('unknown id emits nothing and stays unknown', () {
      final vcd = VcdWriter('1ps');
      vcd.declare('x', 1, 'wire');
      vcd.endDefinitions();
      vcd.time(0);
      final before = vcd.text().length;
      vcd.valueChange('??', 1);
      vcd.valueChange('??', 0);
      expect(vcd.text().length, before);
    });

    test('real values render with r prefix', () {
      final vcd = VcdWriter('1ps');
      final id = vcd.declare('v', 1, 'real');
      vcd.endDefinitions();
      vcd.time(0);
      vcd.valueChange(id, -5);
      vcd.valueChange(id, 17);
      final text = vcd.finish();
      expect(text.contains('r-5 $id'), isTrue);
      expect(text.contains('r17 $id'), isTrue);
    });

    test('valueChangeAt dedups the shared time stamp', () {
      final vcd = VcdWriter('1ps');
      final a = vcd.declare('a', 1, 'wire');
      final b = vcd.declare('b', 1, 'wire');
      vcd.endDefinitions();
      vcd.valueChangeAt(9, a, 0);
      vcd.valueChangeAt(9, b, 1);
      expect('#9'.allMatches(vcd.finish()).length, 1);
    });

    test('finish is repeatable', () {
      final vcd = VcdWriter('1ps');
      vcd.endDefinitions();
      expect(vcd.finish(), vcd.finish());
    });
  });

  group('declare validation', () {
    test('negative width rejected', () {
      final vcd = VcdWriter('1ps');
      expect(() => vcd.declare('x', -1, 'wire'), throwsArgumentError);
    });

    test('width beyond u32::MAX rejected', () {
      final vcd = VcdWriter('1ps');
      expect(() => vcd.declare('x', 0x100000000, 'wire'), throwsArgumentError);
    });

    test('width u32::MAX accepted', () {
      final vcd = VcdWriter('1ps');
      final id = vcd.declare('x', 0xffffffff, 'wire');
      vcd.endDefinitions();
      vcd.time(0);
      vcd.valueChange(id, -1);
      final text = vcd.finish();
      // 0xffffffff % 64 == 63: mask is i64::MAX, so -1 keeps 63 ones.
      expect(text.contains('b${'1' * 63} $id'), isTrue);
    });
  });

  group('int widths', () {
    test('width 0 declares and formats as b0', () {
      final vcd = VcdWriter('1ps');
      final id = vcd.declare('z', 0, 'wire');
      vcd.endDefinitions();
      vcd.time(0);
      vcd.valueChange(id, 99);
      final text = vcd.finish();
      expect(text.contains('\$var wire 0 $id z \$end'), isTrue);
      expect(text.contains('b0 $id'), isTrue);
    });

    test('scalar masks to one bit', () {
      final vcd = VcdWriter('1ps');
      final id = vcd.declare('s', 1, 'wire');
      vcd.endDefinitions();
      vcd.time(0);
      vcd.valueChange(id, 2);
      vcd.valueChange(id, 3);
      vcd.valueChange(id, -1);
      final text = vcd.finish();
      expect(text.contains('0$id'), isTrue);
      expect('1$id'.allMatches(text).length, 2);
    });

    test('width 32 full range', () {
      final vcd = VcdWriter('1ps');
      final id = vcd.declare('w', 32, 'wire');
      vcd.endDefinitions();
      vcd.time(0);
      vcd.valueChange(id, 0xffffffff);
      expect(vcd.finish().contains('b${'1' * 32} $id'), isTrue);
    });

    test('width 64 masks everything (release semantics)', () {
      final vcd = VcdWriter('1ps');
      final id = vcd.declare('w', 64, 'wire');
      vcd.endDefinitions();
      vcd.time(0);
      vcd.valueChange(id, 0x7fffffffffffffff);
      expect(vcd.finish().contains('b0 $id'), isTrue);
    });

    test('width 65 masks to one bit', () {
      final vcd = VcdWriter('1ps');
      final id = vcd.declare('w', 65, 'wire');
      vcd.endDefinitions();
      vcd.time(0);
      vcd.valueChange(id, 3);
      expect(vcd.finish().contains('b1 $id'), isTrue);
    });

    test('width 128 masks everything', () {
      final vcd = VcdWriter('1ps');
      final id = vcd.declare('w', 128, 'wire');
      vcd.endDefinitions();
      vcd.time(0);
      vcd.valueChange(id, -5);
      expect(vcd.finish().contains('b0 $id'), isTrue);
    });
  });

  group('id allocation', () {
    test('first 95 ids', () {
      final vcd = VcdWriter('1ps');
      final ids = [for (var i = 0; i < 95; i++) vcd.declare('s$i', 1, 'wire')];
      expect(ids[0], '!');
      expect(ids[1], '"');
      expect(ids[92], '}');
      expect(ids[93], '~');
      expect(ids[94], '!!');
      expect(ids.toSet().length, 95);
    });
  });

  group('debug spellings', () {
    test('VarDef debug is pinned bytewise', () {
      expect(
        const VarDef(name: 'clk', width: 1, varId: '!', kind: 'wire')
            .toString(),
        'VarDef { name: "clk", width: 1, var_id: "!", kind: "wire" }',
      );
      expect(
        const VarDef(name: '', width: 0, varId: '', kind: '').toString(),
        'VarDef { name: "", width: 0, var_id: "", kind: "" }',
      );
    });

    test('VarDef debug escapes are pinned bytewise', () {
      expect(
        const VarDef(
          name: 'a"b\\c',
          width: 2,
          varId: '!',
          kind: 'w',
        ).toString(),
        'VarDef { name: "a\\"b\\\\c", width: 2, var_id: "!", kind: "w" }',
      );
      expect(
        // \u{a0} is NOT printable to Rust: it escapes.
        const VarDef(
          name: 'l\x01\x7f\u{a0}',
          width: 3,
          varId: '!',
          kind: 'w',
        ).toString(),
        'VarDef { name: "l\\u{1}\\u{7f}\\u{a0}", width: 3, '
        'var_id: "!", kind: "w" }',
      );
      expect(
        const VarDef(
          name: 't\n\r\t\x00\x07\x08\x0b\x0c',
          width: 4,
          varId: '!',
          kind: 'w',
        ).toString(),
        'VarDef { name: "t\\n\\r\\t\\0\\u{7}\\u{8}\\u{b}\\u{c}", '
        'width: 4, var_id: "!", kind: "w" }',
      );
      expect(
        // U+0080 and U+2028 escape; snowman and astral print raw.
        const VarDef(
          name: 'mix\u{80}\u{2028}☃𐍈',
          width: 5,
          varId: '!',
          kind: 'w',
        ).toString(),
        'VarDef { name: "mix\\u{80}\\u{2028}☃𐍈", width: 5, '
        'var_id: "!", kind: "w" }',
      );
      expect(
        const VarDef(
          name: '\u{ad}\u{200b}\u{feff}\u{e0001}\u{fdd0}\u{fffe}\u{10fffe}',
          width: 6,
          varId: '!',
          kind: 'w"i',
        ).toString(),
        'VarDef { name: "\\u{ad}\\u{200b}\\u{feff}\\u{e0001}\\u{fdd0}'
        '\\u{fffe}\\u{10fffe}", width: 6, var_id: "!", kind: "w\\"i" }',
      );
    });

    test('VcdWriter has no debug mirror by design', () {
      final vcd = VcdWriter('1ns');
      expect(vcd.toString(), startsWith('Instance of'));
    });

    test('SignalEvent has no debug mirror by design', () {
      const ev = SignalEvent(time: 0, signal: 's', newValue: 0);
      expect(ev.toString(), startsWith('Instance of'));
    });
  });

  group('value equality', () {
    test('VarDef equality and hash', () {
      const a = VarDef(name: 'n', width: 1, varId: '!', kind: 'w');
      const b = VarDef(name: 'n', width: 1, varId: '!', kind: 'w');
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(
        a == const VarDef(name: 'm', width: 1, varId: '!', kind: 'w'),
        isFalse,
      );
      expect(
        a == const VarDef(name: 'n', width: 2, varId: '!', kind: 'w'),
        isFalse,
      );
      expect(
        a == const VarDef(name: 'n', width: 1, varId: '"', kind: 'w'),
        isFalse,
      );
      expect(
        a == const VarDef(name: 'n', width: 1, varId: '!', kind: 'x'),
        isFalse,
      );
      expect(a == 'nope', isFalse);
    });

    test('SignalEvent equality and hash', () {
      const a = SignalEvent(time: 1, signal: 's', newValue: 2);
      const b = SignalEvent(time: 1, signal: 's', newValue: 2);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(
          a == const SignalEvent(time: 9, signal: 's', newValue: 2), isFalse);
      expect(
          a == const SignalEvent(time: 1, signal: 't', newValue: 2), isFalse);
      expect(
          a == const SignalEvent(time: 1, signal: 's', newValue: 3), isFalse);
      expect(a == 42, isFalse);
    });
  });

  group('attach', () {
    test('routes each known signal', () {
      final router = attach({'a': '!', 'b': '"'});
      expect(
        router(const SignalEvent(time: 1, signal: 'b', newValue: 7)),
        (1, '"', 7),
      );
      expect(
        router(const SignalEvent(time: 2, signal: 'a', newValue: 8)),
        (2, '!', 8),
      );
    });

    test('snapshot survives later caller mutation', () {
      final map = {'a': '!'};
      final router = attach(map);
      map['a'] = '?';
      map['b'] = '"';
      expect(
        router(const SignalEvent(time: 1, signal: 'a', newValue: 0)),
        (1, '!', 0),
      );
      expect(
          router(const SignalEvent(time: 1, signal: 'b', newValue: 0)), isNull);
    });
  });
}
