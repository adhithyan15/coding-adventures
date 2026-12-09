/// Property tests for `coding_adventures_mccarthy_lisp_iir_compiler`,
/// using the in-lane `pbt` package: compilation determinism,
/// emission validity, evaluation determinism, and quoted-data
/// round-trips — all with fixed seeds.
library;

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_dynval_runtime/src/builtins.dart' as builtins;
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:coding_adventures_mccarthy_lisp_iir_compiler/mccarthy_lisp_iir_compiler.dart';
import 'package:coding_adventures_mccarthy_lisp_vm/mccarthy_lisp_vm.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

String _dumpOperand(Operand op) {
  if (op is OpVar) {
    return 'Var(${op.name})';
  }
  if (op is OpInt) {
    return 'Int(${op.value})';
  }
  if (op is OpBool) {
    return 'Bool(${op.value})';
  }
  if (op is OpFloat) {
    return 'Float(${op.value})';
  }
  if (op is OpStr) {
    return 'Str(${op.value})';
  }
  return 'Bytes(${(op as OpBytes).bytes})';
}

String _dumpModule(IIRModule m) {
  final buf = StringBuffer('${m.name}|${m.language}|${m.entryPoint};');
  for (final f in m.functions) {
    buf.write('${f.name}(${f.params.map((p) => '${p.$1}:${p.$2}').join(',')})'
        '[${f.instructions.map((i) => '${i.op}|${i.dest}|'
            '${i.srcs.map(_dumpOperand).join(',')}|'
            '${i.typeHint}|${i.mayAlloc}').join(';')}];');
  }
  return buf.toString();
}

String _shape(LispyValue v, [int depth = 0]) {
  if (depth > 24) {
    return '(truncated)';
  }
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
  if (isCons(v)) {
    return '(${_shape(builtins.car([v]), depth + 1)} . '
        '${_shape(builtins.cdr([v]), depth + 1)})';
  }
  return 'heap';
}

String _outcome(String source) {
  try {
    return 'ok:${_shape(run(compileSource(source, 'prop')))}';
  } on CompileError catch (e) {
    return 'errC:${e.message}';
  } on VmError catch (e) {
    return 'errR:$e';
  }
}

const _syms = ['A', 'B', 'C', 'X', 'FOO'];

/// A random small program: quoted data, primitive calls over it,
/// a COND, and a direct lambda application.
String _program(List<BigInt> picks, List<BigInt> consts) {
  var pi = 0;
  var ci = 0;
  int pick(int mod) =>
      (picks[(pi++) % picks.length] % BigInt.from(mod)).toInt();
  int num() => consts[(ci++) % consts.length].toInt();
  String sym() => _syms[pick(_syms.length)];
  String datum(int depth) {
    final r = pick(depth > 2 ? 2 : 4);
    if (r == 0) {
      return '${num()}';
    }
    if (r == 1) {
      return sym();
    }
    final n = pick(3);
    return '(${List.generate(n, (_) => datum(depth + 1)).join(' ')})';
  }

  final parts = <String>[];
  final nForms = 1 + pick(2);
  for (var f = 0; f < nForms; f++) {
    switch (pick(5)) {
      case 0:
        parts.add("'${datum(0)}");
      case 1:
        parts.add('(CAR \'(${datum(0)}))');
      case 2:
        parts.add('(CONS \'${datum(0)} \'${datum(0)})');
      case 3:
        parts.add(
            '(COND ((ATOM \'${datum(0)}) \'${datum(0)}) (\'T \'${datum(0)}))');
      default:
        parts.add('((LAMBDA (X) (CONS X X)) \'${datum(0)})');
    }
  }
  return parts.join(' ');
}

/// A random s-expression datum rendered both as source and as its
/// expected dotted-pair text.
(String, String) _datum(List<BigInt> picks, List<BigInt> consts) {
  var pi = 0;
  var ci = 0;
  int pick(int mod) =>
      (picks[(pi++) % picks.length] % BigInt.from(mod)).toInt();
  int num() => consts[(ci++) % consts.length].toInt();
  String sym() => ['A', 'B', 'C'][pick(3)];
  (String, String) gen(int depth) {
    final r = pick(depth > 2 ? 2 : 3);
    if (r == 0) {
      final v = '${num()}';
      return (v, v);
    }
    if (r == 1) {
      final v = sym();
      return (v, v);
    }
    final n = pick(3);
    final kids = [for (var i = 0; i < n; i++) gen(depth + 1)];
    final src = '(${kids.map((k) => k.$1).join(' ')})';
    var text = 'NIL';
    for (final k in kids.reversed) {
      text = '(${k.$2} . $text)';
    }
    return (src, text);
  }

  return gen(0);
}

String _show(LispyValue v) {
  if (v.isNil()) {
    return 'NIL';
  }
  final s = v.asSymbol();
  if (s != null) {
    return nameOf(s)!;
  }
  final n = v.asInt();
  if (n != null) {
    return n.toString();
  }
  return '(${_show(builtins.car([v]))} . ${_show(builtins.cdr([v]))})';
}

void main() {
  group('properties', () {
    test('compilation is deterministic', () {
      final gen = Gen.tuple2(
        Gen.list(4, 12, Gen.integer(BigInt.zero, BigInt.from(100))),
        Gen.list(2, 6, Gen.integer(BigInt.from(-99), BigInt.from(99))),
      );
      _check(
        'compile determinism',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(6001),
          PbtOptions(numTests: 200, seed: BigInt.from(6001)),
          (rng) => gen.sample(rng),
          (t) {
            final source = _program(t.$1, t.$2);
            return _dumpModule(compileSource(source, 'prop')) ==
                _dumpModule(compileSource(source, 'prop'));
          },
        ),
      );
    });

    test('every emission validates', () {
      final gen = Gen.tuple2(
        Gen.list(4, 12, Gen.integer(BigInt.zero, BigInt.from(100))),
        Gen.list(2, 6, Gen.integer(BigInt.from(-99), BigInt.from(99))),
      );
      _check(
        'emission validity',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(6002),
          PbtOptions(numTests: 200, seed: BigInt.from(6002)),
          (rng) => gen.sample(rng),
          (t) {
            final module = compileSource(_program(t.$1, t.$2), 'prop');
            return module.validate().isEmpty &&
                module.entryPoint == 'main' &&
                module.functions.last.name == 'main';
          },
        ),
      );
    });

    test('evaluation is deterministic', () {
      final gen = Gen.tuple2(
        Gen.list(4, 12, Gen.integer(BigInt.zero, BigInt.from(100))),
        Gen.list(2, 6, Gen.integer(BigInt.from(-99), BigInt.from(99))),
      );
      _check(
        'evaluation determinism',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(6003),
          PbtOptions(numTests: 200, seed: BigInt.from(6003)),
          (rng) => gen.sample(rng),
          (t) {
            final source = _program(t.$1, t.$2);
            return _outcome(source) == _outcome(source);
          },
        ),
      );
    });

    test('quoted data round-trips structurally', () {
      final gen = Gen.tuple2(
        Gen.list(4, 12, Gen.integer(BigInt.zero, BigInt.from(100))),
        Gen.list(2, 6, Gen.integer(BigInt.from(-99), BigInt.from(99))),
      );
      _check(
        'quote round-trip',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(6004),
          PbtOptions(numTests: 300, seed: BigInt.from(6004)),
          (rng) => gen.sample(rng),
          (t) {
            final built = _datum(t.$1, t.$2);
            final got = run(compileSource("'${built.$1}", 'prop'));
            return _show(got) == built.$2;
          },
        ),
      );
    });
  });
}
