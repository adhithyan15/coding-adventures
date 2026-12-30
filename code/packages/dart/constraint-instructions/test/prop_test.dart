/// Property tests for `coding_adventures_constraint_instructions`,
/// using the in-lane `pbt` package: program round-trips, identifier
/// rule agreement, scope-balance agreement, predicate and sort
/// round-trips — all with fixed seeds.
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_instructions/constraint_instructions.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

const _nameChars = r'abcXYZ019_!?#$%&*+-./:<=>?@[]^{|}~';

/// Random short names, hostile-ish.
Gen<String> _name() => Gen.list(
      0,
      8,
      Gen.integer(BigInt.zero, BigInt.from(_nameChars.length - 1)),
    ).map((cs) => cs.map((c) => _nameChars[c.toInt()]).join());

Gen<core.Sort> _sort(int depth) {
  final atom = Gen.oneOf([
    Gen.constant(const core.SortBool()),
    Gen.constant(const core.SortInt()),
    Gen.constant(const core.SortReal()),
    Gen.integer(
      BigInt.zero,
      BigInt.from(64),
    ).map((w) => core.SortBitVec(w.toInt())),
    _name().map(core.SortUninterpreted.new),
  ]);
  if (depth <= 0) {
    return atom;
  }
  return Gen.oneOf([
    atom,
    Gen.tuple2(
      _sort(depth - 1),
      _sort(depth - 1),
    ).map((t) => core.SortArray(idx: t.$1, val: t.$2)),
  ]);
}

/// The reference's identifier rule, modeled independently.
bool _identOk(String name) {
  const reserved = [
    'and',
    'or',
    'not',
    '=>',
    'iff',
    '<=>',
    '=',
    'distinct',
    '!=',
    '+',
    '-',
    '*',
    '/',
    '<=',
    '<',
    '>=',
    '>',
    'ite',
    'forall',
    'exists',
    'select',
    'store',
    'true',
    'false',
    'Bool',
    'Int',
    'Real',
    'BitVec',
    'Array',
  ];
  if (name.isEmpty) {
    return false;
  }
  if (reserved.contains(name)) {
    return false;
  }
  if (_looksInt(name)) {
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

bool _looksInt(String s) {
  if (s.isEmpty) {
    return false;
  }
  var rest = s;
  if (rest.startsWith('-') || rest.startsWith('+')) {
    rest = rest.substring(1);
  }
  if (rest.isEmpty) {
    return false;
  }
  for (final c in rest.codeUnits) {
    if (c < 0x30 || c > 0x39) {
      return false;
    }
  }
  try {
    final v = BigInt.parse(s);
    return v >= -(BigInt.one << 127) && v < (BigInt.one << 127);
  } catch (_) {
    return false;
  }
}

Gen<core.Predicate> _pred(int depth) {
  Gen<core.Predicate> atom() => Gen.oneOf([
        Gen.boolean().map(core.PBool.new),
        _name().map(core.PVar.new),
        Gen.integer(BigInt.from(-99), BigInt.from(99)).map(core.PInt.new),
      ]);
  if (depth <= 0) {
    return atom();
  }
  final sub = _pred(depth - 1);
  final pair = Gen.tuple2(sub, sub);
  return Gen.oneOf([
    atom(),
    Gen.list(0, 3, sub).map(core.Predicate.and),
    Gen.list(0, 3, sub).map(core.Predicate.or),
    sub.map(core.Predicate.not),
    pair.map((t) => core.PImplies(t.$1, t.$2)),
    pair.map((t) => core.PEq(t.$1, t.$2)),
    Gen.list(0, 3, sub).map((ps) => core.PAdd(ps)),
    pair.map((t) => core.PSub(t.$1, t.$2)),
    pair.map((t) => core.PLe(t.$1, t.$2)),
    pair.map((t) => core.PGt(t.$1, t.$2)),
    Gen.tuple3(sub, sub, sub).map((t) => core.PIte(t.$1, t.$2, t.$3)),
  ]);
}

/// Keys print bare (never quoted), so only non-empty,
/// delimiter-free, non-integer-like keys round-trip. Reserved words
/// are fine as keys (any symbol parses back).
bool _keyOk(String name) {
  if (name.isEmpty) {
    return false;
  }
  if (_looksInt(name)) {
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

Gen<ConstraintInstr> _instr() => Gen.oneOf([
      Gen.tuple2(_name(), _sort(1))
          .map((t) => DeclareVar(name: t.$1, sort: t.$2)),
      _pred(2).map((p) => Assert(pred: p)),
      Gen.constant(const CheckSat()),
      Gen.constant(const GetModel()),
      Gen.constant(const PushScope()),
      Gen.constant(const PopScope()),
      Gen.constant(const Reset()),
      Gen.integer(
        BigInt.zero,
        BigInt.from(6),
      ).map((i) => SetLogic(logic: core.Logic.values[i.toInt()])),
      _name().map((m) => Echo(msg: m)),
      Gen.tuple2(
        _name().filter(_keyOk),
        Gen.boolean(),
      ).map((t) => SetOption(key: t.$1, value: OptionBool(t.$2))),
    ]);

void main() {
  group('properties', () {
    test('valid programs round trip', () {
      final gen = Gen.list(0, 8, _instr());
      _check(
        'program round-trip',
        checkProperty<List<ConstraintInstr>>(
          BigInt.from(2901),
          PbtOptions(numTests: 300, seed: BigInt.from(2901)),
          (rng) => gen.sample(rng),
          (instrs) {
            Program p;
            try {
              p = Program(instrs);
            } on ProgramError {
              return true; // invalid programs are not round-tripped
            }
            Program back;
            try {
              back = parseProgram(p.toString());
            } catch (_) {
              return false;
            }
            return back == p;
          },
        ),
      );
    });

    test('identifier rule agrees with the model', () {
      _check(
        'identifier rule',
        checkProperty<String>(
          BigInt.from(2902),
          PbtOptions(numTests: 500, seed: BigInt.from(2902)),
          (rng) => _name().sample(rng),
          (name) {
            final model = _identOk(name);
            var accepted = false;
            try {
              Program([DeclareVar(name: name, sort: const core.SortInt())]);
              accepted = true;
            } on ProgramError {
              accepted = false;
            }
            return accepted == model;
          },
        ),
      );
    });

    test('scope balance agrees with the model', () {
      final gen = Gen.list(
        0,
        12,
        Gen.integer(BigInt.zero, BigInt.two).map(
          (i) => switch (i.toInt()) {
            0 => const PushScope(),
            1 => const PopScope(),
            _ => const Reset(),
          },
        ),
      );
      _check(
        'scope balance',
        checkProperty<List<ConstraintInstr>>(
          BigInt.from(2903),
          PbtOptions(numTests: 300, seed: BigInt.from(2903)),
          (rng) => gen.sample(rng),
          (instrs) {
            var depth = 0;
            var modelOk = true;
            for (final i in instrs) {
              if (i is PushScope) {
                depth += 1;
              } else if (i is PopScope) {
                depth -= 1;
                if (depth < 0) {
                  modelOk = false;
                  break;
                }
              } else {
                depth = 0;
              }
            }
            var accepted = false;
            try {
              Program(instrs);
              accepted = true;
            } on ProgramError {
              accepted = false;
            }
            return accepted == modelOk;
          },
        ),
      );
    });

    test('predicates round trip through assert', () {
      _check(
        'predicate round-trip',
        checkProperty<core.Predicate>(
          BigInt.from(2904),
          PbtOptions(numTests: 300, seed: BigInt.from(2904)),
          (rng) => _pred(3).sample(rng),
          (p) {
            Program prog;
            try {
              prog = Program([Assert(pred: p)]);
            } on ProgramError {
              return true; // unsafe identifiers are not round-tripped
            }
            try {
              return parseProgram(prog.toString()) == prog;
            } catch (_) {
              return false;
            }
          },
        ),
      );
    });

    test('sorts round trip through declare var', () {
      _check(
        'sort round-trip',
        checkProperty<core.Sort>(
          BigInt.from(2905),
          PbtOptions(numTests: 200, seed: BigInt.from(2905)),
          (rng) => _sort(2).sample(rng),
          (s) {
            Program prog;
            try {
              prog = Program([DeclareVar(name: 'v', sort: s)]);
            } on ProgramError {
              return true;
            }
            try {
              return parseProgram(prog.toString()) == prog;
            } catch (_) {
              return false;
            }
          },
        ),
      );
    });
  });
}
