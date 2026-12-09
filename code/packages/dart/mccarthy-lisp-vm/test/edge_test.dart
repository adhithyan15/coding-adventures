/// Edge tests: uncovered arms, exact error texts, and corners.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:coding_adventures_mccarthy_lisp_vm/mccarthy_lisp_vm.dart';
import 'package:test/test.dart';

IIRModule module(List<IIRInstr> instrs) {
  final main = IIRFunction(
      name: 'main', params: [], returnType: 'any', instructions: instrs);
  final m = IIRModule(name: 'test', language: 'mccarthy-lisp');
  m.functions.add(main);
  m.entryPoint = 'main';
  return m;
}

IIRModule moduleWith(List<IIRFunction> funcs, List<IIRInstr> mainBody) {
  final m = IIRModule(name: 'test', language: 'mccarthy-lisp');
  m.functions.addAll(funcs);
  m.functions.add(IIRFunction(
      name: 'main', params: [], returnType: 'any', instructions: mainBody));
  m.entryPoint = 'main';
  return m;
}

IIRFunction func(String name, List<String> params, List<IIRInstr> body) {
  return IIRFunction(
      name: name,
      params: [for (final p in params) (p, 'any')],
      returnType: 'any',
      instructions: body);
}

IIRInstr konst(String dest, Operand op, String ty) =>
    IIRInstr(op: 'const', dest: dest, srcs: [op], typeHint: ty);

IIRInstr ret(String reg) =>
    IIRInstr(op: 'ret', srcs: [OpVar(reg)], typeHint: 'any');

IIRInstr label(String name) =>
    IIRInstr(op: 'label', srcs: [OpVar(name)], typeHint: 'void');

IIRInstr jmp(String target) =>
    IIRInstr(op: 'jmp', srcs: [OpVar(target)], typeHint: 'void');

IIRInstr jmpIfFalse(String cond, String target) => IIRInstr(
    op: 'jmp_if_false', srcs: [OpVar(cond), OpVar(target)], typeHint: 'void');

IIRInstr mov(String dest, String src) =>
    IIRInstr(op: 'mov', dest: dest, srcs: [OpVar(src)], typeHint: 'any');

IIRInstr call(String dest, String callee, List<String> args) {
  final srcs = <Operand>[OpVar(callee)];
  srcs.addAll(args.map(OpVar.new));
  return IIRInstr(op: 'call', dest: dest, srcs: srcs, typeHint: 'any');
}

IIRInstr builtinInstr(String dest, String name, List<String> args) {
  final srcs = <Operand>[OpVar(name)];
  srcs.addAll(args.map(OpVar.new));
  return IIRInstr(op: 'call_builtin', dest: dest, srcs: srcs, typeHint: 'any');
}

IIRInstr apply(String dest, String closure, List<String> args) {
  final srcs = <Operand>[OpVar(closure)];
  srcs.addAll(args.map(OpVar.new));
  return IIRInstr(op: 'apply', dest: dest, srcs: srcs, typeHint: 'any');
}

List<IIRInstr> buildClosure(String dest, String fnName) {
  return [
    konst('_ctag', const OpVar('*CLOSURE*'), 'symbol'),
    konst('_cfn', OpVar(fnName), 'symbol'),
    konst('_cenv', const OpInt(0), 'ref<LispyPair>'),
    builtinInstr('_cinner', 'cons', ['_cfn', '_cenv']),
    builtinInstr(dest, 'cons', ['_ctag', '_cinner']),
  ];
}

void main() {
  group('vm edges', () {
    test('bool const materialises booleans', () {
      final m = module([
        konst('t', const OpBool(true), 'bool'),
        konst('f', const OpBool(false), 'bool'),
        builtinInstr('r', 'not', ['f']),
        ret('r'),
      ]);
      expect(run(m).isTrue(), isTrue);
      final m2 = module([konst('f', const OpBool(false), 'bool'), ret('f')]);
      expect(run(m2).isFalse(), isTrue);
    });

    test('bool immediate in value position', () {
      final m = module([
        IIRInstr(op: 'ret', srcs: [const OpBool(true)], typeHint: 'any')
      ]);
      expect(run(m).isTrue(), isTrue);
    });

    test('const rejects float, bytes, and str operands', () {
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
          const OpFloat(1.5),
          'McCarthy Lisp 1.0 has no floats; '
          'unexpected Float operand in `const`');
      malformed(OpBytes([1, 2]), 'unexpected raw-byte literal operand');
      malformed(const OpStr('s'),
          'unexpected Str operand in `const` (symbols use Var, not Str)');
    });

    test('value position rejects float, bytes, and str operands', () {
      void malformed(Operand op, String message) {
        final m = module([
          konst('x', const OpVar('X'), 'symbol'),
          IIRInstr(
              op: 'call_builtin',
              dest: 'r',
              srcs: [const OpVar('car'), const OpVar('x'), op],
              typeHint: 'any'),
          ret('r'),
        ]);
        expect(() => run(m),
            throwsA(predicate((e) => e is Malformed && e.message == message)));
      }

      malformed(const OpFloat(0.0), 'unexpected Float operand');
      malformed(OpBytes([9]), 'unexpected raw-byte literal operand');
      malformed(const OpStr('s'), 'unexpected Str operand');
    });

    test('int zero without the nil hint is the integer zero', () {
      final m = module([konst('v0', const OpInt(0), 'i64'), ret('v0')]);
      final v = run(m);
      expect(v.isNil(), isFalse);
      expect(v.asInt(), equals(0));
    });

    test('missing dest names the opcode', () {
      for (final instr in [
        IIRInstr(op: 'const', srcs: [const OpInt(1)], typeHint: 'i64'),
        // The call itself must succeed for the missing dest to be
        // what fails — `not` of a bool does.
        IIRInstr(
            op: 'call_builtin',
            srcs: [const OpVar('not'), const OpVar('b')],
            typeHint: 'any'),
        IIRInstr(op: 'mov', srcs: [const OpVar('x')], typeHint: 'any'),
      ]) {
        final m = module([
          konst('x', const OpInt(1), 'i64'),
          konst('b', const OpBool(true), 'bool'),
          instr,
          ret('x')
        ]);
        expect(
            () => run(m),
            throwsA(predicate((e) =>
                e is Malformed &&
                e.message == '`${instr.op}` requires a dest register')));
      }
    });

    test('empty const, ret, mov, and apply are malformed', () {
      void malformed(IIRInstr instr, String message) {
        final m = module([instr]);
        expect(() => run(m),
            throwsA(predicate((e) => e is Malformed && e.message == message)));
      }

      malformed(IIRInstr(op: 'const', dest: 'v', srcs: [], typeHint: 'i64'),
          '`const` requires a source operand');
      malformed(IIRInstr(op: 'ret', srcs: [], typeHint: 'any'),
          '`ret` requires a source operand');
      malformed(IIRInstr(op: 'mov', dest: 'v', srcs: [], typeHint: 'any'),
          '`mov` requires a source operand');
      malformed(IIRInstr(op: 'apply', dest: 'v', srcs: [], typeHint: 'any'),
          '`apply` requires srcs[0] (the closure register)');
    });

    test('call builtin requires a var name first', () {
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

    test('call requires a var callee first', () {
      for (final srcs in [
        <Operand>[],
        [const OpInt(0)],
      ]) {
        final m = module([
          IIRInstr(op: 'call', dest: 'r', srcs: srcs, typeHint: 'any'),
        ]);
        expect(
            () => run(m),
            throwsA(predicate((e) =>
                e is Malformed &&
                e.message == '`call` requires srcs[0] = Var(function name)')));
      }
    });

    test('call with too many arguments is malformed', () {
      final srcs = <Operand>[const OpVar('f')];
      for (var i = 0; i <= maxCallArgs; i++) {
        srcs.add(OpVar('a$i'));
      }
      final f = func('f', [], [ret('x')]);
      final m = moduleWith([
        f
      ], [
        IIRInstr(op: 'call', dest: 'r', srcs: srcs, typeHint: 'any'),
        ret('r')
      ]);
      expect(
          () => run(m),
          throwsA(predicate((e) =>
              e is Malformed &&
              e.message == '`call` has too many arguments (4097)')));
    });

    test('apply with too many arguments is malformed', () {
      final srcs = <Operand>[const OpVar('cl')];
      for (var i = 0; i <= maxCallArgs; i++) {
        srcs.add(OpVar('a$i'));
      }
      final id = func('id', ['X'], [ret('X')]);
      final main = [
        ...buildClosure('cl', 'id'),
        IIRInstr(op: 'apply', dest: 'r', srcs: srcs, typeHint: 'any'),
        ret('r'),
      ];
      expect(
          () => run(moduleWith([id], main)),
          throwsA(predicate((e) =>
              e is Malformed &&
              e.message == '`apply` has too many arguments (4097)')));
    });

    test('builtin trap surfaces as runtime', () {
      final m = module([
        konst('x', const OpInt(1), 'i64'),
        builtinInstr('r', 'car', ['x']),
        ret('r'),
      ]);
      expect(() => run(m), throwsA(isA<Runtime>()));
    });

    test('jmp with a missing or non-var label is malformed', () {
      for (final srcs in [
        <Operand>[],
        [const OpInt(0)],
      ]) {
        final m = module([
          IIRInstr(op: 'jmp', srcs: srcs, typeHint: 'void'),
        ]);
        expect(
            () => run(m),
            throwsA(predicate((e) =>
                e is Malformed &&
                e.message ==
                    '`jmp` requires a label name (a Var) at srcs[0]')));
      }
    });

    test('jmp if false with missing condition or label is malformed', () {
      final noCond = module([
        IIRInstr(op: 'jmp_if_false', srcs: [], typeHint: 'void'),
      ]);
      expect(
          () => run(noCond),
          throwsA(predicate((e) =>
              e is Malformed &&
              e.message == '`jmp_if_false` requires srcs[0] (the condition)')));
      final badLabel = module([
        konst('c', const OpBool(true), 'bool'),
        IIRInstr(
            op: 'jmp_if_false',
            srcs: [const OpVar('c'), const OpInt(0)],
            typeHint: 'void'),
      ]);
      expect(
          () => run(badLabel),
          throwsA(predicate((e) =>
              e is Malformed &&
              e.message ==
                  '`jmp_if_false` requires a label name (a Var) at srcs[1]')));
    });

    test('jmp if false on unknown label errors', () {
      final m = module([
        konst('c', const OpBool(false), 'bool'),
        jmpIfFalse('c', 'nowhere'),
        ret('c'),
      ]);
      expect(() => run(m), throwsA(isA<UnknownLabel>()));
    });

    test('non-bool truthy values fall through', () {
      final m = module([
        konst('c', const OpInt(5), 'i64'),
        jmpIfFalse('c', 'els'),
        konst('t', const OpInt(1), 'i64'),
        ret('t'),
        label('els'),
        konst('e', const OpInt(2), 'i64'),
        ret('e'),
      ]);
      expect(run(m).asInt(), equals(1));
    });

    test('labels with missing or non-var names are skipped', () {
      // Neither defines `els`, so the jump still fails — but the
      // malformed label instructions themselves are inert.
      for (final weird in [
        IIRInstr(op: 'label', srcs: [], typeHint: 'void'),
        IIRInstr(op: 'label', srcs: [const OpInt(0)], typeHint: 'void'),
      ]) {
        final m = module([
          konst('c', const OpBool(false), 'bool'),
          jmpIfFalse('c', 'els'),
          weird,
          ret('c'),
        ]);
        expect(() => run(m), throwsA(isA<UnknownLabel>()));
      }
    });

    test('duplicate labels resolve to the last definition', () {
      final m = module([
        jmp('dup'),
        label('dup'),
        konst('a', const OpInt(1), 'i64'),
        ret('a'),
        label('dup'),
        konst('b', const OpInt(2), 'i64'),
        ret('b'),
      ]);
      expect(run(m).asInt(), equals(2));
    });

    test('entry function with params is an arity mismatch', () {
      final main = IIRFunction(
          name: 'main',
          params: [('X', 'any')],
          returnType: 'any',
          instructions: [ret('X')]);
      final m = IIRModule(name: 'test', language: 'mccarthy-lisp');
      m.functions.add(main);
      m.entryPoint = 'main';
      expect(() => run(m), throwsA(isA<ArityMismatch>()));
    });

    test('call depth boundary is exact', () {
      // A linear chain of delegating functions: main calls f0,
      // f0 calls f1, …, f255 returns 7. Depths 1..256 all run;
      // depth is only exceeded past 256.
      final funcs = <IIRFunction>[];
      for (var i = 0; i < 256; i++) {
        funcs.add(func('f$i', [], [
          if (i < 255) call('r', 'f${i + 1}', []),
          if (i == 255) konst('r', const OpInt(7), 'i64'),
          ret('r'),
        ]));
      }
      final m = moduleWith(funcs, [call('r', 'f0', []), ret('r')]);
      expect(run(m).asInt(), equals(7));
    });

    test('apply missing function name is not a closure', () {
      // (*CLOSURE* . ATOM): cdr is an atom, so car fails.
      final id = func('id', ['X'], [ret('X')]);
      final main = [
        konst('tag', const OpVar('*CLOSURE*'), 'symbol'),
        konst('rest', const OpVar('ATOM'), 'symbol'),
        builtinInstr('cl', 'cons', ['tag', 'rest']),
        konst('a', const OpInt(1), 'i64'),
        apply('r', 'cl', ['a']),
        ret('r'),
      ];
      expect(() => run(moduleWith([id], main)), throwsA(isA<NotAClosure>()));
    });

    test('apply non-symbol function slot is not a closure', () {
      // (*CLOSURE* 5 . nil): the function slot holds an integer.
      final id = func('id', ['X'], [ret('X')]);
      final main = [
        konst('tag', const OpVar('*CLOSURE*'), 'symbol'),
        konst('fn', const OpInt(5), 'i64'),
        konst('nil', const OpInt(0), 'ref<LispyPair>'),
        builtinInstr('inner', 'cons', ['fn', 'nil']),
        builtinInstr('cl', 'cons', ['tag', 'inner']),
        konst('a', const OpInt(1), 'i64'),
        apply('r', 'cl', ['a']),
        ret('r'),
      ];
      expect(() => run(moduleWith([id], main)), throwsA(isA<NotAClosure>()));
    });

    test('apply dotted env tail is not a closure', () {
      // Env (A . B): flattening hits a non-pair tail.
      final pair = func('pair', [
        'X',
        'Y'
      ], [
        builtinInstr('p', 'cons', ['X', 'Y']),
        ret('p')
      ]);
      final main = [
        konst('tag', const OpVar('*CLOSURE*'), 'symbol'),
        konst('fn', const OpVar('pair'), 'symbol'),
        konst('a', const OpVar('A'), 'symbol'),
        konst('b', const OpVar('B'), 'symbol'),
        builtinInstr('env', 'cons', ['a', 'b']),
        builtinInstr('inner', 'cons', ['fn', 'env']),
        builtinInstr('cl', 'cons', ['tag', 'inner']),
        apply('r', 'cl', []),
        ret('r'),
      ];
      expect(() => run(moduleWith([pair], main)), throwsA(isA<NotAClosure>()));
    });

    test('apply oversized env hits the allocation cap', () {
      // A 4096-element captured env trips `flattenEnv`'s own cap
      // before any argument vector is built.
      final id = func('id', ['X'], [ret('X')]);
      final main = <IIRInstr>[
        konst('tag', const OpVar('*CLOSURE*'), 'symbol'),
        konst('fn', const OpVar('id'), 'symbol'),
        konst('env', const OpInt(0), 'ref<LispyPair>'),
        konst('one', const OpInt(1), 'i64'),
      ];
      for (var i = 0; i <= maxCallArgs; i++) {
        main.add(builtinInstr('env', 'cons', ['one', 'env']));
      }
      main.addAll([
        builtinInstr('inner', 'cons', ['fn', 'env']),
        builtinInstr('cl', 'cons', ['tag', 'inner']),
        apply('r', 'cl', []),
        ret('r'),
      ]);
      expect(() => run(moduleWith([id], main)), throwsA(isA<Malformed>()));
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
      expect(runWithBudget(m, 2).asInt(), equals(1));
      expect(
          () => runWithBudget(m, 0), throwsA(isA<InstructionBudgetExceeded>()));
    });

    test('default budget and call constants', () {
      expect(defaultInstructionBudget, equals(10000000));
      expect(maxCallDepth, equals(256));
      expect(maxCallArgs, equals(4096));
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
        const Runtime('car expects a pair'):
            'runtime error: car expects a pair',
        const InstructionBudgetExceeded(7):
            'instruction budget (7) exceeded \u2014 possible infinite loop',
        const IntegerOutOfRange(1152921504606846976):
            "integer literal 1152921504606846976 is outside "
                "lispy-runtime's tagged-int range [-2^60, 2^60-1]",
        const UnknownLabel('els'): 'branch to undefined label "els"',
        const ArityMismatch(function: 'f', expected: 2, got: 1):
            'function "f" expects 2 argument(s), got 1',
        const CallDepthExceeded(256):
            'call depth exceeded 256 \u2014 possible unbounded recursion',
        const NotAClosure('not a pair'):
            'cannot apply a non-closure value (not a pair)',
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
      expect(const UnknownLabel('l'), equals(const UnknownLabel('l')));
      expect(const ArityMismatch(function: 'f', expected: 1, got: 2),
          equals(const ArityMismatch(function: 'f', expected: 1, got: 2)));
      expect(
          const ArityMismatch(function: 'f', expected: 1, got: 2),
          isNot(
              equals(const ArityMismatch(function: 'f', expected: 1, got: 3))));
      expect(
          const CallDepthExceeded(256), equals(const CallDepthExceeded(256)));
      expect(const NotAClosure('x'), equals(const NotAClosure('x')));
      expect(const NotAClosure('x'), isNot(equals(const NotAClosure('y'))));
    });
  });
}
