/// Property tests for `coding_adventures_iir_refinement_pass`,
/// using the in-lane `pbt` package: determinism/totality, the
/// lenient-subset-of-strict law, unannotated cleanliness, ConstMap
/// snapshot laws, and agreement with direct [Checker] verdicts — all
/// with fixed seeds.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_refinement_pass/iir_refinement_pass.dart';
import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;
import 'package:coding_adventures_lang_refinement_checker/lang_refinement_checker.dart'
    as lrc;
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<BigInt> _smallInt() => Gen.integer(BigInt.from(-50), BigInt.from(300));

Gen<String> _varName() => Gen.oneOf([
      Gen.constant('v0'),
      Gen.constant('v1'),
      Gen.constant('arg'),
      Gen.constant('unknown'),
    ]);

Gen<iir.Operand> _operand() => Gen.oneOf([
      _smallInt().map((v) => iir.OpInt(v.toInt())),
      _varName().map(iir.OpVar.new),
      Gen.boolean().map(iir.OpBool.new),
    ]);

Gen<rlt.Predicate> _predicate() => Gen.oneOf([
      Gen.tuple3(_smallInt(), _smallInt(), Gen.boolean()).map((t) => rlt.Range(
          lo: t.$1, hi: t.$2 > t.$1 ? t.$2 : t.$1, inclusiveHi: t.$3)),
      Gen.list(0, 4, _smallInt()).map((vs) => rlt.Membership(values: vs)),
    ]);

Gen<rlt.RefinedType> _annotation() =>
    _predicate().map((p) => rlt.RefinedType.refined(const rlt.KindInt(), p));

Gen<iir.IIRInstr> _instr() => Gen.oneOf([
      // const v = literal
      Gen.tuple2(_varName(), _smallInt()).map((t) => iir.IIRInstr(
          op: 'const',
          dest: t.$1,
          srcs: [iir.OpInt(t.$2.toInt())],
          typeHint: 'i64')),
      // call callee args...
      Gen.list(0, 2, _operand()).map((args) => iir.IIRInstr(
          op: 'call',
          dest: 'r',
          srcs: [iir.OpVar('callee'), ...args],
          typeHint: 'i64')),
      // ret operand
      _operand()
          .map((o) => iir.IIRInstr(op: 'ret', srcs: [o], typeHint: 'i64')),
      // unrelated op
      Gen.constant(iir.IIRInstr(
          op: 'add',
          dest: 'r',
          srcs: [iir.OpVar('a'), iir.OpVar('b')],
          typeHint: 'i64')),
    ]);

/// A small two-function module: annotated callee + caller under test.
/// The caller sometimes carries a return refinement of its own.
Gen<iir.IIRModule> _module() => Gen.tuple3(
            Gen.list(0, 2, _annotation().map<rlt.RefinedType?>((a) => a)),
            Gen.list(0, 3, _instr()),
            Gen.boolean())
        .map((t) {
      final callee = iir.IIRFunction(
        name: 'callee',
        params: [for (var i = 0; i < t.$1.length; i++) ('p$i', 'i64')],
        returnType: 'i64',
        paramRefinements: t.$1,
        instructions: [],
      );
      final caller = iir.IIRFunction(
        name: 'caller',
        params: [],
        returnType: 'i64',
        returnRefinement: t.$3 ? _annotationSync(t.$2.length) : null,
        instructions: t.$2,
      );
      return iir.IIRModule(name: 'prop.twig', language: 'twig')
        ..functions.add(callee)
        ..functions.add(caller);
    });

/// Deterministic pseudo-annotation derived from an int (Gen.map bodies
/// cannot sample a second generator, so shapes that need "maybe" use a
/// pre-sampled seed instead).
rlt.RefinedType _annotationSync(int seed) => rlt.RefinedType.refined(
      const rlt.KindInt(),
      rlt.Range(
          lo: BigInt.from(-seed * 7),
          hi: BigInt.from(100 + seed * 13),
          inclusiveHi: seed.isEven),
    );

String _render(RefinementError e) =>
    '${e.function}|${e.site}|${e.counterExample}|${e.description}';

void main() {
  group('properties', () {
    test('checkModule is deterministic and total', () {
      final gen = _module();
      _check(
        'checkModule determinism',
        checkProperty<iir.IIRModule>(
          BigInt.from(3601),
          PbtOptions(numTests: 200, seed: BigInt.from(3601)),
          (rng) => gen.sample(rng),
          (m) {
            List<RefinementError> a;
            List<RefinementError> b;
            try {
              a = checkModule(m, RefinementMode.Lenient);
              b = checkModule(m, RefinementMode.Lenient);
            } catch (_) {
              return false; // checkModule never throws
            }
            if (a.length != b.length) return false;
            for (var i = 0; i < a.length; i++) {
              if (_render(a[i]) != _render(b[i])) return false;
            }
            return true;
          },
        ),
      );
    });

    test('lenient errors are a subsequence of strict errors', () {
      final gen = _module();
      _check(
        'lenient subset of strict',
        checkProperty<iir.IIRModule>(
          BigInt.from(3602),
          PbtOptions(numTests: 200, seed: BigInt.from(3602)),
          (rng) => gen.sample(rng),
          (m) {
            final lenient = checkModule(m, RefinementMode.Lenient);
            final strict = checkModule(m, RefinementMode.Strict);
            if (lenient.length > strict.length) return false;
            var j = 0;
            for (final e in lenient) {
              var found = false;
              while (j < strict.length) {
                if (_render(strict[j]) == _render(e)) {
                  found = true;
                  j++;
                  break;
                }
                j++;
              }
              if (!found) return false;
            }
            return true;
          },
        ),
      );
    });

    test('unannotated modules are always clean', () {
      final gen = Gen.list(0, 4, _instr());
      _check(
        'unannotated clean',
        checkProperty<List<iir.IIRInstr>>(
          BigInt.from(3603),
          PbtOptions(numTests: 200, seed: BigInt.from(3603)),
          (rng) => gen.sample(rng),
          (instrs) {
            final f = iir.IIRFunction(
              name: 'f',
              params: [],
              returnType: 'i64',
              instructions: instrs,
            );
            final m = iir.IIRModule(name: 'u.twig', language: 'twig')
              ..functions.add(f);
            return checkModule(m, RefinementMode.Lenient).isEmpty &&
                checkModule(m, RefinementMode.Strict).isEmpty;
          },
        ),
      );
    });

    test('constMap snapshot laws', () {
      // Single-writer names map to their literal; multi-writer names
      // and non-integer consts are absent.
      final gen = Gen.list(0, 6, Gen.tuple2(_varName(), _smallInt()));
      _check(
        'constMap laws',
        checkProperty<List<(String, BigInt)>>(
          BigInt.from(3604),
          PbtOptions(numTests: 200, seed: BigInt.from(3604)),
          (rng) => gen.sample(rng),
          (pairs) {
            final f = iir.IIRFunction(
              name: 'f',
              params: [],
              returnType: 'i64',
              instructions: [
                for (final p in pairs)
                  iir.IIRInstr(
                      op: 'const',
                      dest: p.$1,
                      srcs: [iir.OpInt(p.$2.toInt())],
                      typeHint: 'i64'),
              ],
            );
            final map = buildConstMap(f);
            final counts = <String, int>{};
            final last = <String, BigInt>{};
            for (final p in pairs) {
              counts[p.$1] = (counts[p.$1] ?? 0) + 1;
              last[p.$1] = p.$2;
            }
            for (final name in counts.keys) {
              if (counts[name] == 1) {
                if (map[name] != last[name]) return false;
              } else {
                if (map.containsKey(name)) return false;
              }
            }
            return map.length ==
                counts.keys.where((k) => counts[k] == 1).length;
          },
        ),
      );
    });

    test('call verdicts agree with direct checks', () {
      // Each argument's site verdict must match Checker().check on the
      // resolved evidence: safe → silent; unsafe → error carrying the
      // same counter-example; unknown → error iff strict.
      final gen = Gen.tuple2(_annotation(), _operand());
      _check(
        'verdict agreement',
        checkProperty<(rlt.RefinedType, iir.Operand)>(
          BigInt.from(3605),
          PbtOptions(numTests: 200, seed: BigInt.from(3605)),
          (rng) => gen.sample(rng),
          (t) {
            final (ann, arg) = t;
            final callee = iir.IIRFunction(
              name: 'callee',
              params: [('x', 'i64')],
              returnType: 'i64',
              paramRefinements: [ann],
              instructions: [],
            );
            final caller = iir.IIRFunction(
              name: 'caller',
              params: [],
              returnType: 'i64',
              instructions: [
                iir.IIRInstr(
                    op: 'call',
                    dest: 'r',
                    srcs: [iir.OpVar('callee'), arg],
                    typeHint: 'i64'),
              ],
            );
            final m = iir.IIRModule(name: 'v.twig', language: 'twig')
              ..functions.add(callee)
              ..functions.add(caller);
            final expected = lrc.Checker().check(ann, _evidenceOf(arg, {}));
            final lenient = checkModule(m, RefinementMode.Lenient);
            final strict = checkModule(m, RefinementMode.Strict);
            switch (expected) {
              case lrc.ProvenSafe():
                return lenient.isEmpty && strict.isEmpty;
              case lrc.ProvenUnsafe():
                final want = expected.counterExample()!.value;
                return lenient.length == 1 &&
                    strict.length == 1 &&
                    lenient[0].counterExample == want &&
                    strict[0].counterExample == want;
              case lrc.Unknown():
                return lenient.isEmpty &&
                    strict.length == 1 &&
                    strict[0].counterExample == BigInt.zero;
            }
          },
        ),
      );
    });
  });
}

/// Mirror of the pass's own evidence resolution (literals and bare
/// variables only; the property never populates the map).
lrc.Evidence _evidenceOf(iir.Operand operand, ConstMap constMap) {
  if (operand is iir.OpInt) {
    return lrc.Concrete(BigInt.from(operand.value));
  }
  if (operand is iir.OpVar) {
    final v = constMap[operand.name];
    if (v != null) {
      return lrc.Concrete(v);
    }
  }
  return const lrc.Unconstrained();
}
