/// Mirrors of the reference `constraint-vm` QF_BV integration tests.
///
/// `.smt2` problems (vendored in `test/qfbv/`) are read by the
/// in-lane `smt-lib-format`, executed by [Vm], and decided by the
/// engine's BV tactic. The tactic only reports UNSAT after
/// `drat-check` accepts its proof; this file adds checks sharing no
/// code with the blaster, the encoder, or the solver: SAT models are
/// plugged into a concrete evaluator (plain [BigInt] arithmetic)
/// and every in-scope assertion must come out true, and small UNSATs
/// are confirmed by brute force.
library;

import 'dart:io';

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_engine/constraint_engine.dart'
    as eng;
import 'package:coding_adventures_constraint_instructions/constraint_instructions.dart'
    as ins;
import 'package:coding_adventures_constraint_vm/constraint_vm.dart';
import 'package:coding_adventures_smt_lib_format/smt_lib_format.dart' as smt;
import 'package:test/test.dart';

// ---------------------------------------------------------------------------
// The concrete evaluator: SMT-LIB QF_BV semantics on BigInt.
// ---------------------------------------------------------------------------

sealed class _C {
  const _C();
}

final class _B extends _C {
  const _B(this.value);

  final bool value;

  @override
  bool operator ==(Object other) => other is _B && other.value == value;

  @override
  int get hashCode => value.hashCode;
}

final class _V extends _C {
  const _V(this.width, this.value);

  final int width;
  final BigInt value;

  @override
  bool operator ==(Object other) =>
      other is _V && other.width == width && other.value == value;

  @override
  int get hashCode => Object.hash(width, value);
}

BigInt _mask(int w) => w >= 128
    ? (BigInt.one << 128) - BigInt.one
    : (BigInt.one << w) - BigInt.one;

BigInt _signed(BigInt x, int w) {
  if ((x >> (w - 1)) & BigInt.one == BigInt.one) {
    return x - (BigInt.one << w);
  }
  return x;
}

_C _eval(core.Predicate p, Map<String, _C> env) {
  (int, BigInt) bv(core.Predicate q) {
    final c = _eval(q, env);
    if (c is _V) {
      return (c.width, c.value);
    }
    throw StateError('expected a bit-vector: $q');
  }

  bool b(core.Predicate q) {
    final c = _eval(q, env);
    if (c is _B) {
      return c.value;
    }
    throw StateError('expected a Boolean: $q');
  }

  if (p is core.PBool) {
    return _B(p.value);
  } else if (p is core.PVar && p.name.startsWith('#b')) {
    final n = p.name;
    return _V(n.length - 2, BigInt.parse(n.substring(2), radix: 2));
  } else if (p is core.PVar && p.name.startsWith('#x')) {
    final n = p.name;
    return _V(4 * (n.length - 2), BigInt.parse(n.substring(2), radix: 16));
  } else if (p is core.PVar) {
    final c = env[p.name];
    if (c == null) {
      throw StateError('unbound variable: ${p.name}');
    }
    return c;
  } else if (p is core.PNot) {
    return _B(!b(p.inner));
  } else if (p is core.PAnd) {
    return _B(p.parts.every(b));
  } else if (p is core.POr) {
    return _B(p.parts.any(b));
  } else if (p is core.PImplies) {
    return _B(!b(p.a) || b(p.b));
  } else if (p is core.PIff) {
    return _B(b(p.a) == b(p.b));
  } else if (p is core.PEq) {
    return _B(_eval(p.a, env) == _eval(p.b, env));
  } else if (p is core.PNEq) {
    return _B(_eval(p.a, env) != _eval(p.b, env));
  } else if (p is core.PIte) {
    return b(p.c) ? _eval(p.t, env) : _eval(p.e, env);
  } else if (p is core.PApply && p.f == '_') {
    final a0 = p.args[0];
    final a1 = p.args[1];
    if (a0 is core.PVar && a1 is core.PInt) {
      return _V(a1.value.toInt(), BigInt.parse(a0.name.substring(2)));
    }
    throw StateError('bad indexed literal');
  } else if (p is core.PApply) {
    final (w, x) = bv(p.args[0]);
    final m = _mask(w);
    final rest = [for (var i = 1; i < p.args.length; i++) bv(p.args[i]).$2];
    _C fold(BigInt Function(BigInt, BigInt) op) =>
        _V(w, rest.fold(x, (acc, y) => op(acc, y) & m));
    final y = rest.isEmpty ? BigInt.zero : rest.first;
    int? shift(BigInt v) => v < BigInt.from(w) ? v.toInt() : null;
    switch (p.f) {
      case 'bvnot':
        return _V(w, ~x & m);
      case 'bvneg':
        return _V(w, -x & m);
      case 'bvand':
        return fold((a, b2) => a & b2);
      case 'bvor':
        return fold((a, b2) => a | b2);
      case 'bvxor':
        return fold((a, b2) => a ^ b2);
      case 'bvadd':
        return fold((a, b2) => a + b2);
      case 'bvsub':
        return fold((a, b2) => a - b2);
      case 'bvmul':
        return fold((a, b2) => a * b2);
      case 'bvshl':
        final k = shift(y);
        return _V(w, k == null ? BigInt.zero : (x << k) & m);
      case 'bvlshr':
        final k = shift(y);
        return _V(w, k == null ? BigInt.zero : x >> k);
      case 'bvashr':
        final k = shift(y) ?? (w - 1);
        return _V(w, (_signed(x, w) >> k) & m);
      case 'bvult':
        return _B(x < y);
      case 'bvule':
        return _B(x <= y);
      case 'bvugt':
        return _B(x > y);
      case 'bvuge':
        return _B(x >= y);
      case 'bvslt':
        return _B(_signed(x, w) < _signed(y, w));
      case 'bvsle':
        return _B(_signed(x, w) <= _signed(y, w));
      case 'bvsgt':
        return _B(_signed(x, w) > _signed(y, w));
      case 'bvsge':
        return _B(_signed(x, w) >= _signed(y, w));
      default:
        throw StateError('evaluator: unknown ${p.f}');
    }
  } else {
    throw StateError('evaluator: unsupported $p');
  }
}

// ---------------------------------------------------------------------------
// Replaying a program and checking every answer.
// ---------------------------------------------------------------------------

/// Run [program], check each answer against the oracles, and return
/// the answers as "sat"/"unsat".
List<String> _runAndVerify(String name, ins.Program program) {
  final answers = Vm().execute(program).satResults;
  // Replay the commands to know the declarations and assertions in
  // scope at each check-sat.
  final decls = <(String, core.Sort)>[];
  final asserts = <core.Predicate>[];
  final scopes = <(int, int)>[];
  final verdicts = <String>[];
  var next = 0;
  for (final instr in program.instructions()) {
    if (instr is ins.DeclareVar) {
      decls.removeWhere((d) => d.$1 == instr.name); // redeclaration replaces
      decls.add((instr.name, instr.sort));
    } else if (instr is ins.Assert) {
      asserts.add(instr.pred);
    } else if (instr is ins.PushScope) {
      scopes.add((decls.length, asserts.length));
    } else if (instr is ins.PopScope) {
      final (d, a) = scopes.removeLast();
      decls.length = d;
      asserts.length = a;
    } else if (instr is ins.CheckSat) {
      final answer = answers[next++];
      if (answer is eng.Sat) {
        final model = answer.value;
        final env = <String, _C>{};
        for (final (n, s) in decls) {
          final v = model.get(n);
          if (v == null) {
            fail('$name: every declared variable has a value ($n missing)');
          }
          if (s is core.SortBool && v is eng.ValueBool) {
            env[n] = _B(v.value);
          } else if (s is core.SortBitVec && v is eng.ValueBitVec) {
            env[n] = _V(s.width, v.asBvU128()!);
          } else {
            fail('$name: model sort mismatch ($s vs $v)');
          }
        }
        for (final a in asserts) {
          expect(
            _eval(a, env),
            equals(const _B(true)),
            reason: '$name: model violates $a',
          );
        }
        verdicts.add('sat');
      } else if (answer is eng.Unsat) {
        final found = _bruteForce(decls, asserts);
        if (found != null) {
          fail('$name: UNSAT, but brute force found $found');
        }
        verdicts.add('unsat');
      } else if (answer is eng.Unknown) {
        fail('$name: Unknown: ${answer.reason}');
      }
    }
  }
  return verdicts;
}

/// Search every assignment when the declarations total ≤ 16 bits.
/// Returns a model if one exists; null if none does or the space is
/// too big.
Map<String, _C>? _bruteForce(
  List<(String, core.Sort)> decls,
  List<core.Predicate> asserts,
) {
  final widths = <int>[];
  for (final (_, s) in decls) {
    if (s is core.SortBool) {
      widths.add(1);
    } else if (s is core.SortBitVec) {
      widths.add(s.width);
    } else {
      throw StateError('unreachable sort in brute force');
    }
  }
  final total = widths.fold(0, (a, b) => a + b);
  if (total > 16) {
    return null;
  }
  final count = BigInt.one << total;
  for (var bits = BigInt.zero; bits < count; bits += BigInt.one) {
    final env = <String, _C>{};
    var off = 0;
    for (var i = 0; i < decls.length; i++) {
      final w = widths[i];
      final v = (bits >> off) & _mask(w);
      off += w;
      env[decls[i].$1] = decls[i].$2 is core.SortBool
          ? _B(v == BigInt.one)
          : _V(w, v);
    }
    if (asserts.every((a) => _eval(a, env) == const _B(true))) {
      return env;
    }
  }
  return null;
}

void main() {
  group('corpus', () {
    test('corpus answers match expectations and are verified', () {
      final dir = Directory('test/qfbv');
      final files = dir.listSync().whereType<File>().toList()
        ..sort((a, b) => a.path.compareTo(b.path));
      var sat = 0;
      var unsat = 0;
      for (final path in files) {
        final text = path.readAsStringSync();
        final name = path.uri.pathSegments.last;
        final expectLine = text
            .split('\n')
            .firstWhere(
              (l) => l.startsWith('; expect:'),
              orElse: () => fail('$name: no `; expect:` line'),
            );
        final expected = expectLine
            .substring('; expect:'.length)
            .split(RegExp(r'\s+'))
            .where((w) => w.isNotEmpty)
            .toList();
        final program = smt.read(text);
        final got = _runAndVerify(name, program);
        expect(got, equals(expected), reason: name);
        sat += got.where((v) => v == 'sat').length;
        unsat += got.where((v) => v == 'unsat').length;
      }
      expect(
        files.length >= 15 && sat >= 8 && unsat >= 12,
        isTrue,
        reason: '${files.length} files, $sat sat, $unsat unsat',
      );
    });
  });

  group('random problems', () {
    test('random problems agree with brute force', () {
      final rng = _Rng(BigInt.parse('B17B1A57E55', radix: 16));
      const vars = ['x', 'y', 'z'];
      var sat = 0;
      var unsat = 0;
      for (var round = 0; round < 400; round++) {
        final w = 1 + rng.below(4);
        final buf = StringBuffer('(set-logic QF_BV)\n');
        for (final v in vars) {
          buf.write('(declare-const $v (_ BitVec $w))\n');
        }
        for (var i = 0; i < 1 + rng.below(3); i++) {
          buf.write('(assert ${_randomBool(rng, w, vars, 2)})\n');
        }
        buf.write('(check-sat)\n');
        final text = buf.toString();
        final program = smt.read(text);
        // _runAndVerify checks models by evaluation and UNSAT by DRAT
        // and brute force (3 × 4 bits ≤ 16).
        for (final v in _runAndVerify('round $round:\n$text', program)) {
          if (v == 'sat') {
            sat += 1;
          } else {
            unsat += 1;
          }
        }
      }
      expect(sat > 50 && unsat > 50, isTrue, reason: 'sat=$sat unsat=$unsat');
    });
  });

  group('refusals', () {
    test('unsupported input is refused not guessed', () {
      const d = '(declare-const x (_ BitVec 4))(declare-const p Bool)';
      _refuse(
        '(declare-const x (_ BitVec 0))(assert true)',
        'not yet supported',
      );
      _refuse(
        '(declare-const x (_ BitVec 513))(assert true)',
        'not yet supported',
      );
      _refuse(
        '(declare-const x (_ BitVec 4))(declare-const n Int)(assert true)',
        'BitVec mixed with Int',
      );
      _refuse('$d(assert x)', 'bit-vector where a Boolean');
      _refuse('$d(assert (bvult p x))', 'Boolean where a bit-vector');
      _refuse('$d(assert (= x p))', 'different sorts');
      _refuse('$d(assert (= x #b101))', 'different sorts or widths');
      _refuse('$d(assert (= x (ite p x #b101)))', '`ite` arms');
      _refuse('$d(assert (= x (bvadd x #b101)))', '`bvadd` on widths 4 and 3');
      _refuse('$d(assert (bvult x #b101))', '`bvult` on widths');
      _refuse('$d(assert (bvult x))', 'takes 2 arguments');
      _refuse('$d(assert (= x (bvnot x x)))', 'takes 1 argument');
      _refuse('$d(assert (= x (bvadd x)))', 'at least 2');
      _refuse('$d(assert (= x (bvnand x x)))', 'function `bvnand`');
      _refuse('$d(assert (= x y))', 'undeclared `y`');
      _refuse('$d(assert (= x #q1))', 'malformed');
      _refuse('$d(assert (= x (_ bv16 4)))', 'does not fit');
      _refuse('$d(assert (< 1 2))', 'not supported');
    });

    test('division family follows smt lib through the reader', () {
      String answer(String text) {
        final program = smt.read(
          '(declare-const x (_ BitVec 4))$text(check-sat)',
        );
        final results = Vm().execute(program).satResults;
        expect(results.length, equals(1));
        final r = results[0];
        if (r.isSat()) {
          return 'sat';
        } else if (r.isUnsat()) {
          return 'unsat';
        }
        fail('$text: $r');
      }

      // x / 0 = all ones, x urem 0 = x, for every x (the negation is UNSAT).
      expect(answer('(assert (distinct (bvudiv x #x0) #xf))'), equals('unsat'));
      expect(answer('(assert (distinct (bvurem x #x0) x))'), equals('unsat'));
      // -7 smod 3 = 2 but -7 srem 3 = -1; 7 smod -3 = -2 but 7 srem -3 = 1.
      expect(
        answer('(assert (and (= x #b1001) (= (bvsmod x #x3) #x2)))'),
        equals('sat'),
      );
      expect(
        answer('(assert (and (= x #b1001) (= (bvsrem x #x3) #xf)))'),
        equals('sat'),
      );
      expect(
        answer('(assert (and (= x #x7) (= (bvsmod x #xd) #xe)))'),
        equals('sat'),
      );
      expect(
        answer('(assert (and (= x #x7) (= (bvsrem x #xd) #x1)))'),
        equals('sat'),
      );
      expect(
        answer('(assert (and (= x #b1001) (= (bvsmod x #x3) #xf)))'),
        equals('unsat'),
      );
      // MIN sdiv -1 = MIN (overflow wraps).
      expect(
        answer('(assert (and (= x #x8) (distinct (bvsdiv x #xf) #x8)))'),
        equals('unsat'),
      );
    });

    test('a huge unused declaration is refused without allocating', () {
      // No assertions: the engine's trivial-model fast path must not
      // build a four-billion-bit value.
      final program = smt.read(
        '(declare-const x (_ BitVec 4000000000))(check-sat)',
      );
      final out = Vm().execute(program);
      final model = out.satResults[0].model();
      expect(model, isNotNull, reason: 'an empty conjunction is SAT');
      expect(model!.get('x'), isNull);
    });

    test('boolean connectives', () {
      // Boolean `=`, Boolean `ite` and constants, through the reader.
      const text =
          '(set-logic QF_BV)(declare-const p Bool)(declare-const q Bool)(declare-const c Bool)'
          '(assert (= p (ite c q true)))(assert (not p))(assert (or false c))(check-sat)';
      final program = smt.read(text);
      expect(_runAndVerify('bool connectives', program), equals(['sat']));
      // `Iff` never comes from the SMT-LIB reader (it reads `=`), so build it.
      core.Predicate v(String n) => core.PVar(n);
      final iff = core.PIff(v('p'), core.PNot(v('p')));
      final program2 = ins.Program.unchecked([
        const ins.SetLogic(logic: core.Logic.QF_BV),
        const ins.DeclareVar(name: 'p', sort: core.SortBool()),
        ins.Assert(pred: iff),
        const ins.CheckSat(),
      ]);
      expect(_runAndVerify('p iff not p', program2), equals(['unsat']));
    });

    test('reset and redeclaration', () {
      const text =
          '(declare-const x (_ BitVec 2))(assert (= x #b11))(check-sat)'
          '(reset)(declare-const x Bool)(assert (not x))(check-sat)'
          '(push 1)(declare-const y (_ BitVec 3))(assert (= y #b101))(check-sat)(pop 1)(check-sat)';
      final program = smt.read(text);
      final results = Vm().execute(program).satResults;
      eng.Value value(int i, String n) => results[i].model()!.get(n)!;
      expect(value(0, 'x').asBvU128(), equals(BigInt.from(3)));
      expect(value(1, 'x'), equals(const eng.ValueBool(false)));
      expect(value(2, 'y').asBvU128(), equals(BigInt.from(5)));
      expect(
        results[3].model()!.get('y'),
        isNull,
        reason: 'y went out of scope',
      );
      expect(const eng.ValueBool(true).asBvU128(), isNull);
      expect(eng.ValueBitVec(bits: List.filled(129, true)).asBvU128(), isNull);
      expect(value(2, 'y').toString(), equals('#b101'));
    });

    test('review regressions are refused', () {
      // A declared variable named like a literal was read as the literal.
      _refuse(
        '(declare-const #b1 (_ BitVec 1))(assert (= #b1 #b0))',
        'reserved for bit-vector literals',
      );
      // Bit-vector syntax with only Int variables declared reached the LIA
      // tactic, which reads what it cannot evaluate as false.
      _refuse(
        '(declare-const n Int)(assert (= n 1))(assert (= (bvadd #b01 #b01) #b10))',
        'BitVec mixed with Int',
      );
      _refuse(
        '(declare-const n Int)(assert (= #b01 #b01))',
        'BitVec mixed with Int',
      );
      _refuse(
        '(declare-const n Int)(assert (= n 1))(assert (not (= #b0001 #x1)))',
        'BitVec mixed with Int',
      );
      // The same LIA flaw without any bit-vectors: an undeclared name.
      _refuse(
        '(declare-const n Int)(assert (= m m))',
        'outside the LIA fragment',
      );
      _refuse(
        '(declare-const n Int)(assert (not (f n)))',
        'outside the LIA fragment',
      );
      _refuse(
        '(declare-const n Int)(declare-const p Bool)(assert (= n p))',
        'outside the LIA fragment',
      );
      // Bit-vector syntax with nothing declared goes to the BV tactic and is
      // decided, not misread.
      final program = smt.read(
        '(assert (= (bvadd #b01 #b01) #b10))(check-sat)',
      );
      expect(_runAndVerify('ground BV', program), equals(['sat']));
    });

    test('bool and int together are decided correctly', () {
      const d = '(declare-const n Int)(declare-const p Bool)';
      const cases = [
        ('(assert (= p true))', true),
        ('(assert (= n 3))(assert (distinct p false))', true),
        ('(assert (= n 3))(assert (= p (> n 0)))', true),
        ('(assert (= n 3))(assert (= (ite p p p) true))', true),
        ('(assert (= n 3))(assert (= p (> n 5)))', false),
      ];
      for (final (body, wantP) in cases) {
        final program = smt.read('$d$body(check-sat)');
        final out = Vm().execute(program);
        final model = out.satResults[0].model();
        expect(model, isNotNull, reason: '$body: ${out.satResults[0]}');
        expect(model!.get('p'), equals(eng.ValueBool(wantP)), reason: body);
      }
      // Arithmetic near the i128 edge once saturated and turned a true
      // comparison false; such literals are now refused outright.
      _refuse(
        '(declare-const n Int)(assert (= n 5))'
            '(assert (> (+ n 170141183460469231731687303715884105727) (+ n 170141183460469231731687303715884105726)))',
        'beyond ±2^62',
      );
      _refuse(
        '(declare-const n Int)(assert (> (* 4611686018427387905 n) 0))',
        'beyond ±2^62',
      );
      // Arithmetic over Booleans is ill-sorted even though `infer_sort`
      // accepts it.
      _refuse(
        '(declare-const n Int)(declare-const p Bool)(declare-const q Bool)(assert (= (+ p q) p))',
        'arithmetic on a Bool',
      );
      _refuse(
        '(declare-const n Int)(declare-const p Bool)(assert (> p n))',
        'arithmetic on a Bool',
      );
    });
  });
}

/// Run [text] and require its single check-sat to be Unknown, with a
/// reason containing [needle].
void _refuse(String text, String needle) {
  final program = smt.read('${text}(check-sat)');
  final results = Vm().execute(program).satResults;
  expect(results.length, equals(1));
  final r = results[0];
  expect(r, isA<eng.Unknown>(), reason: '$text: expected Unknown, got $r');
  expect(
    (r as eng.Unknown).reason,
    contains(needle),
    reason: '$text: reason lacks `$needle`',
  );
}

class _Rng {
  _Rng(BigInt seed) : _s = seed & _mask64;

  static final _mask64 = (BigInt.one << 64) - BigInt.one;

  BigInt _s;

  BigInt next() {
    _s ^= (_s << 13) & _mask64;
    _s ^= _s >> 7;
    _s ^= (_s << 17) & _mask64;
    _s &= _mask64;
    return _s;
  }

  int below(int n) => (next() % BigInt.from(n)).toInt();
}

const _vecOps = [
  'bvadd',
  'bvsub',
  'bvmul',
  'bvand',
  'bvor',
  'bvxor',
  'bvshl',
  'bvlshr',
  'bvashr',
  'bvnot',
  'bvneg',
];
const _cmpOps = [
  'bvult',
  'bvule',
  'bvugt',
  'bvuge',
  'bvslt',
  'bvsle',
  'bvsgt',
  'bvsge',
  '=',
];

String _randomBv(_Rng rng, int w, List<String> vars, int depth) {
  if (depth == 0 || rng.below(3) == 0) {
    if (rng.below(3) == 0) {
      return '(_ bv${rng.next() & _mask(w)} $w)';
    }
    return vars[rng.below(vars.length)];
  }
  final op = _vecOps[rng.below(_vecOps.length)];
  final a = _randomBv(rng, w, vars, depth - 1);
  if (op == 'bvnot' || op == 'bvneg') {
    return '($op $a)';
  }
  final b = _randomBv(rng, w, vars, depth - 1);
  return '($op $a $b)';
}

String _randomBool(_Rng rng, int w, List<String> vars, int depth) {
  final r = rng.below(5);
  if (r == 0 && depth > 0) {
    return '(not ${_randomBool(rng, w, vars, depth - 1)})';
  }
  if (r == 1 && depth > 0) {
    final a = _randomBool(rng, w, vars, depth - 1);
    final b = _randomBool(rng, w, vars, depth - 1);
    return '(${['and', 'or', '=>'][rng.below(3)]} $a $b)';
  }
  final op = _cmpOps[rng.below(_cmpOps.length)];
  final a = _randomBv(rng, w, vars, 2);
  final b = _randomBv(rng, w, vars, 2);
  return '($op $a $b)';
}
