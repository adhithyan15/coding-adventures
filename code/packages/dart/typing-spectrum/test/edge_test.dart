/// Edge tests: branches and corners the reference mirrors do not reach.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_type_checker/iir_type_checker.dart';
import 'package:coding_adventures_typing_spectrum/typing_spectrum.dart';
import 'package:test/test.dart';

void main() {
  group('threshold edges', () {
    test('nan fraction yields zero like the reference', () {
      // NaN.clamp is NaN, round is NaN, `as u32` saturates to 0.
      final t = JitPromotionThreshold.forTier(Partial(double.nan));
      expect(t.callCount, equals(0));
    });

    test('toString delegates to label', () {
      expect(
        const JitPromotionThreshold(callCount: 0).toString(),
        equals('compile-before-first-call'),
      );
      expect(
        const JitPromotionThreshold(callCount: 7).toString(),
        equals('after-7-calls'),
      );
    });

    test('threshold equality and hash codes', () {
      expect(
        const JitPromotionThreshold(callCount: 10) ==
            const JitPromotionThreshold(callCount: 10),
        isTrue,
      );
      expect(
        const JitPromotionThreshold(callCount: 10) ==
            const JitPromotionThreshold(callCount: 11),
        isFalse,
      );
      expect(const JitPromotionThreshold(callCount: 10) == 'x', isFalse);
      expect(
        const JitPromotionThreshold(callCount: 10).hashCode,
        equals(const JitPromotionThreshold(callCount: 10).hashCode),
      );
    });
  });

  group('mode edges', () {
    test('descriptions for all modes', () {
      expect(
        CompilationMode.TreeWalking.description(),
        equals('Mode 1: Tree-walking interpretation (baseline)'),
      );
      expect(
        CompilationMode.AotNoProfile.description(),
        equals(
          'Mode 2: AOT-no-profile '
          '(typed → native, untyped → runtime calls)',
        ),
      );
      expect(
        CompilationMode.AotWithPgo.description(),
        equals(
          'Mode 3: AOT-with-PGO '
          '(speculation + deopt anchors from .ldp profile)',
        ),
      );
      expect(
        CompilationMode.Jit.description(),
        equals(
          'Mode 4: JIT tier-up '
          '(live type observations → native code in-process)',
        ),
      );
      expect(
        CompilationMode.JitThenAotWithPgo.description(),
        equals(
          'Mode 5: JIT-then-AOT-PGO '
          '(run JIT, save .ldp, AOT-compile for release)',
        ),
      );
    });

    test('displays for all modes', () {
      expect(CompilationMode.TreeWalking.toString(), equals('tree-walking'));
      expect(CompilationMode.AotWithPgo.toString(), equals('aot-with-pgo'));
      expect(
        CompilationMode.JitThenAotWithPgo.toString(),
        equals('jit-then-aot-pgo'),
      );
    });

    test('boundary compares at f32 precision like the reference', () {
      // 0.69999999 rounds to 0.7f32 → AOT (naive f64 says Jit).
      expect(
        CompilationMode.recommendedFor(const Partial(0.69999999)),
        equals(CompilationMode.AotNoProfile),
      );
      // Clearly below stays Jit on both sides.
      expect(
        CompilationMode.recommendedFor(const Partial(0.699999)),
        equals(CompilationMode.Jit),
      );
      // NaN is unordered → Jit.
      expect(
        CompilationMode.recommendedFor(Partial(double.nan)),
        equals(CompilationMode.Jit),
      );
    });
  });

  group('canonical edges', () {
    test('every remaining table arm', () {
      const cases = [
        // (frontend type, language, expected canonical or null)
        // Twig aliases + spellings.
        ('Integer', 'twig', 'i64'),
        ('Float', 'twig', 'f64'),
        ('Bool', 'twig', 'bool'),
        ('Nil', 'twig', 'nil'),
        ('Symbol', 'twig', 'symbol'),
        ('fn', 'twig', 'closure'),
        ('cons', 'twig', 'cons'),
        ('pair', 'twig', 'cons'),
        ('int', 'lispy', 'i64'),
        ('int', 'tetrad', 'i64'),
        ('int', 'algol', 'i64'),
        ('int', 'oct', 'i64'),
        ('int', 'TWIG', 'i64'), // language lowercased
        // TypeScript spellings + alias.
        ('symbol', 'typescript', 'symbol'),
        ('Function', 'typescript', 'closure'),
        ('(...args: any[]) => any', 'typescript', 'closure'),
        ('(...args: any[]) => any', 'typescript', 'closure'),
        ('bigint', 'typescript', null),
        ('number', 'ts', 'f64'),
        // Ruby spellings + aliases.
        ('String', 'ruby', 'str'),
        ('T::Boolean', 'ruby', 'bool'),
        ('Method', 'ruby', 'closure'),
        ('UnboundMethod', 'ruby', 'closure'),
        ('Integer', 'sorbet', 'i64'),
        ('Integer', 'ruby-sorbet', 'i64'),
        // Hack spelling + alias.
        ('string', 'hack', 'str'),
        ('int', 'php', 'i64'),
        // Python spellings + alias.
        ('Int', 'python', 'i64'),
        ('Float', 'python', 'f64'),
        ('Bool', 'python', 'bool'),
        ('Str', 'python', 'str'),
        ('int', 'mypy', 'i64'),
        // Rust/C aliases.
        ('short', 'c', 'i16'),
        ('int', 'c', 'i32'),
        ('long', 'c', 'i32'),
        ('unsigned char', 'c', 'u8'),
        ('unsigned short', 'c', 'u16'),
        ('unsigned int', 'c', 'u32'),
        ('unsigned long', 'c', 'u32'),
        ('unsigned long long', 'c', 'u64'),
        ('float', 'c', 'f32'),
        ('double', 'c', 'f64'),
        ('char', 'c+', 'u8'),
        ('char', 'cpp', 'u8'),
        ('Widget', 'c', null),
      ];
      for (final (t, lang, want) in cases) {
        expect(mapFrontendType(t, lang), equals(want), reason: '($t, $lang)');
      }
    });

    test('canonical lists have expected contents', () {
      expect(numericTypes, hasLength(10));
      expect(
        numericTypes,
        equals([
          'i8',
          'i16',
          'i32',
          'i64',
          'u8',
          'u16',
          'u32',
          'u64',
          'f32',
          'f64',
        ]),
      );
      expect(primitiveTypes, equals(['bool', 'nil', 'symbol', 'str']));
      expect(allCanonicalTypes, hasLength(16));
      expect(allCanonicalTypes.contains('any'), isFalse);
    });
  });

  group('advisory edges', () {
    test('partially typed status interpolates the fraction', () {
      // Mixed hints at construction, no inference run: status is
      // PartiallyTyped, so advise classifies via fromFraction.
      final fn = iir.IIRFunction(
        name: 'mix',
        params: [],
        returnType: 'any',
        instructions: [
          iir.IIRInstr(
            op: 'const',
            dest: 'a',
            srcs: [iir.OpInt(1)],
            typeHint: 'i64',
          ),
          iir.IIRInstr(
            op: 'const',
            dest: 'b',
            srcs: [iir.OpInt(2)],
            typeHint: 'any',
          ),
        ],
      );
      final module = iir.IIRModule(name: 'm', language: 'twig')
        ..functions.add(fn);
      final adv = advise(module);
      expect(adv.functions[0].tier, equals(const Partial(0.5)));
      expect(adv.functions[0].typedFraction, equals(0.5));
      expect(adv.functions[0].mode, equals(CompilationMode.Jit));
      expect(adv.functions[0].jitThreshold.callCount, equals(55));
    });

    test('empty module advises fully typed aot', () {
      final module = iir.IIRModule(name: 'empty', language: 'twig');
      final adv = advise(module);
      expect(adv.moduleTier, equals(const FullyTyped()));
      expect(adv.recommendedMode, equals(CompilationMode.AotNoProfile));
      expect(adv.functions, isEmpty);
      expect(adv.warningCount, equals(0));
    });

    test('fully untyped functions filter', () {
      final typed = iir.IIRFunction(
        name: 't',
        params: [],
        returnType: 'void',
        instructions: [
          iir.IIRInstr(
            op: 'const',
            dest: 'a',
            srcs: [iir.OpInt(1)],
            typeHint: 'i64',
          ),
        ],
      );
      final untyped = iir.IIRFunction(
        name: 'u',
        params: [],
        returnType: 'void',
        instructions: [
          iir.IIRInstr(
            op: 'const',
            dest: 'b',
            srcs: [iir.OpVar('x')],
            typeHint: 'any',
          ),
        ],
      );
      final module = iir.IIRModule(name: 'm', language: 'twig')
        ..functions.addAll([typed, untyped]);
      final adv = advise(module);
      expect([
        for (final f in adv.fullyUntypedFunctions()) f.name,
      ], equals(['u']));
      expect([
        for (final f in adv.fullyTypedFunctions()) f.name,
      ], equals(['t']));
    });

    test('function summary pins widths exactly', () {
      const fa = FunctionAdvisory(
        name: 'my_fn',
        tier: Untyped(),
        mode: CompilationMode.Jit,
        jitThreshold: JitPromotionThreshold(callCount: 100),
        typedFraction: 0.0,
      );
      expect(
        fa.summary(),
        equals(
          'my_fn                           '
          'tier=Untyped             '
          'mode=jit                 '
          'jit=after-100-calls  typed=0%',
        ),
      );
    });

    test('long names are not padded', () {
      const fa = FunctionAdvisory(
        name: 'a_very_long_function_name_over_thirty',
        tier: Untyped(),
        mode: CompilationMode.Jit,
        jitThreshold: JitPromotionThreshold(callCount: 100),
        typedFraction: 0.0,
      );
      expect(
        fa.summary().startsWith('a_very_long_function_name_over_thirty  tier='),
        isTrue,
      );
    });

    test('summary pads astral names by scalar count', () {
      const fa = FunctionAdvisory(
        name: 'f🦀',
        tier: Untyped(),
        mode: CompilationMode.Jit,
        jitThreshold: JitPromotionThreshold(callCount: 100),
        typedFraction: 0.125,
      );
      final s = fa.summary();
      // 'f🦀' is 2 scalars → 28 spaces, then the tier field.
      expect(s.startsWith('f🦀${' ' * 28}  tier='), isTrue);
      expect(s, contains('typed=12%'));
    });

    test('compilation summary is exact', () {
      final adv = CompilationAdvisory(
        moduleName: 'm',
        moduleTier: const Partial(0.5),
        recommendedMode: CompilationMode.Jit,
        warningCount: 0,
        functions: const [
          FunctionAdvisory(
            name: 'f',
            tier: Partial(0.5),
            mode: CompilationMode.Jit,
            jitThreshold: JitPromotionThreshold(callCount: 55),
            typedFraction: 0.5,
          ),
        ],
      );
      final lines = adv.summary().split('\n');
      expect(lines, hasLength(2));
      expect(
        lines[0],
        equals('Module: m  tier=Partial(50%)  mode=jit  warnings=0'),
      );
      expect(lines[1], startsWith('  fn  f'));
    });

    test('advisory equality and hash codes', () {
      const fa = FunctionAdvisory(
        name: 'f',
        tier: Untyped(),
        mode: CompilationMode.Jit,
        jitThreshold: JitPromotionThreshold(callCount: 100),
        typedFraction: 0.0,
      );
      expect(
        fa ==
            const FunctionAdvisory(
              name: 'f',
              tier: Untyped(),
              mode: CompilationMode.Jit,
              jitThreshold: JitPromotionThreshold(callCount: 100),
              typedFraction: 0.0,
            ),
        isTrue,
      );
      expect(
        fa ==
            const FunctionAdvisory(
              name: 'g',
              tier: Untyped(),
              mode: CompilationMode.Jit,
              jitThreshold: JitPromotionThreshold(callCount: 100),
              typedFraction: 0.0,
            ),
        isFalse,
      );
      expect(
        fa ==
            const FunctionAdvisory(
              name: 'f',
              tier: FullyTyped(),
              mode: CompilationMode.Jit,
              jitThreshold: JitPromotionThreshold(callCount: 100),
              typedFraction: 0.0,
            ),
        isFalse,
      );
      expect(
        fa ==
            const FunctionAdvisory(
              name: 'f',
              tier: Untyped(),
              mode: CompilationMode.AotNoProfile,
              jitThreshold: JitPromotionThreshold(callCount: 100),
              typedFraction: 0.0,
            ),
        isFalse,
      );
      expect(
        fa ==
            const FunctionAdvisory(
              name: 'f',
              tier: Untyped(),
              mode: CompilationMode.Jit,
              jitThreshold: JitPromotionThreshold(callCount: 10),
              typedFraction: 0.0,
            ),
        isFalse,
      );
      expect(
        fa ==
            const FunctionAdvisory(
              name: 'f',
              tier: Untyped(),
              mode: CompilationMode.Jit,
              jitThreshold: JitPromotionThreshold(callCount: 100),
              typedFraction: 0.5,
            ),
        isFalse,
      );
      expect(fa == 'f', isFalse);
      expect(fa.hashCode, equals(fa.hashCode));

      CompilationAdvisory ca() => CompilationAdvisory(
        moduleName: 'm',
        moduleTier: const Untyped(),
        recommendedMode: CompilationMode.Jit,
        warningCount: 0,
        functions: const [fa],
      );
      expect(ca() == ca(), isTrue);
      expect(
        ca() ==
            CompilationAdvisory(
              moduleName: 'x',
              moduleTier: const Untyped(),
              recommendedMode: CompilationMode.Jit,
              warningCount: 0,
              functions: const [fa],
            ),
        isFalse,
      );
      expect(
        ca() ==
            CompilationAdvisory(
              moduleName: 'm',
              moduleTier: const FullyTyped(),
              recommendedMode: CompilationMode.Jit,
              warningCount: 0,
              functions: const [fa],
            ),
        isFalse,
      );
      expect(
        ca() ==
            CompilationAdvisory(
              moduleName: 'm',
              moduleTier: const Untyped(),
              recommendedMode: CompilationMode.AotNoProfile,
              warningCount: 0,
              functions: const [fa],
            ),
        isFalse,
      );
      expect(
        ca() ==
            CompilationAdvisory(
              moduleName: 'm',
              moduleTier: const Untyped(),
              recommendedMode: CompilationMode.Jit,
              warningCount: 3,
              functions: const [fa],
            ),
        isFalse,
      );
      expect(
        ca() ==
            CompilationAdvisory(
              moduleName: 'm',
              moduleTier: const Untyped(),
              recommendedMode: CompilationMode.Jit,
              warningCount: 0,
              functions: const [],
            ),
        isFalse,
      );
      const otherFa = FunctionAdvisory(
        name: 'g',
        tier: Untyped(),
        mode: CompilationMode.Jit,
        jitThreshold: JitPromotionThreshold(callCount: 100),
        typedFraction: 0.0,
      );
      expect(
        ca() ==
            CompilationAdvisory(
              moduleName: 'm',
              moduleTier: const Untyped(),
              recommendedMode: CompilationMode.Jit,
              warningCount: 0,
              functions: const [otherFa],
            ),
        isFalse,
      );
      expect(ca() == 'm', isFalse);
      expect(ca().hashCode, equals(ca().hashCode));
    });

    test('percent formats ties to even and specials', () {
      String pct(double f) => FunctionAdvisory(
        name: 'f',
        tier: const Untyped(),
        mode: CompilationMode.Jit,
        jitThreshold: const JitPromotionThreshold(callCount: 100),
        typedFraction: f,
      ).summary().split('typed=').last;
      expect(pct(0.125), equals('12%'));
      expect(pct(0.135), equals('14%'));
      expect(pct(0.126), equals('13%'));
      expect(pct(double.nan), equals('NaN%'));
      expect(pct(double.infinity), equals('inf%'));
      expect(pct(double.negativeInfinity), equals('-inf%'));
      expect(pct(1e16), equals('1000000000000000000%'));
      expect(pct(-0.125), equals('-12%'));
    });
  });
}
