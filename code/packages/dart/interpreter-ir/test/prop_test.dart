/// Property tests for `coding_adventures_interpreter_ir`, using
/// the in-lane `pbt` package: serialisation round-trips,
/// validation determinism, error-name bounds, trap-id inverses, and
/// matcher laws — all with fixed seeds.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

bool _bytesEqual(List<int> a, List<int> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

const _nameChars = 'abcXYZ019_é世';

Gen<String> _name() =>
    Gen.list(0, 8, Gen.integer(BigInt.zero, BigInt.from(_nameChars.length - 1)))
        .map((cs) => cs.map((c) => _nameChars[c.toInt()]).join());

Gen<String> _opName() => Gen.oneOf([
      Gen.constant('add'),
      Gen.constant('ret'),
      Gen.constant('str_const'),
      Gen.constant('trap'),
      Gen.constant('unknown_xyz'),
      _name(),
    ]);

Gen<Operand> _operand() => Gen.oneOf([
      _name().map(OpVar.new),
      Gen.integer(BigInt.from(-1000), BigInt.from(1000))
          .map((n) => OpInt(n.toInt())),
      Gen.integer(BigInt.zero, BigInt.from(1000))
          .map((n) => OpFloat(n.toInt() / 8)),
      Gen.boolean().map(OpBool.new),
      _name().map(OpStr.new),
      Gen.list(0, 6, Gen.integer(BigInt.zero, BigInt.from(255)))
          .map((bs) => OpBytes([for (final b in bs) b.toInt()])),
    ]);

Gen<IIRInstr> _instr() => Gen.tuple3(
        _opName(),
        Gen.tuple2(Gen.boolean(), _name()),
        Gen.tuple2(Gen.list(0, 3, _operand()), Gen.constant('u8')))
    .map((t) => IIRInstr(
        op: t.$1,
        dest: t.$2.$1 ? null : t.$2.$2,
        srcs: t.$3.$1,
        typeHint: t.$3.$2));

Gen<IIRFunction> _function() => Gen.tuple3(
        _name(),
        Gen.list(0, 2, Gen.tuple2(_name(), Gen.constant('u8'))),
        Gen.list(0, 4, _instr()))
    .map((t) => IIRFunction(
        name: t.$1,
        params: [for (final p in t.$2) (p.$1, p.$2)],
        returnType: 'u8',
        instructions: t.$3,
        registerCount: 8));

Gen<IIRModule> _module() => Gen.tuple3(
            _name(),
            _name(),
            Gen.tuple2(Gen.list(0, 3, _function()),
                Gen.list(0, 2, Gen.tuple2(_name(), _name()))))
        .map((t) {
      final m = IIRModule(name: t.$1, language: t.$2);
      for (final f in t.$3.$1) {
        m.functions.add(f);
      }
      for (final e in t.$3.$2) {
        m.exports.add(IIRExport(e.$1).withAlias(e.$2));
      }
      return m;
    });

void main() {
  group('properties', () {
    test('serialise round trips byte identically', () {
      final gen = _module();
      _check(
        'round trip',
        checkProperty<IIRModule>(
          BigInt.from(3501),
          PbtOptions(numTests: 150, seed: BigInt.from(3501)),
          (rng) => gen.sample(rng),
          (m) {
            List<int> bytes;
            IIRModule back;
            try {
              bytes = serialise(m);
              back = deserialise(bytes);
            } catch (_) {
              return false;
            }
            if (!_bytesEqual(serialise(back), bytes)) {
              return false;
            }
            return back.name == m.name &&
                back.language == m.language &&
                back.functions.length == m.functions.length;
          },
        ),
      );
    });

    test('validate is deterministic', () {
      final gen = _module();
      _check(
        'validate determinism',
        checkProperty<IIRModule>(
          BigInt.from(3502),
          PbtOptions(numTests: 200, seed: BigInt.from(3502)),
          (rng) => gen.sample(rng),
          (m) {
            List<String> a;
            List<String> b;
            try {
              a = m.validate();
              b = m.validate();
            } catch (_) {
              return false;
            }
            if (a.length != b.length) {
              return false;
            }
            for (var i = 0; i < a.length; i++) {
              if (a[i] != b[i]) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('error names are bounded', () {
      final gen = _name();
      _check(
        'error name bounds',
        checkProperty<String>(
          BigInt.from(3503),
          PbtOptions(numTests: 200, seed: BigInt.from(3503)),
          (rng) => gen.sample(rng),
          (name) {
            final text = errorName(name);
            // Quoted, escaped, truncated form never explodes.
            return text.length <= 64 + 32;
          },
        ),
      );
    });

    test('trap ids invert', () {
      final gen = Gen.integer(BigInt.zero, BigInt.from(10));
      _check(
        'trap id inverse',
        checkProperty<BigInt>(
          BigInt.from(3504),
          PbtOptions(numTests: 50, seed: BigInt.from(3504)),
          (rng) => gen.sample(rng),
          (n) {
            final id = n.toInt();
            final name = trapKindName(id);
            if (name == null) {
              return id < 1 || id > 7;
            }
            return trapKindId(name) == id && isTrapKind(name);
          },
        ),
      );
    });

    test('kind matcher laws', () {
      final gen = Gen.tuple2(_name(), _name());
      _check(
        'matcher laws',
        checkProperty<(String, String)>(
          BigInt.from(3505),
          PbtOptions(numTests: 300, seed: BigInt.from(3505)),
          (rng) => gen.sample(rng),
          (t) {
            final (a, b) = t;
            // Reflexive, catch-any universal.
            return kindMatches(a, a) &&
                kindMatches(catchAny, a) &&
                kindMatches(catchAny, b);
          },
        ),
      );
    });
  });
}
