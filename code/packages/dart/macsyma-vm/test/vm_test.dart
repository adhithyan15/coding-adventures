/// Mirrors of the reference `macsyma-vm` unit tests: hand-built IIR
/// modules run through [run]; the compiler's own tests cover the
/// source path.
library;

import 'package:coding_adventures_macsyma_vm/macsyma_vm.dart';
import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_dynval_runtime/src/builtins.dart' as builtins;
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:test/test.dart';

IIRModule module(List<IIRInstr> instrs) {
  final main = IIRFunction(
      name: 'main', params: [], returnType: 'any', instructions: instrs);
  final m = IIRModule(name: 'test', language: 'macsyma');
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
      final m = module([konst('v0', const OpVar('X'), 'symbol'), ret('v0')]);
      final v = run(m);
      expect(v.asSymbol(), equals(intern('X')));
      expect(nameOf(v.asSymbol()!), equals('X'));
    });

    test('add two concrete ints', () {
      final m = module([
        konst('a', const OpInt(2), 'i64'),
        konst('b', const OpInt(3), 'i64'),
        builtinInstr('r', '+', ['a', 'b']),
        ret('r'),
      ]);
      expect(run(m).asInt(), equals(5));
    });

    test('sub unary negates', () {
      final m = module([
        konst('a', const OpInt(5), 'i64'),
        builtinInstr('r', '-', ['a']),
        ret('r'),
      ]);
      expect(run(m).asInt(), equals(-5));
    });

    test('div truncates toward zero', () {
      // Documents the known v0 gap (macsyma-iir-vm.md §3):
      // dynval-runtime's `/` is C-style truncating integer division,
      // not Macsyma's exact rational. `macsyma-iir-compiler` only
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

    test('cons builds an inert pair', () {
      final m = module([
        konst('head', const OpVar('Add'), 'symbol'),
        konst('x', const OpVar('X'), 'symbol'),
        konst('y', const OpVar('Y'), 'symbol'),
        konst('nil', const OpInt(0), 'ref<LispyPair>'),
        builtinInstr('t1', 'cons', ['y', 'nil']),
        builtinInstr('t2', 'cons', ['x', 't1']),
        builtinInstr('r', 'cons', ['head', 't2']),
        ret('r'),
      ]);
      final v = run(m);
      final h = builtins.car([v]);
      expect(nameOf(h.asSymbol()!), equals('Add'));
    });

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
      final m = module([IIRInstr(op: 'jmp', srcs: [], typeHint: 'void')]);
      expect(() => run(m), throwsA(isA<UnsupportedOp>()));
    });

    test('unknown builtin', () {
      final m = module([
        konst('x', const OpInt(1), 'i64'),
        builtinInstr('r', 'frobnicate', ['x']),
        ret('r'),
      ]);
      expect(() => run(m), throwsA(isA<UnknownBuiltin>()));
    });

    test('undefined register', () {
      final m = module([ret('never_written')]);
      expect(() => run(m), throwsA(isA<UndefinedRegister>()));
    });

    test('division by zero is a clean runtime error', () {
      final m = module([
        konst('a', const OpInt(1), 'i64'),
        konst('b', const OpInt(0), 'i64'),
        builtinInstr('r', '/', ['a', 'b']),
        ret('r'),
      ]);
      expect(() => run(m), throwsA(isA<Runtime>()));
    });

    test('integer out of tagged range is rejected', () {
      final m = module(
          [konst('v0', const OpInt(9223372036854775807), 'i64'), ret('v0')]);
      expect(() => run(m), throwsA(isA<IntegerOutOfRange>()));
      final ok = module([konst('v0', OpInt((1 << 60) - 1), 'i64'), ret('v0')]);
      expect(run(ok).asInt(), equals((1 << 60) - 1));
    });

    test('instruction budget', () {
      final m = module([konst('v0', const OpInt(1), 'i64'), ret('v0')]);
      expect(
          () => runWithBudget(m, 1), throwsA(isA<InstructionBudgetExceeded>()));
    });
  });
}
