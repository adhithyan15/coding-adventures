/// Property tests for `coding_adventures_typing_spectrum`, using
/// the in-lane `pbt` package: threshold determinism and
/// monotonicity, mode laws, canonical mapping laws, and advisory
/// determinism and shape — all with fixed seeds.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_type_checker/iir_type_checker.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_typing_spectrum/typing_spectrum.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

/// Adversarial fractions: unit range, ties, negatives, huge,
/// infinities, NaN.
Gen<double> _fraction() => Gen.oneOf([
      Gen.integer(BigInt.zero, BigInt.from(100)).map((k) => k.toInt() / 100),
      Gen.integer(BigInt.from(-200), BigInt.from(300))
          .map((k) => k.toInt() / 179),
      Gen.constant(double.nan),
      Gen.constant(double.infinity),
      Gen.constant(double.negativeInfinity),
      Gen.constant(0.69999999),
      Gen.constant(0.70000001),
      Gen.constant(1e16),
      Gen.constant(-1e16),
    ]);

Gen<TypingTier> _tier() => Gen.oneOf([
      Gen.constant(const Untyped()),
      Gen.constant(const FullyTyped()),
      _fraction().map(Partial.new),
    ]);

Gen<iir.IIRInstr> _instr() => Gen.tuple3(
        Gen.oneOf([
          Gen.constant('const'),
          Gen.constant('add'),
          Gen.constant('ret_void')
        ]),
        Gen.boolean(),
        Gen.boolean())
    .map((t) => iir.IIRInstr(
        op: t.$1,
        dest: t.$2 ? 'v' : null,
        srcs: [iir.OpInt(1)],
        typeHint: t.$3 ? 'i64' : 'any'));

Gen<iir.IIRModule> _module() =>
    Gen.list(0, 3, Gen.list(0, 4, _instr())).map((funcs) {
      final module = iir.IIRModule(name: 'prop', language: 'twig');
      for (var i = 0; i < funcs.length; i++) {
        module.functions.add(iir.IIRFunction(
          name: 'f$i',
          params: [],
          returnType: 'void',
          instructions: funcs[i],
        ));
      }
      return module;
    });

void main() {
  group('properties', () {
    test('forTier is deterministic and total', () {
      final gen = _tier();
      _check(
        'threshold determinism',
        checkProperty<TypingTier>(
          BigInt.from(4301),
          PbtOptions(numTests: 300, seed: BigInt.from(4301)),
          (rng) => gen.sample(rng),
          (tier) {
            int a;
            int b;
            try {
              a = JitPromotionThreshold.forTier(tier).callCount;
              b = JitPromotionThreshold.forTier(tier).callCount;
            } catch (_) {
              return false; // never throws, even on NaN
            }
            return a == b && a >= 0 && a <= 100;
          },
        ),
      );
    });

    test('thresholds are monotone in fraction', () {
      final gen = Gen.list(2, 6, _fraction());
      _check(
        'threshold monotonicity',
        checkProperty<List<double>>(
          BigInt.from(4302),
          PbtOptions(numTests: 200, seed: BigInt.from(4302)),
          (rng) => gen.sample(rng),
          (fracs) {
            // NaN breaks ordering; the reference clamps it to the
            // same bucket as 1.0 (call_count 0 either way... except
            // NaN yields 0 while 1.0 yields 10). Compare pairwise
            // only over non-NaN values.
            final clean = fracs.where((f) => !f.isNaN).toList()..sort();
            var prev = 1 << 30;
            for (final f in clean) {
              final t = JitPromotionThreshold.forTier(Partial(f)).callCount;
              if (t > prev) {
                return false;
              }
              prev = t;
            }
            return true;
          },
        ),
      );
    });

    test('mode laws hold over all tiers', () {
      final gen = _tier();
      _check(
        'mode laws',
        checkProperty<TypingTier>(
          BigInt.from(4303),
          PbtOptions(numTests: 200, seed: BigInt.from(4303)),
          (rng) => gen.sample(rng),
          (tier) {
            final mode = CompilationMode.recommendedFor(tier);
            // The recommendation is a real pipeline mode, never
            // tree-walking.
            if (mode == CompilationMode.TreeWalking) {
              return false;
            }
            // Speedups are sane ranges for every mode at this tier.
            for (final m in CompilationMode.values) {
              final (lo, hi) = m.expectedSpeedupOverInterp(tier);
              if (lo > hi || lo < 1) {
                return false;
              }
              // Deopt/profile flags are total booleans (smoke).
              m.requiresDeopt();
              m.requiresProfileInput();
              m.writesProfile();
              if (m.description().isEmpty || m.toString().isEmpty) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('canonical mapping laws hold', () {
      final gen = Gen.tuple2(
        Gen.oneOf([
          Gen.constant('int'),
          Gen.constant('Integer'),
          Gen.constant('number'),
          Gen.constant('Widget'),
          Gen.constant('i64'),
          Gen.constant('any'),
          Gen.constant(''),
        ]),
        Gen.oneOf([
          Gen.constant('twig'),
          Gen.constant('TWIG'),
          Gen.constant('typescript'),
          Gen.constant('ruby'),
          Gen.constant('brainfuck'),
          Gen.constant(''),
          Gen.constant('🦀'),
        ]),
      );
      _check(
        'canonical laws',
        checkProperty<(String, String)>(
          BigInt.from(4304),
          PbtOptions(numTests: 300, seed: BigInt.from(4304)),
          (rng) => gen.sample(rng),
          (t) {
            final (type, lang) = t;
            final mapped = mapFrontendType(type, lang);
            // Canonical inputs pass through under any language.
            if (isCanonical(type) && mapped != type) {
              return false;
            }
            // Unknown languages map nothing non-canonical.
            if (![
              'twig',
              'lispy',
              'tetrad',
              'algol',
              'oct',
              'typescript',
              'ts',
              'ruby',
              'sorbet',
              'ruby-sorbet',
              'hack',
              'php',
              'python',
              'mypy',
              'rust',
              'c',
              'c+',
              'cpp',
            ].contains(lang.toLowerCase())) {
              if (mapped != null && !isCanonical(type)) {
                return false;
              }
            }
            // Outputs are always canonical.
            if (mapped != null && !isCanonical(mapped)) {
              return false;
            }
            return true;
          },
        ),
      );
    });

    test('advise is deterministic and well-shaped', () {
      final gen = _module();
      _check(
        'advisory shape',
        checkProperty<iir.IIRModule>(
          BigInt.from(4305),
          PbtOptions(numTests: 200, seed: BigInt.from(4305)),
          (rng) => gen.sample(rng),
          (module) {
            CompilationAdvisory a;
            CompilationAdvisory b;
            try {
              a = advise(module);
              b = advise(module);
            } catch (_) {
              return false; // advise never throws
            }
            if (a != b) {
              return false;
            }
            if (a.moduleName != module.name ||
                a.functions.length != module.functions.length) {
              return false;
            }
            // Tier is the mean fraction classified.
            var typed = 0;
            var total = 0;
            for (final f in module.functions) {
              for (final i in f.instructions) {
                if (i.dest != null) {
                  total++;
                  if (i.typeHint != 'any') {
                    typed++;
                  }
                }
              }
            }
            final mean = total == 0 ? 1.0 : typed / total;
            if (a.moduleTier != TypingTier.fromFraction(mean)) {
              return false;
            }
            if (a.recommendedMode !=
                CompilationMode.recommendedFor(a.moduleTier)) {
              return false;
            }
            // Per-function advisories agree with their tiers.
            for (var i = 0; i < a.functions.length; i++) {
              final fa = a.functions[i];
              if (fa.name != module.functions[i].name) {
                return false;
              }
              if (fa.mode != CompilationMode.recommendedFor(fa.tier)) {
                return false;
              }
              if (fa.jitThreshold != JitPromotionThreshold.forTier(fa.tier)) {
                return false;
              }
            }
            // Summary carries the module name and mode display.
            final s = a.summary();
            return s.contains(module.name) &&
                s.contains(a.recommendedMode.toString());
          },
        ),
      );
    });
  });
}
