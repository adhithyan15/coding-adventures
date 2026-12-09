/// Property tests for `coding_adventures_wolfram_vm`, using the
/// in-lane `pbt` package: run determinism, exact budgets, and int
/// literal round-trips — all with fixed seeds.
library;

import 'package:coding_adventures_wolfram_vm/wolfram_vm.dart';
import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<BigInt> _smallInt() => Gen.integer(BigInt.from(-500), BigInt.from(500));

/// A valid int-only module: consts then +,-,* steps over defined
/// registers, closed by a ret. Always succeeds.
IIRModule _validModule(List<BigInt> consts, List<BigInt> ops) {
  final instrs = <IIRInstr>[];
  final defined = <String>[];
  for (var k = 0; k < consts.length; k++) {
    final reg = 'v$k';
    instrs.add(IIRInstr(
        op: 'const',
        dest: reg,
        srcs: [OpInt(consts[k].toInt())],
        typeHint: 'i64'));
    defined.add(reg);
  }
  const names = ['+', '-', '*'];
  for (var k = 0; k < ops.length; k++) {
    final reg = 't$k';
    final a = defined[(ops[k] % BigInt.from(defined.length)).toInt()];
    final b = defined[
        ((ops[k] ~/ BigInt.from(7)) % BigInt.from(defined.length)).toInt()];
    instrs.add(IIRInstr(
        op: 'call_builtin',
        dest: reg,
        srcs: [OpVar(names[k % names.length]), OpVar(a), OpVar(b)],
        typeHint: 'any'));
    defined.add(reg);
  }
  instrs.add(IIRInstr(op: 'ret', srcs: [OpVar(defined.last)], typeHint: 'any'));
  final main = IIRFunction(
      name: 'main', params: [], returnType: 'any', instructions: instrs);
  final m = IIRModule(name: 'prop', language: 'wolfram');
  m.functions.add(main);
  m.entryPoint = 'main';
  return m;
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
          BigInt.from(5601),
          PbtOptions(numTests: 300, seed: BigInt.from(5601)),
          (rng) => gen.sample(rng),
          (t) {
            final m = _validModule(t.$1, t.$2);
            return run(m).asInt() == run(m).asInt();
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
          BigInt.from(5602),
          PbtOptions(numTests: 300, seed: BigInt.from(5602)),
          (rng) => gen.sample(rng),
          (t) {
            final m = _validModule(t.$1, t.$2);
            final k = m.functions.single.instructions.length;
            final atK = runWithBudget(m, k).asInt();
            if (atK != run(m).asInt()) {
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
          BigInt.from(5603),
          PbtOptions(numTests: 500, seed: BigInt.from(5603)),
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
  });
}

/// Build a one-function module (fuzz/prop-local helper shape).
IIRModule moduleOf(List<IIRInstr> instrs) {
  final main = IIRFunction(
      name: 'main', params: [], returnType: 'any', instructions: instrs);
  final m = IIRModule(name: 'prop', language: 'wolfram');
  m.functions.add(main);
  m.entryPoint = 'main';
  return m;
}
