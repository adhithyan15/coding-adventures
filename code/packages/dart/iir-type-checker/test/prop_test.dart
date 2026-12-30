/// Property tests for `coding_adventures_iir_type_checker`, using
/// the in-lane `pbt` package: determinism/totality, inference
/// attachment laws, tier/fraction consistency, monotonicity, and
/// idempotence — all with fixed seeds.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_type_checker/iir_type_checker.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

const _ops = [
  'const',
  'add',
  'sub',
  'mul',
  'and',
  'or',
  'cmp_eq',
  'cmp_gt',
  'neg',
  'not',
  'load_reg',
  'store_reg',
  'jmp',
  'jmp_if_true',
  'jmp_if_false',
  'label',
  'ret_void',
  'ret',
  'call',
  'load_mem',
];

const _hints = [
  'any',
  'any',
  'u8',
  'i64',
  'f64',
  'bool',
  'str',
  'void',
  'ref<Foo>',
  'bogus',
];

const _names = ['a', 'b', 'c', 'x', 'v0', 'ptr', 'L', 'cond'];

Gen<String> _op() => Gen.oneOf([for (final o in _ops) Gen.constant(o)]);

Gen<String> _hint() => Gen.oneOf([for (final h in _hints) Gen.constant(h)]);

Gen<String?> _dest() => Gen.oneOf([
      Gen.constant(null),
      ...[for (final n in _names) Gen.constant<String?>(n)],
    ]);

Gen<BigInt> _smallInt() => Gen.integer(BigInt.from(-99), BigInt.from(999));

Gen<iir.Operand> _operand() => Gen.oneOf([
      _smallInt().map((v) => iir.OpInt(v.toInt())),
      Gen.boolean().map(iir.OpBool.new),
      _smallInt().map((v) => iir.OpFloat(v.toInt().toDouble() + 0.5)),
      Gen.oneOf([for (final n in _names) Gen.constant(n)]).map(iir.OpVar.new),
      Gen.constant(const iir.OpStr('g')),
    ]);

Gen<iir.IIRInstr> _instr() => Gen.tuple3(
      _op(),
      _dest(),
      Gen.tuple2(Gen.list(0, 3, _operand()), _hint()),
    ).map(
      (t) =>
          iir.IIRInstr(op: t.$1, dest: t.$2, srcs: t.$3.$1, typeHint: t.$3.$2),
    );

Gen<iir.IIRModule> _module() =>
    Gen.list(0, 3, Gen.list(0, 5, _instr())).map((funcs) {
      final module = iir.IIRModule(name: 'prop', language: 'tetrad');
      for (var i = 0; i < funcs.length; i++) {
        module.functions.add(
          iir.IIRFunction(
            name: 'f$i',
            params: [],
            returnType: 'void',
            instructions: funcs[i],
          ),
        );
      }
      return module;
    });

String _render(TypeCheckReport r) =>
    '${r.tier}|${r.typedFraction}|${r.errors}|${r.warnings}|${r.inferredTypes}';

void main() {
  group('properties', () {
    test('checkModule is deterministic and total', () {
      final gen = _module();
      _check(
        'check determinism',
        checkProperty<iir.IIRModule>(
          BigInt.from(3701),
          PbtOptions(numTests: 200, seed: BigInt.from(3701)),
          (rng) => gen.sample(rng),
          (m) {
            TypeCheckReport a;
            TypeCheckReport b;
            try {
              a = checkModule(m);
              b = checkModule(m);
            } catch (_) {
              return false; // checkModule never throws
            }
            return _render(a) == _render(b);
          },
        ),
      );
    });

    test('inference attaches consistently', () {
      // Every inferredTypes entry names a dest whose hint is now that
      // type; check-only reports infer nothing; second inference pass
      // finds nothing new (idempotence). Single-function modules: with
      // several functions the same name may be inferred in one and
      // pre-typed in a later one, and the map keeps the last write
      // (covered by an edge test instead).
      final gen = Gen.list(1, 1, Gen.list(0, 5, _instr())).map((funcs) {
        final module = iir.IIRModule(name: 'prop', language: 'tetrad');
        module.functions.add(
          iir.IIRFunction(
            name: 'f0',
            params: [],
            returnType: 'void',
            instructions: funcs[0],
          ),
        );
        return module;
      });
      _check(
        'inference attachment',
        checkProperty<iir.IIRModule>(
          BigInt.from(3702),
          PbtOptions(numTests: 200, seed: BigInt.from(3702)),
          (rng) => gen.sample(rng),
          (m) {
            if (checkModule(m).inferredTypes.isNotEmpty) return false;
            final report = inferAndCheck(m);
            final destHints = <String, String>{};
            for (final f in m.functions) {
              for (final i in f.instructions) {
                if (i.dest != null) {
                  destHints[i.dest!] = i.typeHint;
                }
              }
            }
            for (final e in report.inferredTypes.entries) {
              if (destHints[e.key] != e.value) return false;
            }
            return inferTypesMut(m).isEmpty;
          },
        ),
      );
    });

    test('measureTier agrees with checkModule', () {
      final gen = _module();
      _check(
        'measure agreement',
        checkProperty<iir.IIRModule>(
          BigInt.from(3703),
          PbtOptions(numTests: 200, seed: BigInt.from(3703)),
          (rng) => gen.sample(rng),
          (m) => measureTier(m) == checkModule(m).typedFraction,
        ),
      );
    });

    test('tier matches fraction and summary counts', () {
      final gen = _module();
      _check(
        'tier consistency',
        checkProperty<iir.IIRModule>(
          BigInt.from(3704),
          PbtOptions(numTests: 200, seed: BigInt.from(3704)),
          (rng) => gen.sample(rng),
          (m) {
            final r = checkModule(m);
            final f = r.typedFraction;
            if (f < 0.0 || f > 1.0) return false;
            final want = TypingTier.fromFraction(f);
            if (r.tier != want) return false;
            if (r.ok() != r.errors.isEmpty) return false;
            final s = r.summary();
            return s.contains('errors=${r.errors.length}') &&
                s.contains('warnings=${r.warnings.length}') &&
                s.contains('inferred=${r.inferredTypes.length}') &&
                r.warnings.isEmpty;
          },
        ),
      );
    });

    test('inference is monotone in typed fraction', () {
      // Inference only replaces "any" with concrete hints, so the
      // typed fraction never decreases.
      final gen = _module();
      _check(
        'monotonicity',
        checkProperty<iir.IIRModule>(
          BigInt.from(3705),
          PbtOptions(numTests: 200, seed: BigInt.from(3705)),
          (rng) => gen.sample(rng),
          (m) {
            final before = checkModule(m).typedFraction;
            inferTypesMut(m);
            final after = checkModule(m).typedFraction;
            return after >= before;
          },
        ),
      );
    });
  });
}
