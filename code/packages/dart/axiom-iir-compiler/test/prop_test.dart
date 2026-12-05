/// Property tests for `coding_adventures_axiom_iir_compiler`,
/// using the in-lane `pbt` package: source determinism, emission
/// validity, and literal boundary behavior — all with fixed seeds.
library;

import 'package:coding_adventures_axiom_iir_compiler/axiom_iir_compiler.dart';
import 'package:coding_adventures_axiom_vm/axiom_vm.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<BigInt> _smallInt() => Gen.integer(BigInt.from(-500), BigInt.from(500));

/// A flat arithmetic chain over small ints (`+`, `-`, `*` only, so
/// compilation never rejects for exactness).
String _chain(List<BigInt> consts, List<BigInt> ops) {
  final buf = StringBuffer('${consts.first}');
  const names = ['+', '-', '*'];
  for (var k = 0; k < ops.length; k++) {
    buf.write(' ${names[(ops[k] % BigInt.from(3)).toInt()]} ');
    buf.write('${consts[(k + 1) % consts.length]}');
  }
  return buf.toString();
}

String _outcome(String source) {
  try {
    final v = run(compileSource(source, 'prop'));
    return 'ok:${v.asInt()}';
  } on AxiomIirError catch (e) {
    return 'errC:${e.message}';
  } on VmError catch (e) {
    return 'errR:$e';
  }
}

void main() {
  group('properties', () {
    test('evaluation is deterministic', () {
      final gen = Gen.tuple2(
        Gen.list(1, 4, _smallInt()),
        Gen.list(0, 3, Gen.integer(BigInt.zero, BigInt.from(100))),
      );
      _check(
        'determinism',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(4701),
          PbtOptions(numTests: 300, seed: BigInt.from(4701)),
          (rng) => gen.sample(rng),
          (t) {
            final source = _chain(t.$1, t.$2);
            return _outcome(source) == _outcome(source);
          },
        ),
      );
    });

    test('every emission validates', () {
      final gen = Gen.tuple2(
        Gen.list(1, 4, _smallInt()),
        Gen.list(0, 3, Gen.integer(BigInt.zero, BigInt.from(100))),
      );
      _check(
        'emission validity',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(4702),
          PbtOptions(numTests: 300, seed: BigInt.from(4702)),
          (rng) => gen.sample(rng),
          (t) {
            final module = compileSource(_chain(t.$1, t.$2), 'prop');
            return module.validate().isEmpty &&
                module.entryPoint == 'main' &&
                module.functions.single.name == 'main';
          },
        ),
      );
    });

    test('literals round-trip at the box boundary', () {
      const min = -(1 << 60);
      const max = (1 << 60) - 1;
      final gen = Gen.oneOf([
        for (final n in [
          min - 2,
          min - 1,
          min,
          min + 1,
          -1,
          0,
          1,
          max - 1,
          max,
          max + 1,
          max + 2
        ])
          Gen.constant(BigInt.from(n)),
      ]);
      _check(
        'literal boundary',
        checkProperty<BigInt>(
          BigInt.from(4703),
          PbtOptions(numTests: 300, seed: BigInt.from(4703)),
          (rng) => gen.sample(rng),
          (n) {
            final module = compileSource('${n.toInt()}', 'prop');
            final v = n.toInt();
            if (v >= min + 1 && v <= max) {
              return run(module).asInt() == v;
            }
            // min itself needs a positive 2^60 inner const (negation
            // is unary minus over a positive literal), and the rest
            // are directly out of range: the const emits fine but
            // the VM refuses it — exactly like the reference.
            try {
              run(module);
              return false;
            } on IntegerOutOfRange {
              return true;
            }
          },
        ),
      );
    });
  });
}
