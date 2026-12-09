/// Property tests for `coding_adventures_wolfram_iir_compiler`,
/// using the in-lane `pbt` package: worksheet determinism, emission
/// validity, literal boundary behavior, and assignment threading
/// against a BigInt model — all with fixed seeds.
library;

import 'package:coding_adventures_wolfram_iir_compiler/wolfram_iir_compiler.dart';
import 'package:coding_adventures_wolfram_vm/wolfram_vm.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<BigInt> _smallInt() => Gen.integer(BigInt.from(-9), BigInt.from(9));

Gen<BigInt> _dice() => Gen.integer(BigInt.zero, BigInt.from(100));

/// Deterministic worksheet builder over flat random data: 1..3
/// `+`/`-`/`*` assignment statements threading `a`/`b`/`c` (each
/// expression references only already-bound variables, so nothing
/// stays symbolic), then a final expression. Division is excluded so
/// compilation never rejects for exactness.
class _Builder {
  _Builder(this.consts, this.ops, this.picks);

  final List<BigInt> consts;
  final List<BigInt> ops;
  final List<BigInt> picks;
  int _ci = 0;
  int _oi = 0;
  int _pi = 0;
  final List<String> bound = [];

  int _next(List<BigInt> xs, int mod, String which) {
    final int cursor;
    switch (which) {
      case 'c':
        cursor = _ci++;
      case 'o':
        cursor = _oi++;
      default:
        cursor = _pi++;
    }
    return (xs[cursor % xs.length] % BigInt.from(mod)).toInt();
  }

  (String, BigInt) term(Map<String, BigInt> env) {
    final v = consts[_ci % consts.length].toInt();
    _ci++;
    if (bound.isNotEmpty && _next(picks, 2, 'p') == 0) {
      final name = bound[_next(picks, bound.length, 'p')];
      return (name, env[name]!);
    }
    return ('$v', BigInt.from(v));
  }

  (String, BigInt) expr(Map<String, BigInt> env) {
    final nTerms = 1 + _next(ops, 2, 'o');
    final texts = <String>[];
    final values = <BigInt>[];
    final opNames = <String>[];
    for (var k = 0; k < nTerms; k++) {
      if (k > 0) {
        opNames.add(['+', '-', '*'][_next(ops, 3, 'o')]);
      }
      final t = term(env);
      texts.add(t.$1);
      values.add(t.$2);
    }
    final buf = StringBuffer(texts.first);
    for (var k = 1; k < texts.length; k++) {
      buf.write(' ${opNames[k - 1]} ${texts[k]}');
    }
    return (buf.toString(), _eval(values, opNames));
  }

  /// Left-associative `+`/`-` over tighter `*`, matching the grammar.
  static BigInt _eval(List<BigInt> values, List<String> ops) {
    final vs = values.toList();
    final os = ops.toList();
    var i = 0;
    while (i < os.length) {
      if (os[i] == '*') {
        vs[i] = vs[i] * vs[i + 1];
        vs.removeAt(i + 1);
        os.removeAt(i);
      } else {
        i++;
      }
    }
    var acc = vs.first;
    for (var k = 0; k < os.length; k++) {
      acc = os[k] == '+' ? acc + vs[k + 1] : acc - vs[k + 1];
    }
    return acc;
  }

  (String, BigInt) worksheet() {
    final env = <String, BigInt>{};
    final buf = StringBuffer();
    const vars = ['a', 'b', 'c'];
    final nAssign = 1 + _next(ops, 3, 'o');
    for (var s = 0; s < nAssign; s++) {
      final v = vars[s % vars.length];
      final e = expr(env);
      buf.write('$v = ${e.$1}\n');
      env[v] = e.$2;
      if (!bound.contains(v)) {
        bound.add(v);
      }
    }
    final last = expr(env);
    buf.write('${last.$1}\n');
    return (buf.toString(), last.$2);
  }
}

String _worksheet(List<BigInt> consts, List<BigInt> ops, List<BigInt> picks) =>
    _Builder(consts, ops, picks).worksheet().$1;

String _outcome(String source) {
  try {
    final v = run(compileSource(source, 'prop'));
    return 'ok:${v.asInt()}';
  } on WolframIirError catch (e) {
    return 'errC:${e.message}';
  } on VmError catch (e) {
    return 'errR:$e';
  }
}

void main() {
  group('properties', () {
    test('evaluation is deterministic', () {
      final gen = Gen.tuple3(
        Gen.list(4, 10, _smallInt()),
        Gen.list(4, 12, _dice()),
        Gen.list(4, 10, _dice()),
      );
      _check(
        'determinism',
        checkProperty<(List<BigInt>, List<BigInt>, List<BigInt>)>(
          BigInt.from(5701),
          PbtOptions(numTests: 300, seed: BigInt.from(5701)),
          (rng) => gen.sample(rng),
          (t) {
            final source = _worksheet(t.$1, t.$2, t.$3);
            return _outcome(source) == _outcome(source);
          },
        ),
      );
    });

    test('every emission validates', () {
      final gen = Gen.tuple3(
        Gen.list(4, 10, _smallInt()),
        Gen.list(4, 12, _dice()),
        Gen.list(4, 10, _dice()),
      );
      _check(
        'emission validity',
        checkProperty<(List<BigInt>, List<BigInt>, List<BigInt>)>(
          BigInt.from(5702),
          PbtOptions(numTests: 300, seed: BigInt.from(5702)),
          (rng) => gen.sample(rng),
          (t) {
            final module = compileSource(_worksheet(t.$1, t.$2, t.$3), 'prop');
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
      const i64max = (1 << 63) - 1;
      // Beyond-i64 values are spelled as BigInt literals: Dart
      // `int` constants wrap silently on overflow, so `i64max + 1`
      // would not even denote the intended value.
      final gen = Gen.oneOf([
        for (final n in [
          BigInt.from(min - 2),
          BigInt.from(min - 1),
          BigInt.from(min),
          BigInt.from(min + 1),
          BigInt.from(-1),
          BigInt.zero,
          BigInt.one,
          BigInt.from(max - 1),
          BigInt.from(max),
          BigInt.from(max + 1),
          BigInt.from(max + 2),
          BigInt.one << 62,
          -(BigInt.one << 62),
          BigInt.from(i64max),
          BigInt.parse('9223372036854775808'),
          BigInt.parse('-9223372036854775809'),
        ])
          Gen.constant(n),
      ]);
      _check(
        'literal boundary',
        checkProperty<BigInt>(
          BigInt.from(5703),
          PbtOptions(numTests: 300, seed: BigInt.from(5703)),
          (rng) => gen.sample(rng),
          (n) {
            if (n < BigInt.from(-(1 << 63)) || n > BigInt.from(i64max)) {
              // Outside i64: the compiler itself rejects.
              try {
                compileSource('$n\n', 'prop');
                return false;
              } on WolframIirError catch (e) {
                return e.message.contains('too large');
              }
            }
            final v = n.toInt();
            final module = compileSource('$v\n', 'prop');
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

    test('worksheet threading matches a BigInt model', () {
      final gen = Gen.tuple3(
        Gen.list(4, 10, _smallInt()),
        Gen.list(4, 12, _dice()),
        Gen.list(4, 10, _dice()),
      );
      _check(
        'threading model',
        checkProperty<(List<BigInt>, List<BigInt>, List<BigInt>)>(
          BigInt.from(5704),
          PbtOptions(numTests: 300, seed: BigInt.from(5704)),
          (rng) => gen.sample(rng),
          (t) {
            final built = _Builder(t.$1, t.$2, t.$3).worksheet();
            final got = run(compileSource(built.$1, 'prop')).asInt();
            return got == built.$2.toInt();
          },
        ),
      );
    });
  });
}
