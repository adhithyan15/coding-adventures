/// Edge tests: uncovered arms, exact error texts, and corners.
library;

import 'package:coding_adventures_wolfram_vm/wolfram_vm.dart';
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:test/test.dart';

IIRModule module(List<IIRInstr> instrs) {
  final main = IIRFunction(
      name: 'main', params: [], returnType: 'any', instructions: instrs);
  final m = IIRModule(name: 'test', language: 'wolfram');
  m.functions.add(main);
  m.entryPoint = 'main';
  return m;
}

IIRInstr konst(String dest, Operand op, String ty) =>
    IIRInstr(op: 'const', dest: dest, srcs: [op], typeHint: ty);

IIRInstr ret(String reg) =>
    IIRInstr(op: 'ret', srcs: [OpVar(reg)], typeHint: 'any');

IIRInstr builtinInstr(String dest, String name, List<String> args) {
  final srcs = <Operand>[OpVar(name)];
  srcs.addAll(args.map(OpVar.new));
  return IIRInstr(op: 'call_builtin', dest: dest, srcs: srcs, typeHint: 'any');
}

void main() {
  group('vm edges', () {
    test('mul, car, and cdr run through the vm', () {
      final m = module([
        konst('a', const OpInt(6), 'i64'),
        konst('b', const OpInt(7), 'i64'),
        builtinInstr('r', '*', ['a', 'b']),
        ret('r'),
      ]);
      expect(run(m).asInt(), equals(42));

      final p = module([
        konst('h', const OpInt(1), 'i64'),
        konst('t', const OpInt(2), 'i64'),
        builtinInstr('c', 'cons', ['h', 't']),
        builtinInstr('h2', 'car', ['c']),
        builtinInstr('t2', 'cdr', ['c']),
        builtinInstr('r', '+', ['h2', 't2']),
        ret('r'),
      ]);
      expect(run(p).asInt(), equals(3));
    });

    test('div truncates toward zero', () {
      // Documents the known v0 gap (wolfram-iir-vm.md):
      // dynval-runtime's `/` is C-style truncating integer division,
      // not Wolfram's exact rational. `wolfram-iir-compiler` only
      // ever emits `/` when it has verified the division is exact,
      // so this truncation is never reachable through the compiler
      // — this test pins the VM's own raw behaviour for a
      // hand-built module.
      final m = module([
        konst('a', const OpInt(7), 'i64'),
        konst('b', const OpInt(2), 'i64'),
        builtinInstr('r', '/', ['a', 'b']),
        ret('r'),
      ]);
      expect(run(m).asInt(), equals(3));
    });

    test('ret reads int immediates, checked', () {
      final m = module([
        IIRInstr(op: 'ret', srcs: [const OpInt(7)], typeHint: 'any')
      ]);
      expect(run(m).asInt(), equals(7));
      final bad = module([
        IIRInstr(
            op: 'ret',
            srcs: [const OpInt(9223372036854775807)],
            typeHint: 'any')
      ]);
      expect(() => run(bad), throwsA(isA<IntegerOutOfRange>()));
    });

    test('const rejects non-int, non-symbol operands', () {
      void malformed(Operand op, String message) {
        final m = module([konst('v0', op, 'any'), ret('v0')]);
        expect(
            () => run(m),
            throwsA(predicate((e) =>
                e is Malformed &&
                e.message == message &&
                '$e' == 'malformed instruction: $message')));
      }

      malformed(
          const OpBool(true),
          'Wolfram v0 has no boolean literals; '
          'unexpected Bool operand in `const`');
      malformed(
          const OpFloat(1.5),
          'Wolfram v0 has no floats (wolfram-iir-vm.md); '
          'unexpected Float operand in `const`');
      malformed(OpBytes([1, 2]), 'unexpected raw-byte literal operand');
      malformed(
          const OpStr('s'),
          'Wolfram v0 has no string literals; '
          'unexpected Str operand in `const`');
    });

    test('int zero without the nil hint is the integer zero', () {
      final m = module([konst('v0', const OpInt(0), 'i64'), ret('v0')]);
      final v = run(m);
      expect(v.isNil(), isFalse);
      expect(v.asInt(), equals(0));
    });

    test('missing dest names the opcode', () {
      final c = module([
        IIRInstr(op: 'const', srcs: [const OpInt(1)], typeHint: 'i64')
      ]);
      expect(
          () => run(c),
          throwsA(predicate((e) =>
              e is Malformed &&
              e.message == '`const` requires a dest register')));
      final b = module([
        konst('x', const OpInt(1), 'i64'),
        IIRInstr(
            op: 'call_builtin',
            srcs: [const OpVar('+'), const OpVar('x')],
            typeHint: 'any'),
      ]);
      expect(
          () => run(b),
          throwsA(predicate((e) =>
              e is Malformed &&
              e.message == '`call_builtin` requires a dest register')));
    });

    test('call_builtin requires a var name first', () {
      for (final srcs in [
        <Operand>[],
        [const OpInt(0)],
      ]) {
        final m = module([
          IIRInstr(op: 'call_builtin', dest: 'r', srcs: srcs, typeHint: 'any'),
        ]);
        expect(
            () => run(m),
            throwsA(predicate((e) =>
                e is Malformed &&
                e.message ==
                    '`call_builtin` requires srcs[0] to be the '
                        'builtin name (a Var)')));
      }
    });

    test('value position rejects non-int, non-var operands', () {
      void malformed(Operand op, String message) {
        final m = module([
          konst('x', const OpInt(1), 'i64'),
          IIRInstr(
              op: 'call_builtin',
              dest: 'r',
              srcs: [const OpVar('+'), const OpVar('x'), op],
              typeHint: 'any'),
          ret('r'),
        ]);
        expect(() => run(m),
            throwsA(predicate((e) => e is Malformed && e.message == message)));
      }

      malformed(const OpBool(false), 'unexpected Bool operand');
      malformed(const OpFloat(0.0), 'unexpected Float operand');
      malformed(OpBytes([9]), 'unexpected raw-byte literal operand');
      malformed(const OpStr('s'), 'unexpected Str operand');
    });

    test('empty const and ret are malformed', () {
      final c =
          module([IIRInstr(op: 'const', dest: 'v', srcs: [], typeHint: 'i64')]);
      expect(
          () => run(c),
          throwsA(predicate((e) =>
              e is Malformed &&
              e.message == '`const` requires a source operand')));
      final r = module([IIRInstr(op: 'ret', srcs: [], typeHint: 'any')]);
      expect(
          () => run(r),
          throwsA(predicate((e) =>
              e is Malformed &&
              e.message == '`ret` requires a source operand')));
    });

    test('negative out-of-range literals are rejected', () {
      final m = module([konst('v0', OpInt(-(1 << 60) - 1), 'i64'), ret('v0')]);
      expect(() => run(m), throwsA(isA<IntegerOutOfRange>()));
      final ok = module([konst('v0', OpInt(-(1 << 60)), 'i64'), ret('v0')]);
      expect(run(ok).asInt(), equals(-(1 << 60)));
    });

    test('empty function falls off the end', () {
      final m = module([]);
      expect(() => run(m), throwsA(isA<FellOffEnd>()));
    });

    test('budget boundary is exact', () {
      final m = module([konst('v0', const OpInt(1), 'i64'), ret('v0')]);
      // Two instructions succeed on a budget of exactly two.
      expect(runWithBudget(m, 2).asInt(), equals(1));
      // Zero budget fails before the first instruction.
      expect(
          () => runWithBudget(m, 0), throwsA(isA<InstructionBudgetExceeded>()));
    });

    test('default budget is ten million', () {
      expect(defaultInstructionBudget, equals(10000000));
      final m = module([konst('v0', const OpInt(1), 'i64'), ret('v0')]);
      expect(run(m).asInt(), equals(1));
    });

    test('error texts match the reference exactly', () {
      final cases = <VmError, String>{
        const NoEntryPoint(): 'module has no entry_point',
        const UnknownFunction('nope'): 'unknown function "nope"',
        const FellOffEnd('main'):
            'function "main" ran off the end without `ret`',
        const UnsupportedOp('jmp'): 'unsupported opcode "jmp"',
        const Malformed('x'): 'malformed instruction: x',
        const UndefinedRegister('v9'): 'register "v9" read before written',
        const UnknownBuiltin('frobnicate'): 'unknown builtin "frobnicate"',
        const Runtime('division by zero'): 'runtime error: division by zero',
        const InstructionBudgetExceeded(7):
            'instruction budget (7) exceeded \u2014 possible infinite loop',
        const IntegerOutOfRange(1152921504606846976):
            "integer literal 1152921504606846976 is outside "
                "dynval-runtime's tagged-int range [-2^60, 2^60-1]",
      };
      cases.forEach((error, text) {
        expect(error.toString(), equals(text), reason: '$error');
      });
    });

    test('names escape like rust debug', () {
      // Every row verified against rustc's {:?} (probed 12-05);
      // the differential covers the same alphabet live.
      final cases = <String, String>{
        'abc': 'abc',
        'a"b': 'a\\"b',
        'a\\b': 'a\\\\b',
        'a\nb': 'a\\nb',
        'a\rb': 'a\\rb',
        'a\tb': 'a\\tb',
        'a\x00b': 'a\\0b',
        'a\x01b': 'a\\u{1}b',
        'a\x08b': 'a\\u{8}b',
        'a\x7fb': 'a\\u{7f}b',
        'a\u0085b': 'a\\u{85}b',
        'a\u00a0b': 'a\\u{a0}b',
        'a\u1680b': 'a\\u{1680}b',
        'a\u2000b': 'a\\u{2000}b',
        'a\u2028b': 'a\\u{2028}b',
        'a\u202fb': 'a\\u{202f}b',
        'a\u00adb': 'a\\u{ad}b',
        'a\u200bb': 'a\\u{200b}b',
        'a\ufeffb': 'a\\u{feff}b',
        'a\ufdd0b': 'a\\u{fdd0}b',
        'a\ufffeb': 'a\\u{fffe}b',
        'a\ue000b': 'a\\u{e000}b',
        'a\u00e9b': 'a\u00e9b',
        'a\u2014b': 'a\u2014b',
        'a\u2026b': 'a\u2026b',
        'a\u00a9b': 'a\u00a9b',
      };
      cases.forEach((name, escaped) {
        expect(const UnknownFunction('').toString(),
            equals('unknown function ""'));
        expect(UnknownFunction(name).toString(),
            equals('unknown function "$escaped"'),
            reason: name);
      });
    });

    test('errors compare by value', () {
      expect(const NoEntryPoint(), equals(const NoEntryPoint()));
      expect(const UnknownFunction('a'), equals(const UnknownFunction('a')));
      expect(const UnknownFunction('a'),
          isNot(equals(const UnknownFunction('b'))));
      expect(const UnknownFunction('a'), isNot(equals(const FellOffEnd('a'))));
      expect(const InstructionBudgetExceeded(1).hashCode,
          equals(const InstructionBudgetExceeded(1).hashCode));
      expect(const InstructionBudgetExceeded(1),
          equals(const InstructionBudgetExceeded(1)));
      expect(const InstructionBudgetExceeded(1),
          isNot(equals(const InstructionBudgetExceeded(2))));
      expect(const InstructionBudgetExceeded(1),
          isNot(equals(const NoEntryPoint())));
      expect(const IntegerOutOfRange(1), equals(const IntegerOutOfRange(1)));
      expect(const Runtime('m'), equals(const Runtime('m')));
      expect(const Malformed('m'), equals(const Malformed('m')));
      expect(const UnsupportedOp('o'), equals(const UnsupportedOp('o')));
      expect(
          const UndefinedRegister('r'), equals(const UndefinedRegister('r')));
      expect(const UnknownBuiltin('b'), equals(const UnknownBuiltin('b')));
      expect(const FellOffEnd('f'), equals(const FellOffEnd('f')));
    });
  });
}
