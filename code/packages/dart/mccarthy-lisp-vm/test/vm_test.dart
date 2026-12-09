/// Mirrors of the reference `mccarthy-lisp-vm` unit tests:
/// hand-built IIR modules run through [run]; the compiler's own
/// tests cover the source path.
library;

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_dynval_runtime/src/builtins.dart' as builtins;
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

/// Instructions that build a closure value `(*CLOSURE* fn_name)`
/// into register `dest` (empty env).
List<IIRInstr> buildClosure(String dest, String fnName) =>
    buildClosureEnv(dest, fnName, const []);

/// Instructions that build a closure value
/// `(*CLOSURE* fn_name v…)` into `dest`.
List<IIRInstr> buildClosureEnv(
    String dest, String fnName, List<String> envRegs) {
  final out = [
    konst('_ctag', const OpVar('*CLOSURE*'), 'symbol'),
    konst('_cfn', OpVar(fnName), 'symbol'),
    konst('_cenv', const OpInt(0), 'ref<LispyPair>'),
  ];
  for (final r in envRegs.reversed) {
    out.add(builtinInstr('_cenv', 'cons', [r, '_cenv']));
  }
  out.add(builtinInstr('_cinner', 'cons', ['_cfn', '_cenv']));
  out.add(builtinInstr(dest, 'cons', ['_ctag', '_cinner']));
  return out;
}

void main() {
  group('vm', () {
    test('integer const', () {
      final m = module([konst('v0', const OpInt(42), 'i64'), ret('v0')]);
      expect(run(m).asInt(), equals(42));
    });

    test('nil const', () {
      final m =
          module([konst('v0', const OpInt(0), 'ref<LispyPair>'), ret('v0')]);
      expect(run(m).isNil(), isTrue);
    });

    test('symbol const interns', () {
      final m = module([konst('v0', const OpVar('FOO'), 'symbol'), ret('v0')]);
      final v = run(m);
      expect(v.asSymbol(), equals(intern('FOO')));
      expect(nameOf(v.asSymbol()!), equals('FOO'));
    });

    test('cons car cdr', () {
      final build = [
        konst('a', const OpVar('A'), 'symbol'),
        konst('b', const OpVar('B'), 'symbol'),
        builtinInstr('p', 'cons', ['a', 'b']),
      ];
      final car = [
        ...build,
        builtinInstr('h', 'car', ['p']),
        ret('h')
      ];
      final head = run(module(car));
      expect(nameOf(head.asSymbol()!), equals('A'));

      final cdr = [
        ...build,
        builtinInstr('t', 'cdr', ['p']),
        ret('t')
      ];
      final tail = run(module(cdr));
      expect(nameOf(tail.asSymbol()!), equals('B'));
    });

    test('atom via pair then not', () {
      final m = module([
        konst('x', const OpVar('X'), 'symbol'),
        builtinInstr('ip', 'pair?', ['x']),
        builtinInstr('r', 'not', ['ip']),
        ret('r'),
      ]);
      expect(run(m).isTrue(), isTrue);
    });

    test('equal on symbols', () {
      IIRModule eq(String x, String y) => module([
            konst('a', OpVar(x), 'symbol'),
            konst('b', OpVar(y), 'symbol'),
            builtinInstr('r', 'equal?', ['a', 'b']),
            ret('r'),
          ]);
      expect(run(eq('A', 'A')).isTrue(), isTrue);
      expect(run(eq('A', 'B')).isFalse(), isTrue);
    });

    // ---- control flow (L2b) ----

    test('mov copies a register', () {
      final m = module(
          [konst('v0', const OpInt(7), 'i64'), mov('r', 'v0'), ret('r')]);
      expect(run(m).asInt(), equals(7));
    });

    test('unconditional jmp skips instructions', () {
      final m = module([
        konst('right', const OpInt(1), 'i64'),
        konst('wrong', const OpInt(2), 'i64'),
        jmp('skip'),
        mov('result', 'wrong'),
        label('skip'),
        mov('result', 'right'),
        ret('result'),
      ]);
      expect(run(m).asInt(), equals(1));
    });

    test('jmp if false branches on falsy and falls through on truthy', () {
      IIRModule condProgram(bool condIsTrue) => module([
            konst('c', OpBool(condIsTrue), 'bool'),
            jmpIfFalse('c', 'elsewhere'),
            konst('t', const OpInt(1), 'i64'),
            mov('result', 't'),
            jmp('end'),
            label('elsewhere'),
            konst('e', const OpInt(2), 'i64'),
            mov('result', 'e'),
            label('end'),
            ret('result'),
          ]);
      expect(run(condProgram(true)).asInt(), equals(1));
      expect(run(condProgram(false)).asInt(), equals(2));
    });

    test('nil is falsy for jmp if false', () {
      final m = module([
        konst('c', const OpInt(0), 'ref<LispyPair>'),
        jmpIfFalse('c', 'els'),
        konst('t', const OpInt(1), 'i64'),
        mov('result', 't'),
        jmp('end'),
        label('els'),
        konst('e', const OpInt(2), 'i64'),
        mov('result', 'e'),
        label('end'),
        ret('result'),
      ]);
      expect(run(m).asInt(), equals(2));
    });

    test('jump to undefined label errors', () {
      final m = module([jmp('nowhere')]);
      expect(() => run(m), throwsA(isA<UnknownLabel>()));
    });

    // ---- user-function calls (L2c) ----

    test('call binds param and returns', () {
      final f = func('f', ['X'], [ret('X')]);
      final m = moduleWith([
        f
      ], [
        konst('a', const OpInt(42), 'i64'),
        call('r', 'f', ['a']),
        ret('r')
      ]);
      expect(run(m).asInt(), equals(42));
    });

    test('call runs builtin in callee', () {
      final head = func('head', [
        'X'
      ], [
        builtinInstr('h', 'car', ['X']),
        ret('h')
      ]);
      final main = [
        konst('a', const OpVar('A'), 'symbol'),
        konst('b', const OpVar('B'), 'symbol'),
        builtinInstr('p', 'cons', ['a', 'b']),
        call('r', 'head', ['p']),
        ret('r'),
      ];
      final v = run(moduleWith([head], main));
      expect(nameOf(v.asSymbol()!), equals('A'));
    });

    test('call arity mismatch errors', () {
      final f = func('f', ['X', 'Y'], [ret('X')]);
      final m = moduleWith([
        f
      ], [
        konst('a', const OpInt(1), 'i64'),
        call('r', 'f', ['a']),
        ret('r')
      ]);
      expect(() => run(m), throwsA(isA<ArityMismatch>()));
    });

    test('call to unknown function errors', () {
      final m = moduleWith([], [
        konst('a', const OpInt(1), 'i64'),
        call('r', 'ghost', ['a']),
        ret('r')
      ]);
      expect(() => run(m), throwsA(isA<UnknownFunction>()));
    });

    test('unbounded recursion hits call depth guard', () {
      final loopFn = func('loop', [], [call('r', 'loop', []), ret('r')]);
      final m = moduleWith([loopFn], [call('r', 'loop', []), ret('r')]);
      expect(() => run(m), throwsA(isA<CallDepthExceeded>()));
    });

    test('terminating recursion computes correctly', () {
      final last = func('last', [
        'L'
      ], [
        builtinInstr('t', 'cdr', ['L']),
        builtinInstr('ip', 'pair?', ['t']),
        builtinInstr('isatom', 'not', ['ip']),
        jmpIfFalse('isatom', 'recur'),
        builtinInstr('h', 'car', ['L']),
        ret('h'),
        label('recur'),
        builtinInstr('t2', 'cdr', ['L']),
        call('r', 'last', ['t2']),
        ret('r'),
      ]);
      final main = [
        konst('a', const OpVar('A'), 'symbol'),
        konst('b', const OpVar('B'), 'symbol'),
        konst('nil', const OpInt(0), 'ref<LispyPair>'),
        builtinInstr('inner', 'cons', ['b', 'nil']),
        builtinInstr('lst', 'cons', ['a', 'inner']),
        call('r', 'last', ['lst']),
        ret('r'),
      ];
      final v = run(moduleWith([last], main));
      expect(nameOf(v.asSymbol()!), equals('B'));
    });

    // ---- closures + dynamic apply (L2c-3a) ----

    test('apply runs a closure', () {
      final id = func('id', ['X'], [ret('X')]);
      final main = [
        ...buildClosure('cl', 'id'),
        konst('a', const OpInt(42), 'i64'),
        apply('r', 'cl', ['a']),
        ret('r'),
      ];
      final m = moduleWith([id], main);
      expect(run(m).asInt(), equals(42));
    });

    test('apply closure runs a builtin in the callee', () {
      final head = func('head', [
        'X'
      ], [
        builtinInstr('h', 'car', ['X']),
        ret('h')
      ]);
      final main = [
        ...buildClosure('cl', 'head'),
        konst('a', const OpVar('A'), 'symbol'),
        konst('b', const OpVar('B'), 'symbol'),
        builtinInstr('p', 'cons', ['a', 'b']),
        apply('r', 'cl', ['p']),
        ret('r'),
      ];
      final m = moduleWith([head], main);
      final v = run(m);
      expect(nameOf(v.asSymbol()!), equals('A'));
    });

    test('apply of a plain symbol is not a closure', () {
      final m = module([
        konst('s', const OpVar('FOO'), 'symbol'),
        konst('a', const OpInt(1), 'i64'),
        apply('r', 's', ['a']),
        ret('r'),
      ]);
      expect(() => run(m), throwsA(isA<NotAClosure>()));
    });

    test('apply of a pair without the tag is not a closure', () {
      final m = module([
        konst('a', const OpVar('A'), 'symbol'),
        konst('b', const OpVar('B'), 'symbol'),
        builtinInstr('p', 'cons', ['a', 'b']),
        apply('r', 'p', ['a']),
        ret('r'),
      ]);
      expect(() => run(m), throwsA(isA<NotAClosure>()));
    });

    test('apply to unknown function errors', () {
      final main = [
        ...buildClosure('cl', 'ghost'),
        konst('a', const OpInt(1), 'i64'),
        apply('r', 'cl', ['a']),
        ret('r'),
      ];
      final m = moduleWith([], main);
      expect(() => run(m), throwsA(isA<UnknownFunction>()));
    });

    test('self applying closure hits call depth guard', () {
      final omega = func('omega', [
        'F'
      ], [
        apply('r', 'F', ['F']),
        ret('r')
      ]);
      final main = [
        ...buildClosure('cl', 'omega'),
        apply('r', 'cl', ['cl']),
        ret('r'),
      ];
      final m = moduleWith([omega], main);
      expect(() => run(m), throwsA(isA<CallDepthExceeded>()));
    });

    test('apply binds captured env then args', () {
      final pair = func('pair', [
        'X',
        'Y'
      ], [
        builtinInstr('p', 'cons', ['X', 'Y']),
        ret('p')
      ]);
      final main = [
        konst('cap', const OpVar('A'), 'symbol'),
        ...buildClosureEnv('cl', 'pair', ['cap']),
        konst('b', const OpVar('B'), 'symbol'),
        apply('r', 'cl', ['b']),
        ret('r'),
      ];
      final v = run(moduleWith([pair], main));
      final head = builtins.car([v]);
      final tail = builtins.cdr([v]);
      expect(nameOf(head.asSymbol()!), equals('A'));
      expect(nameOf(tail.asSymbol()!), equals('B'));
    });

    test('apply with malformed env is not a closure', () {
      final id = func('id', ['X'], [ret('X')]);
      final main = [
        konst('tag', const OpVar('*CLOSURE*'), 'symbol'),
        konst('fn', const OpVar('id'), 'symbol'),
        konst('badenv', const OpVar('OOPS'), 'symbol'),
        builtinInstr('inner', 'cons', ['fn', 'badenv']),
        builtinInstr('cl', 'cons', ['tag', 'inner']),
        konst('a', const OpInt(1), 'i64'),
        apply('r', 'cl', ['a']),
        ret('r'),
      ];
      expect(() => run(moduleWith([id], main)), throwsA(isA<NotAClosure>()));
    });

    test('recursive closure value applied', () {
      final last = func('last', [
        'L'
      ], [
        builtinInstr('t', 'cdr', ['L']),
        builtinInstr('ip', 'pair?', ['t']),
        builtinInstr('isatom', 'not', ['ip']),
        jmpIfFalse('isatom', 'recur'),
        builtinInstr('h', 'car', ['L']),
        ret('h'),
        label('recur'),
        builtinInstr('t2', 'cdr', ['L']),
        call('r', 'last', ['t2']),
        ret('r'),
      ]);
      final main = [
        konst('a', const OpVar('A'), 'symbol'),
        konst('b', const OpVar('B'), 'symbol'),
        konst('nil', const OpInt(0), 'ref<LispyPair>'),
        builtinInstr('inner', 'cons', ['b', 'nil']),
        builtinInstr('lst', 'cons', ['a', 'inner']),
        ...buildClosure('cl', 'last'),
        apply('r', 'cl', ['lst']),
        ret('r'),
      ];
      final v = run(moduleWith([last], main));
      expect(nameOf(v.asSymbol()!), equals('B'));
    });

    // ---- error paths ----

    test('missing entry point', () {
      final m = module([konst('v0', const OpInt(1), 'i64'), ret('v0')]);
      m.entryPoint = null;
      expect(() => run(m), throwsA(equals(const NoEntryPoint())));
    });

    test('unknown entry function', () {
      final m = module([ret('v0')]);
      m.entryPoint = 'nope';
      expect(() => run(m), throwsA(isA<UnknownFunction>()));
    });

    test('fell off end without ret', () {
      final m = module([konst('v0', const OpInt(1), 'i64')]);
      expect(() => run(m), throwsA(isA<FellOffEnd>()));
    });

    test('unsupported op', () {
      final m = module([IIRInstr(op: 'frobnicate', srcs: [], typeHint: 'any')]);
      expect(() => run(m), throwsA(isA<UnsupportedOp>()));
    });

    test('unknown builtin', () {
      final m = module([
        konst('x', const OpVar('X'), 'symbol'),
        builtinInstr('r', 'frobnicate', ['x']),
        ret('r'),
      ]);
      expect(() => run(m), throwsA(isA<UnknownBuiltin>()));
    });

    test('undefined register', () {
      final m = module([ret('never_written')]);
      expect(() => run(m), throwsA(isA<UndefinedRegister>()));
    });

    test('integer out of tagged range is rejected', () {
      final m = module(
          [konst('v0', const OpInt(9223372036854775807), 'i64'), ret('v0')]);
      expect(() => run(m), throwsA(isA<IntegerOutOfRange>()));
      final ok = module([
        konst('v0', OpInt((1 << 60) - 1), 'i64'),
        ret('v0'),
      ]);
      expect(run(ok).asInt(), equals((1 << 60) - 1));
    });

    test('instruction budget', () {
      final m = module([konst('v0', const OpInt(1), 'i64'), ret('v0')]);
      expect(
          () => runWithBudget(m, 1), throwsA(isA<InstructionBudgetExceeded>()));
    });
  });
}
