/// Property tests for `coding_adventures_smt_lib_format`, using
/// the in-lane `pbt` package: program round-trips, predicate
/// round-trips, the documented Iff→Eq loss, writer determinism, and
/// push/pop expansion counts — all with fixed seeds.
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_instructions/constraint_instructions.dart'
    as ins;
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_smt_lib_format/smt_lib_format.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

final _minI128 = -(BigInt.one << 127);
final _maxI128 = (BigInt.one << 127) - BigInt.one;
final _minI64 = -(BigInt.one << 63);
final _maxI64 = (BigInt.one << 63) - BigInt.one;

const _nameChars = 'abcXYZ019_!?#\$%&*+-./:<=>?@[]^{|}~';

/// Random short names, hostile-ish (ASCII only: no surrogates).
/// Leading `:` and numeric-like spellings are excluded: program
/// validation accepts them, but they lex back as keywords or number
/// literals, so they cannot round-trip (reference-faithful; the
/// reader side is pinned by unit tests instead).
Gen<String> _name() =>
    Gen.list(0, 8, Gen.integer(BigInt.zero, BigInt.from(_nameChars.length - 1)))
        .map((cs) => cs.map((c) => _nameChars[c.toInt()]).join())
        .filter((s) => !s.startsWith(':') && !_looksNumeric(s));

Gen<core.Sort> _sort(int depth) {
  final atom = Gen.oneOf([
    Gen.constant(const core.SortBool()),
    Gen.constant(const core.SortInt()),
    Gen.constant(const core.SortReal()),
    Gen.integer(BigInt.zero, BigInt.from(64))
        .map((w) => core.SortBitVec(w.toInt())),
    _name().map(core.SortUninterpreted.new),
  ]);
  if (depth <= 0) {
    return atom;
  }
  return Gen.oneOf([
    atom,
    Gen.tuple2(_sort(depth - 1), _sort(depth - 1))
        .map((t) => core.SortArray(idx: t.$1, val: t.$2)),
  ]);
}

Gen<core.Predicate> _pred(int depth) {
  Gen<core.Predicate> atom() => Gen.oneOf([
        Gen.boolean().map(core.PBool.new),
        _name().map(core.PVar.new),
        Gen.integer(_minI128, _maxI128).map(core.PInt.new),
        Gen.tuple2(Gen.integer(BigInt.from(-100), BigInt.from(100)),
                Gen.integer(BigInt.one, BigInt.from(100)))
            .map((t) => core.PReal(core.Rational.of(t.$1, t.$2))),
      ]);
  if (depth <= 0) {
    return atom();
  }
  final sub = _pred(depth - 1);
  final sub2 = Gen.tuple2(sub, sub);
  return Gen.oneOf([
    atom(),
    Gen.list(0, 3, sub).map(core.PAnd.new),
    Gen.list(0, 3, sub).map(core.POr.new),
    sub.map(core.PNot.new),
    sub2.map((t) => core.PImplies(t.$1, t.$2)),
    // No PIff: it reads back as Eq (pinned separately below).
    sub2.map((t) => core.PEq(t.$1, t.$2)),
    sub2.map((t) => core.PNEq(t.$1, t.$2)),
    Gen.list(0, 3, sub).map(core.PAdd.new),
    sub2.map((t) => core.PSub(t.$1, t.$2)),
    Gen.tuple2(Gen.integer(_minI128, _maxI128), sub)
        .map((t) => core.PMul(coef: t.$1, term: t.$2)),
    sub2.map((t) => core.PLe(t.$1, t.$2)),
    sub2.map((t) => core.PLt(t.$1, t.$2)),
    sub2.map((t) => core.PGe(t.$1, t.$2)),
    sub2.map((t) => core.PGt(t.$1, t.$2)),
    Gen.tuple2(sub, sub2).map((t) => core.PIte(t.$1, t.$2.$1, t.$2.$2)),
    Gen.tuple3(_name(), _sort(1), sub)
        .map((t) => core.PForall(variable: t.$1, sort: t.$2, body: t.$3)),
    Gen.tuple3(_name(), _sort(1), sub)
        .map((t) => core.PExists(variable: t.$1, sort: t.$2, body: t.$3)),
    sub2.map((t) => core.PSelect(arr: t.$1, idx: t.$2)),
    Gen.tuple2(sub, sub2)
        .map((t) => core.PStore(arr: t.$1, idx: t.$2.$1, val: t.$2.$2)),
    Gen.tuple2(_name(), Gen.list(0, 2, sub))
        .map((t) => core.PApply(f: t.$1, args: t.$2)),
  ]);
}

/// SetOption keys print bare, so only non-empty, delimiter-free,
/// non-numeric-like keys round-trip.
bool _keyOk(String name) {
  if (name.isEmpty) {
    return false;
  }
  if (_looksNumeric(name)) {
    return false;
  }
  for (final c in name.codeUnits) {
    if (c == 0x20 ||
        c == 0x09 ||
        c == 0x0A ||
        c == 0x0D ||
        c == 0x28 ||
        c == 0x29 ||
        c == 0x3B ||
        c == 0x22) {
      return false;
    }
  }
  return true;
}

bool _looksNumeric(String s) {
  if (s.isEmpty) {
    return false;
  }
  var rest = s;
  final first = s.codeUnitAt(0);
  if (first == 0x2D || first == 0x2B) {
    if (s.length == 1) {
      return false;
    }
    rest = s.substring(1);
  }
  var digits = 0;
  var dots = 0;
  for (var i = 0; i < rest.length; i++) {
    final c = rest.codeUnitAt(i);
    if (c >= 0x30 && c <= 0x39) {
      digits++;
    } else if (c == 0x2E) {
      dots++;
    } else {
      return false;
    }
  }
  // int-like (digits, no dot) or decimal-like (digits both sides).
  if (dots == 0) {
    return digits > 0;
  }
  if (dots > 1) {
    return false;
  }
  final dot = rest.indexOf('.');
  return dot > 0 && dot < rest.length - 1;
}

Gen<ins.OptionValue> _optionValue() => Gen.oneOf([
      Gen.boolean().map(ins.OptionBool.new),
      Gen.integer(_minI64, _maxI64).map((n) => ins.OptionInt(n.toInt())),
      _name().map(ins.OptionStr.new),
    ]);

Gen<ins.ConstraintInstr> _instr() => Gen.oneOf([
      Gen.tuple2(_name(), _sort(1))
          .map((t) => ins.DeclareVar(name: t.$1, sort: t.$2)),
      // Non-empty arg sorts: a nullary declare-fun canonicalises
      // to declare-const on round-trip (documented reference corner).
      Gen.tuple3(_name(), Gen.list(1, 3, _sort(0)), _sort(0))
          .map((t) => ins.DeclareFn(name: t.$1, argSorts: t.$2, retSort: t.$3)),
      _pred(2).map((p) => ins.Assert(pred: p)),
      Gen.constant(const ins.CheckSat()),
      Gen.constant(const ins.GetModel()),
      Gen.constant(const ins.GetUnsatCore()),
      Gen.constant(const ins.PushScope()),
      Gen.constant(const ins.PopScope()),
      Gen.constant(const ins.Reset()),
      Gen.integer(BigInt.zero, BigInt.from(6))
          .map((i) => ins.SetLogic(logic: core.Logic.values[i.toInt()])),
      _name().map((m) => ins.Echo(msg: m)),
      Gen.tuple2(_name().filter(_keyOk), _optionValue())
          .map((t) => ins.SetOption(key: t.$1, value: t.$2)),
    ]);

void main() {
  group('properties', () {
    test('valid programs round trip', () {
      final gen = Gen.list(0, 8, _instr());
      _check(
        'program round-trip',
        checkProperty<List<ins.ConstraintInstr>>(
          BigInt.from(3101),
          PbtOptions(numTests: 300, seed: BigInt.from(3101)),
          (rng) => gen.sample(rng),
          (instrs) {
            ins.Program p;
            try {
              p = ins.Program(instrs);
            } on ins.ProgramError {
              return true; // invalid programs are not round-tripped
            }
            ins.Program back;
            try {
              back = read(write(p));
            } catch (_) {
              return false;
            }
            return back == p;
          },
        ),
      );
    });

    test('predicates round trip through assert', () {
      final gen = _pred(3);
      _check(
        'predicate round-trip',
        checkProperty<core.Predicate>(
          BigInt.from(3102),
          PbtOptions(numTests: 300, seed: BigInt.from(3102)),
          (rng) => gen.sample(rng),
          (pred) {
            ins.Program p;
            try {
              p = ins.Program([ins.Assert(pred: pred)]);
            } on ins.ProgramError {
              return true;
            }
            ins.Program back;
            try {
              back = read(write(p));
            } catch (_) {
              return false;
            }
            return back == p;
          },
        ),
      );
    });

    test('iff reads back as eq', () {
      final gen = Gen.tuple2(_pred(2), _pred(2));
      _check(
        'iff loss',
        checkProperty<(core.Predicate, core.Predicate)>(
          BigInt.from(3103),
          PbtOptions(numTests: 200, seed: BigInt.from(3103)),
          (rng) => gen.sample(rng),
          (t) {
            final (a, b) = t;
            ins.Program back;
            try {
              back =
                  read(write(ins.Program([ins.Assert(pred: core.PIff(a, b))])));
            } on ins.ProgramError {
              return true;
            } catch (_) {
              return false;
            }
            return back == ins.Program([ins.Assert(pred: core.PEq(a, b))]);
          },
        ),
      );
    });

    test('write is deterministic', () {
      final gen = Gen.list(0, 8, _instr());
      _check(
        'write determinism',
        checkProperty<List<ins.ConstraintInstr>>(
          BigInt.from(3104),
          PbtOptions(numTests: 200, seed: BigInt.from(3104)),
          (rng) => gen.sample(rng),
          (instrs) {
            ins.Program p;
            try {
              p = ins.Program(instrs);
            } on ins.ProgramError {
              return true;
            }
            return write(p) == write(p);
          },
        ),
      );
    });

    test('push pop counts expand', () {
      final gen = Gen.integer(BigInt.zero, BigInt.from(100));
      _check(
        'push count',
        checkProperty<BigInt>(
          BigInt.from(3105),
          PbtOptions(numTests: 100, seed: BigInt.from(3105)),
          (rng) => gen.sample(rng),
          (n) {
            final p = read('(push $n)');
            return p.instructions().length == n.toInt() &&
                p.instructions().every((i) => i is ins.PushScope);
          },
        ),
      );
    });
  });
}
