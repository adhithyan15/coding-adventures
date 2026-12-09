/// Property tests for `coding_adventures_maxima_iir_compiler`,
/// using the in-lane `pbt` package: the re-exported entry points
/// behave identically to the macsyma lane's on every generated
/// program — values, rejections, and module shape.
library;

import 'package:coding_adventures_macsyma_iir_compiler/macsyma_iir_compiler.dart'
    as macsyma;
import 'package:coding_adventures_macsyma_vm/macsyma_vm.dart';
import 'package:coding_adventures_maxima_iir_compiler/maxima_iir_compiler.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

String _outcome(String source, {required bool maxima}) {
  try {
    final module = maxima
        ? compileSource(source, 'prop')
        : macsyma.compileSource(source, 'prop');
    final v = run(module);
    return 'ok:${v.asInt()}:${module.functions.single.instructions.length}';
  } on MacsymaIirError catch (e) {
    return 'err:${e.message}@${e.line}:${e.column}';
  } on VmError catch (e) {
    return 'vm:$e';
  }
}

String _worksheet(List<BigInt> consts, List<BigInt> ops) {
  final buf = StringBuffer();
  final names = ['a', 'b', 'c'];
  final nAssign = 1 + (ops[0] % BigInt.from(2)).toInt();
  for (var s = 0; s < nAssign; s++) {
    final v = names[s % names.length];
    final a = consts[(2 * s) % consts.length];
    final b = consts[(2 * s + 1) % consts.length];
    final op =
        ['+', '-', '*'][(ops[(s + 1) % ops.length] % BigInt.from(3)).toInt()];
    buf.write('$v: $a $op $b\$ ');
  }
  final a = consts.last;
  final b = consts.first;
  final op = ['+', '-', '*'][(ops.last % BigInt.from(3)).toInt()];
  buf.write('$a $op $b\$');
  return buf.toString();
}

void main() {
  group('properties', () {
    test('re-export matches macsyma on every program', () {
      final gen = Gen.tuple2(
        Gen.list(2, 5, Gen.integer(BigInt.from(-50), BigInt.from(50))),
        Gen.list(2, 5, Gen.integer(BigInt.zero, BigInt.from(100))),
      );
      _check(
        'equivalence',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(5801),
          PbtOptions(numTests: 300, seed: BigInt.from(5801)),
          (rng) => gen.sample(rng),
          (t) {
            final source = _worksheet(t.$1, t.$2);
            return _outcome(source, maxima: true) ==
                _outcome(source, maxima: false);
          },
        ),
      );
    });
  });
}
