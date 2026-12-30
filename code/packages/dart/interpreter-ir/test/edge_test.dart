/// Edge cases the reference suite does not pin: clamping and
/// equality corners, operand accessors, float display, instruction
/// display, registry predicates, module error shapes, and
/// deserialiser error paths.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:test/test.dart';

void main() {
  group('source loc corners', () {
    test('negative coordinates clamp to zero', () {
      final loc = SourceLoc(-5, -3);
      expect(loc.line, equals(0));
      expect(loc.column, equals(0));
      expect(loc.isSynthetic(), isTrue);
    });

    test('locs compare and hash', () {
      expect(SourceLoc(1, 2), equals(SourceLoc(1, 2)));
      expect(SourceLoc(1, 2), isNot(equals(SourceLoc(1, 3))));
      expect(SourceLoc(1, 2), isNot(equals(SourceLoc(2, 2))));
      expect(SourceLoc(1, 2).hashCode, equals(SourceLoc(1, 2).hashCode));
    });
  });

  group('operand corners', () {
    test('accessors on every variant', () {
      expect(OpVar('x').asVar(), equals('x'));
      expect(OpInt(1).asVar(), isNull);
      expect(OpStr('s').asStrLit(), equals('s'));
      expect(OpVar('s').asStrLit(), isNull);
      expect(OpStr('ab').asLitBytes(), equals([0x61, 0x62]));
      expect(OpBytes([1, 2]).asLitBytes(), equals([1, 2]));
      expect(OpFloat(1.0).asLitBytes(), isNull);
      expect(OpBool(true).asLitBytes(), isNull);
      expect(OpInt(1).asLitBytes(), isNull);
      expect(OpVar('x').asLitBytes(), isNull);
    });

    test('str operand displays quoted', () {
      expect(OpStr('hi').toString(), equals('"hi"'));
      expect(OpStr('').toString(), equals('""'));
    });

    test('operands compare and hash', () {
      expect(OpVar('x'), equals(OpVar('x')));
      expect(OpVar('x'), isNot(equals(OpVar('y'))));
      expect(OpInt(1), equals(OpInt(1)));
      expect(OpInt(1), isNot(equals(OpInt(2))));
      expect(OpFloat(1.5), equals(OpFloat(1.5)));
      expect(OpBool(true), equals(OpBool(true)));
      expect(OpBool(true), isNot(equals(OpBool(false))));
      expect(OpStr('a'), equals(OpStr('a')));
      expect(OpBytes([1]), equals(OpBytes([1])));
      expect(OpBytes([1]), isNot(equals(OpBytes([1, 2]))));
      expect(OpBytes([1]), isNot(equals(OpBytes([2]))));
      expect(OpVar('x'), isNot(equals(OpStr('x'))));
      expect(OpVar('x').hashCode, equals(OpVar('x').hashCode));
      expect(OpInt(1).hashCode, equals(OpInt(1).hashCode));
      expect(OpFloat(1.5).hashCode, equals(OpFloat(1.5).hashCode));
      expect(OpBool(true).hashCode, equals(OpBool(true).hashCode));
      expect(OpStr('a').hashCode, equals(OpStr('a').hashCode));
      expect(OpBytes([1]).hashCode, equals(OpBytes([1]).hashCode));
    });

    test('float display matches rust', () {
      expect(OpFloat(3.0).toString(), equals('3'));
      expect(OpFloat(-0.0).toString(), equals('-0'));
      expect(OpFloat(3.14).toString(), equals('3.14'));
      expect(OpFloat(double.infinity).toString(), equals('inf'));
      expect(OpFloat(double.negativeInfinity).toString(), equals('-inf'));
      expect(OpFloat(double.nan).toString(), equals('NaN'));
      expect(OpFloat(1e21).toString(), equals('1' + '0' * 21));
      expect(OpFloat(1.5e-7).toString(), equals('0.00000015'));
      expect(OpFloat(-2.5e-7).toString(), equals('-0.00000025'));
      expect(OpFloat(123.456).toString(), equals('123.456'));
    });
  });

  group('instr display', () {
    test('display pins full shape', () {
      final instr = IIRInstr(
        op: 'add',
        dest: 'v0',
        srcs: [OpVar('a'), OpInt(3)],
        typeHint: 'u8',
      );
      expect(instr.toString(), equals('v0 = add(a, 3) : u8'));
      final voidInstr = IIRInstr(
        op: 'ret_void',
        dest: null,
        srcs: [],
        typeHint: 'void',
      );
      expect(voidInstr.toString(), equals('ret_void() : void'));
    });

    test('display pins observation suffix', () {
      final instr = IIRInstr(
        op: 'add',
        dest: 'v0',
        srcs: [OpVar('a'), OpVar('b')],
        typeHint: 'any',
      );
      instr.recordObservation('u8');
      expect(
        instr.toString(),
        equals('v0 = add(a, b) : any [obs=Some("u8")×1]'),
      );
      instr.recordObservation('u16');
      expect(
        instr.toString(),
        equals('v0 = add(a, b) : any [obs=Some("polymorphic")×2]'),
      );
    });

    test('with ic slot chains', () {
      final instr = IIRInstr(op: 'add', dest: 'v', srcs: [], typeHint: 'u8');
      expect(identical(instr.withIcSlot(7), instr), isTrue);
      expect(instr.icSlot, equals(7));
    });

    test('megamorphic transition mirrors fields', () {
      final instr = IIRInstr(op: 'add', dest: 'v', srcs: [], typeHint: 'any');
      for (final t in ['u8', 'u16', 'u32', 'u64', 'bool']) {
        instr.recordObservation(t);
      }
      expect(instr.isPolymorphic(), isTrue);
      expect(instr.observedType, equals('polymorphic'));
      expect(instr.observationCount, equals(5));
      expect(instr.effectiveType(), equals('any'));
    });
  });

  group('registry corners', () {
    test('op support values compare', () {
      expect(const Lowered(), equals(const Lowered()));
      expect(const Lowered().hashCode, equals(0x10ad));
      expect(const Refused('x'), equals(const Refused('x')));
      expect(const Refused('x').hashCode, equals('x'.hashCode));
      expect(const Refused('x'), isNot(equals(const Refused('y'))));
      expect(const Lowered(), isNot(equals(const Refused('x'))));
      expect(const Lowered().isLowered(), isTrue);
      expect(const Refused('x').isLowered(), isFalse);
    });

    test('op spec predicates cover every family', () {
      final add = lookup('add')!;
      expect(add.isPr1b(), isFalse);
      expect(add.isPr4(), isFalse);
      expect(add.isPr6c(), isFalse);
      expect(add.isPr7b(), isFalse);
      expect(add.isPr7f(), isFalse);
      expect(lookup('i64_div_floor')!.isPr1b(), isTrue);
      expect(lookup('i64_add_ovf')!.isPr4(), isTrue);
      expect(lookup('f64_add')!.isPr6c(), isTrue);
      expect(lookup('f64_class')!.isPr7b(), isTrue);
      expect(lookup('dyn_nil')!.isPr7f(), isTrue);
    });

    test('op specs compare and hash', () {
      final a = lookup('add')!;
      expect(a, equals(lookup('add')!));
      expect(a.hashCode, equals(lookup('add')!.hashCode));
      expect(a, isNot(equals(lookup('sub')!)));
      // List-valued fields compare element-wise.
      const base = OpSpec(
        name: 'x',
        kind: OpKind.op,
        family: OpFamily.arithmetic,
        arity: 2,
        dest: true,
        operandTypes: ['num', 'num'],
        mayTrap: [],
        introducedBy: 't',
      );
      const fewerOperands = OpSpec(
        name: 'x',
        kind: OpKind.op,
        family: OpFamily.arithmetic,
        arity: 2,
        dest: true,
        operandTypes: ['num'],
        mayTrap: [],
        introducedBy: 't',
      );
      const otherOperands = OpSpec(
        name: 'x',
        kind: OpKind.op,
        family: OpFamily.arithmetic,
        arity: 2,
        dest: true,
        operandTypes: ['num', 'str'],
        mayTrap: [],
        introducedBy: 't',
      );
      const otherTraps = OpSpec(
        name: 'x',
        kind: OpKind.op,
        family: OpFamily.arithmetic,
        arity: 2,
        dest: true,
        operandTypes: ['num', 'num'],
        mayTrap: ['Trap.DivZero'],
        introducedBy: 't',
      );
      expect(base, isNot(equals(fewerOperands)));
      expect(base, isNot(equals(otherOperands)));
      expect(base, isNot(equals(otherTraps)));
    });

    test('support table check passes when complete', () {
      final table = [for (final s in standardOps) (s.name, const Lowered())];
      expect(() => checkOpSupportTable(table), returnsNormally);
      expect(supportFromTable(table, 'trap'), equals(const Lowered()));
    });

    test('name rule grandfathering is exact', () {
      expect(nameRuleViolation('cmp_eq'), isNull);
      expect(nameRuleViolation('dyn_nil'), isNull);
      // Near-misses are not grandfathered.
      expect(nameRuleViolation('cmp_eq2'), isNotNull);
      expect(nameRuleViolation('dyn_nils'), isNotNull);
      expect(nameRuleViolation('add_x'), isNotNull);
      expect(nameRuleViolation('xadd_'), isNull);
    });
  });

  group('function corners', () {
    test('empty function infers untyped', () {
      final fn = IIRFunction.empty();
      expect(fn.name, equals(''));
      expect(fn.returnType, equals('any'));
      expect(fn.registerCount, equals(8));
      expect(fn.typeStatus, equals(FunctionTypeStatus.Untyped));
      expect(fn.paramNames(), isEmpty);
      expect(fn.paramTypes(), isEmpty);
      expect(fn.labelIndex('x'), isNull);
    });

    test('partially typed display', () {
      final fn = IIRFunction(
        name: 'f',
        params: [('a', 'u8')],
        returnType: 'any',
        instructions: [
          IIRInstr(op: 'ret', dest: null, srcs: [OpVar('a')], typeHint: 'any'),
        ],
      );
      expect(fn.typeStatus, equals(FunctionTypeStatus.PartiallyTyped));
      expect(
        fn.toString(),
        equals('fn f(a: u8) -> any [1 instrs, PartiallyTyped]'),
      );
      expect(fn.paramTypes(), equals(['u8']));
    });

    test('label index skips non var labels', () {
      final fn = IIRFunction(
        name: 'f',
        params: [],
        returnType: 'void',
        instructions: [
          IIRInstr(op: 'label', dest: null, srcs: [OpInt(5)], typeHint: 'void'),
          IIRInstr(op: 'label', dest: null, srcs: [], typeHint: 'void'),
          IIRInstr(
            op: 'label',
            dest: null,
            srcs: [OpVar('ok')],
            typeHint: 'void',
          ),
        ],
      );
      expect(fn.labelIndex('ok'), equals(2));
    });
  });

  group('module corners', () {
    test('error name truncates long names', () {
      expect(errorName('short'), equals('"short"'));
      final long = 'n' * 100;
      final text = errorName(long);
      expect(text.startsWith('"${'n' * 64}'), isTrue);
      expect(text.endsWith('… (100 bytes)'), isTrue);
    });

    test('error name escapes quotes', () {
      expect(errorName('a"b'), equals('"a\\"b"'));
    });

    test('error name escapes controls', () {
      final bs = 'a' + String.fromCharCode(0x5C) + 'b';
      expect(errorName(bs), equals('"a\\\\b"'));
      final cr = 'a' + String.fromCharCode(13) + 'b';
      expect(errorName(cr), equals('"a\\rb"'));
      final tab = 'a' + String.fromCharCode(9) + 'b';
      expect(errorName(tab), equals('"a\\tb"'));
      final nul = 'a' + String.fromCharCode(0) + 'b';
      expect(errorName(nul), equals('"a\\0b"'));
      final ctrl = 'a' + String.fromCharCode(1) + 'b';
      expect(errorName(ctrl), equals('"a\\x01b"'));
      final del = 'a' + String.fromCharCode(0x7F) + 'b';
      expect(errorName(del), equals('"a\\x7fb"'));
      final c1 = 'a' + String.fromCharCode(0x80) + 'b';
      expect(errorName(c1), equals('"a\\u{80}b"'));
    });

    test('error name counts multibyte runes', () {
      final two = 'é' * 100;
      expect(errorName(two).endsWith('(200 bytes)'), isTrue);
      final three = '中' * 100;
      expect(errorName(three).endsWith('(300 bytes)'), isTrue);
      final four = String.fromCharCode(0x1D11E) * 100;
      expect(errorName(four).endsWith('(400 bytes)'), isTrue);
    });

    test('module display pins shape', () {
      final m = IIRModule(name: 'x', language: 'basic');
      expect(
        m.toString(),
        equals(
          'IIRModule("x", language="basic", functions=[], entry=Some("main"))',
        ),
      );
      m.entryPoint = null;
      expect(m.toString(), contains('entry=None'));
    });

    test('module display escapes names', () {
      final m = IIRModule(name: 'a\nb', language: 'x');
      expect(m.toString(), contains('"a\\nb"'));
    });

    test('get function returns null when absent', () {
      final m = IIRModule(name: 'm', language: 'x');
      expect(m.getFunction('nope'), isNull);
      expect(m.functionNames(), isEmpty);
    });

    test('add or replace appends new', () {
      final m = IIRModule(name: 'm', language: 'x');
      final fn = IIRFunction(
        name: 'f',
        params: [],
        returnType: 'void',
        instructions: [],
      );
      m.addOrReplace(fn);
      m.addOrReplace(fn);
      expect(m.functionNames(), equals(['f']));
    });
  });

  group('deserialise errors', () {
    test('unknown type status byte errors', () {
      final m = IIRModule(name: 'm', language: 'x');
      m.entryPoint = null;
      m.addOrReplace(
        IIRFunction(
          name: 'f',
          params: [],
          returnType: 'void',
          instructions: [
            IIRInstr(op: 'ret_void', dest: null, srcs: [], typeHint: 'void'),
          ],
        ),
      );
      final bytes = serialise(m);
      // Find the type_status byte: it follows name/return/params/counts.
      // Patch every byte position that could hold it is overkill;
      // instead patch the known offset by scanning for the pattern.
      // Simpler: corrupt each candidate u8 slot is unnecessary —
      // locate via a fresh serialisation with a marker status.
      final patched = List<int>.of(bytes);
      // type_status is the single byte right before the first instr's op.
      // The first instr op is "ret_void" (len 8). Find its length prefix.
      var found = false;
      for (var i = 0; i + 8 < patched.length; i++) {
        if (patched[i] == 8 &&
            patched[i + 1] == 0 &&
            patched[i + 2] == 0 &&
            patched[i + 3] == 0 &&
            patched[i + 4] == 0x72) {
          // bytes[i-1] is the type_status byte.
          patched[i - 1] = 9;
          found = true;
          break;
        }
      }
      expect(found, isTrue);
      try {
        deserialise(patched);
        fail('expected an error');
      } on DeserialiseError catch (e) {
        expect(e.message.contains('type_status'), isTrue);
      }
    });

    test('exports tag error', () {
      final m = IIRModule(name: 'm', language: 'x');
      m.entryPoint = null;
      final bytes = serialise(m);
      // version is 1.1: exports tag sits right after the (empty) functions.
      final patched = List<int>.of(bytes);
      // layout: magic(4) ver(2) fncount(4) name str language str entry str, then tag.
      // name 'm' = 4+1, language 'x' = 4+1, entry '' = 4 → tag at 4+2+4+5+5+4 = 24.
      expect(patched[24], equals(0x10));
      patched[24] = 0x19;
      try {
        deserialise(patched);
        fail('expected an error');
      } on DeserialiseError catch (e) {
        expect(e.message.contains('exports tag'), isTrue);
      }
    });

    test('imports tag error', () {
      final m = IIRModule(name: 'm', language: 'x');
      m.entryPoint = null;
      final bytes = serialise(m);
      // imports tag follows exports tag + count = offset 24 + 1 + 4 = 29.
      expect(bytes[29], equals(0x11));
      final patched = List<int>.of(bytes);
      patched[29] = 0x19;
      try {
        deserialise(patched);
        fail('expected an error');
      } on DeserialiseError catch (e) {
        expect(e.message.contains('imports tag'), isTrue);
      }
    });

    test('invalid utf8 reports rust compatible text', () {
      final m = IIRModule(name: 'm', language: 'x');
      m.entryPoint = null;
      final bytes = serialise(m);
      // Corrupt the module name bytes ('m' at offset 14) to 0xFF.
      final patched = List<int>.of(bytes);
      expect(patched[14], equals(0x6D));
      patched[14] = 0xFF;
      try {
        deserialise(patched);
        fail('expected an error');
      } on DeserialiseError catch (e) {
        expect(
          e.message,
          equals(
            'invalid UTF-8: invalid utf-8 sequence of 1 bytes from index 0',
          ),
        );
      }
    });

    test('truncated utf8 reports incomplete text', () {
      // A name whose bytes end mid-sequence: craft via a 2-byte str
      // field holding [0xC3] + ... hmm — build the module bytes for
      // name length 2 with bytes [0xC3, ...]: simplest is patching a
      // 1-char name's length to 2 won't work (reads into next field).
      // Instead: name 'ab' (2 bytes), patch to [0xC3] alone by
      // shortening is complex — patch bytes directly.
      final m = IIRModule(name: 'ab', language: 'x');
      m.entryPoint = null;
      final bytes = serialise(m);
      // name field: len=2 at some offset; bytes 'a'(0x61) 'b'(0x62).
      // Replace with [0xE2, 0x82] (truncated 3-byte sequence).
      final patched = List<int>.of(bytes);
      // name str starts at offset 10 (magic 4 + ver 2 + count 4): len(4) then bytes.
      expect(patched.sublist(14, 16), equals([0x61, 0x62]));
      patched[14] = 0xE2;
      patched[15] = 0x82;
      try {
        deserialise(patched);
        fail('expected an error');
      } on DeserialiseError catch (e) {
        expect(
          e.message,
          equals('invalid UTF-8: incomplete utf-8 byte sequence from index 0'),
        );
      }
    });

    test('bad continuation reports valid prefix length', () {
      final m = IIRModule(name: 'abc', language: 'x');
      m.entryPoint = null;
      final bytes = serialise(m);
      final patched = List<int>.of(bytes);
      // [0xE2, 0x82, 0x41]: valid 2-byte prefix then 'A'.
      patched[14] = 0xE2;
      patched[15] = 0x82;
      patched[16] = 0x41;
      try {
        deserialise(patched);
        fail('expected an error');
      } on DeserialiseError catch (e) {
        expect(
          e.message,
          equals(
            'invalid UTF-8: invalid utf-8 sequence of 2 bytes from index 0',
          ),
        );
      }
    });

    test('deserialise error values', () {
      const a = DeserialiseError('x');
      expect(a, equals(const DeserialiseError('x')));
      expect(a.hashCode, equals('x'.hashCode));
      expect(a, isNot(equals(const DeserialiseError('y'))));
      expect(a.toString(), equals('IIR deserialise error: x'));
    });

    test('out of u32 range values fail closed', () {
      IIRModule base() {
        final m = IIRModule(name: 'm', language: 'x');
        m.entryPoint = null;
        m.addOrReplace(
          IIRFunction(
            name: 'f',
            params: [],
            returnType: 'void',
            instructions: [
              IIRInstr(op: 'ret_void', dest: null, srcs: [], typeHint: 'void'),
            ],
          ),
        );
        return m;
      }

      final huge = base();
      huge.getFunction('f')!.registerCount = 0x100000000;
      expect(
        () => serialise(huge),
        throwsA(
          isA<StateError>().having(
            (e) => e.message,
            'message',
            contains('register_count exceeds u32::MAX'),
          ),
        ),
      );

      final neg = base();
      neg.getFunction('f')!.registerCount = -1;
      expect(
        () => serialise(neg),
        throwsA(
          isA<StateError>().having(
            (e) => e.message,
            'message',
            contains('register_count is negative'),
          ),
        ),
      );

      final bigMax = base();
      bigMax.strMaxBytes = 0x100000000;
      expect(
        () => serialise(bigMax),
        throwsA(
          isA<StateError>().having(
            (e) => e.message,
            'message',
            contains('str_max_bytes out of u32 range'),
          ),
        ),
      );

      final negMax = base();
      negMax.strMaxBytes = -1;
      expect(
        () => serialise(negMax),
        throwsA(
          isA<StateError>().having(
            (e) => e.message,
            'message',
            contains('str_max_bytes out of u32 range'),
          ),
        ),
      );
    });

    test('register count caps at 64k', () {
      final m = IIRModule(name: 'm', language: 'x');
      m.entryPoint = null;
      final fn = IIRFunction(
        name: 'f',
        params: [],
        returnType: 'void',
        instructions: [
          IIRInstr(op: 'ret_void', dest: null, srcs: [], typeHint: 'void'),
        ],
        registerCount: 100000,
      );
      m.addOrReplace(fn);
      final back = deserialise(serialise(m));
      expect(back.getFunction('f')!.registerCount, equals(65536));
    });

    test('has dest nonzero means present', () {
      final m = IIRModule(name: 'm', language: 'x');
      m.entryPoint = null;
      m.addOrReplace(
        IIRFunction(
          name: 'f',
          params: [],
          returnType: 'void',
          instructions: [
            IIRInstr(op: 'ret_void', dest: null, srcs: [], typeHint: 'void'),
          ],
        ),
      );
      final bytes = serialise(m);
      // Layout per instr: op str, has_dest u8, [dest str], typeHint
      // str, srcs. Find the end of "ret_void"; the next byte is
      // has_dest. Patch 0 → 7 and splice in a dest str so the
      // stream still parses.
      var idx = -1;
      for (var i = 0; i + 8 <= bytes.length; i++) {
        if (bytes[i] == 0x72 &&
            bytes[i + 1] == 0x65 &&
            bytes[i + 2] == 0x74 &&
            bytes[i + 3] == 0x5F) {
          idx = i + 8;
          break;
        }
      }
      expect(idx, greaterThan(0));
      expect(bytes[idx], equals(0));
      final patched = List<int>.of(bytes);
      patched[idx] = 7;
      // Insert len(4)="dest" right after has_dest.
      patched.insertAll(idx + 1, [4, 0, 0, 0, 0x64, 0x65, 0x73, 0x74]);
      final back = deserialise(patched);
      expect(back.getFunction('f')!.instructions[0].dest, equals('dest'));
    });
  });

  group('coverage corners', () {
    test('array type helpers', () {
      expect(isArrayType('array<u8>'), isTrue);
      expect(isArrayType('array<ref<any>>'), isTrue);
      expect(isArrayType('u8'), isFalse);
      expect(isArrayType('array'), isFalse);
      expect(arrayElemType('array<u8>'), equals('u8'));
      expect(arrayElemType('array<ref<any>>'), equals('ref<any>'));
      expect(arrayElemType('u8'), isNull);
      expect(makeArrayType('u8'), equals('array<u8>'));
    });

    test('value producing and side effect corners', () {
      expect(isValueProducing('cmp_eq'), isTrue);
      expect(isValueProducing('and'), isTrue);
      expect(hasSideEffects('label'), isTrue);
      expect(hasSideEffects('ret'), isTrue);
      expect(hasSideEffects('ret_void'), isTrue);
    });

    test('builtin registry entry resolves', () {
      final call = IIRInstr(
        op: 'call_builtin',
        dest: null,
        srcs: [OpVar('print_i64'), OpVar('x')],
        typeHint: 'void',
      );
      expect(registryEntry(call)!.name, equals('print_i64'));
      expect(registryName(call), equals('print_i64'));
      final direct = IIRInstr(
        op: 'str_len',
        dest: 'v',
        srcs: [OpVar('s')],
        typeHint: 'u64',
      );
      expect(registryEntry(direct)!.name, equals('str_len'));
      expect(registryName(direct), equals('str_len'));
    });

    test('trailing underscore name rule', () {
      final v = nameRuleViolation('add_');
      expect(v, isNotNull);
      expect(v, contains('i64_add'));
    });

    test('support table reports missing ops', () {
      try {
        checkOpSupportTable([]);
        fail('expected a FormatException');
      } on FormatException catch (e) {
        expect(e.message, contains('undeclared standard op "add"'));
      }
    });

    test('export and import equality corners', () {
      expect(IIRExport('a'), equals(IIRExport('a')));
      expect(IIRExport('a').hashCode, equals(IIRExport('a').hashCode));
      expect(IIRExport('a'), isNot(equals(IIRExport('b'))));
      IIRExport('a').toString();
      expect(
        IIRImport('m', 'f', 'void').withParams(['a']),
        isNot(equals(IIRImport('m', 'f', 'void').withParams(['a', 'b']))),
      );
      expect(
        IIRImport('m', 'f', 'void').withParams(['a']),
        isNot(equals(IIRImport('m', 'f', 'void').withParams(['b']))),
      );
      expect(
        IIRImport('m', 'f', 'void').hashCode,
        equals(IIRImport('m', 'f', 'void').hashCode),
      );
    });

    test('function infers and displays all tiers', () {
      final full = IIRFunction(
        name: 'f',
        params: [('a', 'u8')],
        returnType: 'u8',
        instructions: [
          IIRInstr(op: 'ret', dest: null, srcs: [OpVar('a')], typeHint: 'u8'),
        ],
      );
      expect(full.inferTypeStatus(), equals(FunctionTypeStatus.FullyTyped));
      expect(
        full.toString(),
        equals('fn f(a: u8) -> u8 [1 instrs, FullyTyped]'),
      );
      final un = IIRFunction(
        name: 'g',
        params: [],
        returnType: 'any',
        instructions: [],
      );
      expect(un.inferTypeStatus(), equals(FunctionTypeStatus.Untyped));
      expect(un.toString(), equals('fn g() -> any [0 instrs, Untyped]'));
    });

    test('module display lists functions', () {
      final m = IIRModule(name: 'm', language: 'x');
      m.addOrReplace(
        IIRFunction(
          name: 'f',
          params: [],
          returnType: 'void',
          instructions: [],
        ),
      );
      expect(
        m.toString(),
        equals(
          'IIRModule("m", language="x", functions=["f"], entry=Some("main"))',
        ),
      );
    });

    test('slot megamorphic predicate', () {
      final slot = SlotState();
      expect(slot.isMegamorphic(), isFalse);
      for (final t in ['a', 'b', 'c', 'd', 'e']) {
        slot.record(t);
      }
      expect(slot.isMegamorphic(), isTrue);
    });

    test('surrogate utf8 error reports length one', () {
      final m = IIRModule(name: 'zzz', language: 'x');
      m.entryPoint = null;
      final bytes = serialise(m);
      // Patch the 3-byte name field to ED A0 80 (U+D800 surrogate).
      final patched = List<int>.of(bytes);
      patched[14] = 0xED;
      patched[15] = 0xA0;
      patched[16] = 0x80;
      try {
        deserialise(patched);
        fail('expected an error');
      } on DeserialiseError catch (e) {
        expect(
          e.message,
          equals(
            'invalid UTF-8: invalid utf-8 sequence of 1 bytes from index 0',
          ),
        );
      }
    });

    test('out of range rune utf8 error reports length one', () {
      final m = IIRModule(name: 'zzzz', language: 'x');
      m.entryPoint = null;
      final bytes = serialise(m);
      // Patch the 4-byte name field to F4 90 80 80 (U+110000).
      final patched = List<int>.of(bytes);
      patched[14] = 0xF4;
      patched[15] = 0x90;
      patched[16] = 0x80;
      patched[17] = 0x80;
      try {
        deserialise(patched);
        fail('expected an error');
      } on DeserialiseError catch (e) {
        expect(
          e.message,
          equals(
            'invalid UTF-8: invalid utf-8 sequence of 1 bytes from index 0',
          ),
        );
      }
    });
  });
}
