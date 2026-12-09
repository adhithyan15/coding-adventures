/// Property tests for `coding_adventures_mccarthy_lisp_vm`,
/// using the in-lane `pbt` package: run determinism, exact
/// budgets, int literal round-trips, and closure round-trips —
/// all with fixed seeds.
library;

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:coding_adventures_mccarthy_lisp_vm/mccarthy_lisp_vm.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<BigInt> _smallInt() => Gen.integer(BigInt.from(-500), BigInt.from(500));

/// A valid int/bool/cons module: consts, then `cons`/`car`/`cdr`
/// steps over defined registers, closed by a ret. Always succeeds.
IIRModule _validModule(List<BigInt> consts, List<BigInt> ops) {
  final instrs = <IIRInstr>[];
  final defined = <String>[];
  for (var k = 0; k < consts.length; k++) {
    final reg = 'v$k';
    final v = consts[k].toInt();
    if (v.isEven) {
      instrs.add(
          IIRInstr(op: 'const', dest: reg, srcs: [OpInt(v)], typeHint: 'i64'));
    } else {
      instrs.add(IIRInstr(
          op: 'const', dest: reg, srcs: [OpBool(v > 0)], typeHint: 'bool'));
    }
    defined.add(reg);
  }
  for (var k = 0; k < ops.length; k++) {
    final reg = 't$k';
    final a = defined[(ops[k] % BigInt.from(defined.length)).toInt()];
    final b = defined[
        ((ops[k] ~/ BigInt.from(7)) % BigInt.from(defined.length)).toInt()];
    instrs.add(IIRInstr(
        op: 'call_builtin',
        dest: reg,
        srcs: [const OpVar('cons'), OpVar(a), OpVar(b)],
        typeHint: 'any'));
    defined.add(reg);
    // Project back out so the running value stays small.
    instrs.add(IIRInstr(
        op: 'call_builtin',
        dest: 'h$k',
        srcs: [const OpVar('car'), OpVar(reg)],
        typeHint: 'any'));
    defined.add('h$k');
  }
  instrs.add(IIRInstr(op: 'ret', srcs: [OpVar(defined.last)], typeHint: 'any'));
  final main = IIRFunction(
      name: 'main', params: [], returnType: 'any', instructions: instrs);
  final m = IIRModule(name: 'prop', language: 'mccarthy-lisp');
  m.functions.add(main);
  m.entryPoint = 'main';
  return m;
}

String _shape(LispyValue v) {
  if (v.isInt()) {
    return 'i:${v.asInt()}';
  }
  if (v.isNil()) {
    return 'nil';
  }
  if (v.isTrue()) {
    return '#t';
  }
  if (v.isFalse()) {
    return '#f';
  }
  if (v.isSymbol()) {
    return 'sym#${nameOf(v.asSymbol()!)}';
  }
  return 'heap';
}

void main() {
  group('properties', () {
    test('run is deterministic', () {
      final gen = Gen.tuple2(
        Gen.list(1, 4, _smallInt()),
        Gen.list(0, 3, Gen.integer(BigInt.zero, BigInt.from(100))),
      );
      _check(
        'determinism',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(5901),
          PbtOptions(numTests: 300, seed: BigInt.from(5901)),
          (rng) => gen.sample(rng),
          (t) {
            final m = _validModule(t.$1, t.$2);
            return _shape(run(m)) == _shape(run(m));
          },
        ),
      );
    });

    test('budget is exact', () {
      final gen = Gen.tuple2(
        Gen.list(1, 4, _smallInt()),
        Gen.list(0, 3, Gen.integer(BigInt.zero, BigInt.from(100))),
      );
      _check(
        'budget exactness',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(5902),
          PbtOptions(numTests: 300, seed: BigInt.from(5902)),
          (rng) => gen.sample(rng),
          (t) {
            final m = _validModule(t.$1, t.$2);
            final k = m.functions.single.instructions.length;
            final atK = _shape(runWithBudget(m, k));
            if (atK != _shape(run(m))) {
              return false;
            }
            try {
              runWithBudget(m, k - 1);
              return false;
            } on InstructionBudgetExceeded {
              return true;
            }
          },
        ),
      );
    });

    test('int literals round-trip in range, reject outside', () {
      final gen = Gen.integer(BigInt.from(minImmediateInt) - BigInt.two,
          BigInt.from(maxImmediateInt) + BigInt.two);
      _check(
        'literal range',
        checkProperty<BigInt>(
          BigInt.from(5903),
          PbtOptions(numTests: 500, seed: BigInt.from(5903)),
          (rng) => gen.sample(rng),
          (n) {
            final m = moduleOf([
              IIRInstr(
                  op: 'const',
                  dest: 'v0',
                  srcs: [OpInt(n.toInt())],
                  typeHint: 'i64'),
              IIRInstr(op: 'ret', srcs: [const OpVar('v0')], typeHint: 'any'),
            ]);
            final inRange = n >= BigInt.from(minImmediateInt) &&
                n <= BigInt.from(maxImmediateInt);
            if (inRange) {
              return run(m).asInt() == n.toInt();
            }
            try {
              run(m);
              return false;
            } on IntegerOutOfRange catch (e) {
              return e.value == n.toInt();
            }
          },
        ),
      );
    });

    test('closure round-trips through apply', () {
      final gen = Gen.list(1, 3, _smallInt());
      _check(
        'closure round-trip',
        checkProperty<List<BigInt>>(
          BigInt.from(5904),
          PbtOptions(numTests: 300, seed: BigInt.from(5904)),
          (rng) => gen.sample(rng),
          (consts) {
            // id(X) = X applied to a fresh int through a closure.
            final id = IIRFunction(
                name: 'id',
                params: [('X', 'any')],
                returnType: 'any',
                instructions: [
                  IIRInstr(op: 'ret', srcs: [const OpVar('X')], typeHint: 'any')
                ]);
            final v = consts.first.toInt();
            final main = [
              IIRInstr(
                  op: 'const',
                  dest: '_ctag',
                  srcs: [const OpVar('*CLOSURE*')],
                  typeHint: 'symbol'),
              IIRInstr(
                  op: 'const',
                  dest: '_cfn',
                  srcs: [const OpVar('id')],
                  typeHint: 'symbol'),
              IIRInstr(
                  op: 'const',
                  dest: '_cenv',
                  srcs: [const OpInt(0)],
                  typeHint: 'ref<LispyPair>'),
              IIRInstr(
                  op: 'call_builtin',
                  dest: '_cinner',
                  srcs: const [OpVar('cons'), OpVar('_cfn'), OpVar('_cenv')],
                  typeHint: 'any'),
              IIRInstr(
                  op: 'call_builtin',
                  dest: 'cl',
                  srcs: const [OpVar('cons'), OpVar('_ctag'), OpVar('_cinner')],
                  typeHint: 'any'),
              IIRInstr(
                  op: 'const', dest: 'a', srcs: [OpInt(v)], typeHint: 'i64'),
              IIRInstr(
                  op: 'apply',
                  dest: 'r',
                  srcs: const [OpVar('cl'), OpVar('a')],
                  typeHint: 'any'),
              IIRInstr(op: 'ret', srcs: [const OpVar('r')], typeHint: 'any'),
            ];
            final m = IIRModule(name: 'prop', language: 'mccarthy-lisp');
            m.functions.add(id);
            m.functions.add(IIRFunction(
                name: 'main',
                params: [],
                returnType: 'any',
                instructions: main));
            m.entryPoint = 'main';
            return run(m).asInt() == v;
          },
        ),
      );
    });
  });
}

/// Build a one-function module (fuzz/prop-local helper shape).
IIRModule moduleOf(List<IIRInstr> instrs) {
  final main = IIRFunction(
      name: 'main', params: [], returnType: 'any', instructions: instrs);
  final m = IIRModule(name: 'prop', language: 'mccarthy-lisp');
  m.functions.add(main);
  m.entryPoint = 'main';
  return m;
}
