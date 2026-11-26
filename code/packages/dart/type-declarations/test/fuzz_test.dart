/// Hostile-input fuzz campaign for
/// `coding_adventures_type_declarations`, using the in-lane `fuzz`
/// package: raw bytes decode into random alias tables (names, cycles,
/// deep chains) and queries. `resolve` must always terminate with a
/// sane value (never throw, never hang); resolution stays idempotent
/// and sound on every input. Fixed seed, so the campaign reproduces
/// exactly.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_type_declarations/type_declarations.dart';
import 'package:test/test.dart';

KindDecl kindFromByte(int b, int j) {
  switch ((b + j) % 10) {
    case 0:
      return const IntKind();
    case 1:
      return const BoolKind();
    case 2:
      return const NilKind();
    case 3:
      return const SymbolKind();
    case 4:
      return const StrKind();
    case 5:
      return const ListKind();
    case 6:
      return NamedKind('N${(b + j) % 8}');
    case 7:
      return FunctionKind(arity: (b + j) % 5);
    case 8:
      return const AnyKind();
    default:
      return NamedKind('M${(b + j) % 4}');
  }
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) return const OutcomePass();
  cov.recordEdge(input.length % 64);
  // First byte sizes the table (0..15 entries); the rest seed names
  // and targets. Names drawing from tiny pools force alias cycles.
  final size = input[0] % 16;
  final d = TypeDeclarations('twig');
  for (var i = 0; i < size && 1 + i < input.length; i++) {
    d.namedTypes['N${input[1 + i] % 8}'] =
        AliasDecl(target: kindFromByte(input[1 + i], i));
  }
  cov.recordEdge(100 + (d.namedTypes.length % 8));
  // A few adversarial shapes the byte stream may not produce: a
  // 200-deep linear chain and a direct self-cycle.
  for (var i = 0; i < 200; i++) {
    d.namedTypes['C$i'] = AliasDecl(target: NamedKind('C${i + 1}'));
  }
  d.namedTypes['SELF'] = const AliasDecl(target: NamedKind('SELF'));
  final queries = [
    const NamedKind('N0'),
    const NamedKind('MISSING'),
    const NamedKind('C0'),
    const NamedKind('SELF'),
    kindFromByte(input[0], 3),
  ];
  for (final q in queries) {
    cov.recordEdge(120 + ((q.hashCode & 0x7fffffff) % 8));
    late final KindDecl once;
    try {
      once = d.resolve(q);
    } catch (_) {
      return const OutcomeCrash('threw', ['resolve-threw']);
    }
    // Idempotence: resolving a resolved kind is a fixed point.
    if (d.resolve(once) != once) {
      return const OutcomeCrash('model-divergence', ['not-idempotent']);
    }
    // Soundness: a returned Named never points at a live Alias edge.
    if (once is NamedKind) {
      final decl = d.namedTypes[once.name];
      if (decl is AliasDecl) {
        return const OutcomeCrash('model-divergence', ['unsound']);
      }
    }
  }
  // unionVariants over whatever tables exist must agree with manual
  // lookup and never throw.
  d.namedTypes['U'] = UnionDecl(variants: [
    for (var i = 0; i < size % 4; i++)
      VariantDecl(name: 'V$i', fields: const [])
  ]);
  final vs = d.unionVariants('U');
  if (vs == null || vs.length != size % 4) {
    return const OutcomeCrash('model-divergence', ['union-disagree']);
  }
  if (d.unionVariants('MISSING') != null) {
    return const OutcomeCrash('model-divergence', ['union-disagree']);
  }
  return const OutcomePass();
}

void main() {
  test('fuzz hostile alias tables stay terminating and sound', () {
    final seeds = [
      Uint8List(0),
      Uint8List.fromList([0]),
      Uint8List.fromList(utf8.encode('twig')),
      Uint8List.fromList(List.filled(32, 0x41)),
      Uint8List.fromList(List.filled(64, 0xFF)),
      Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
    ];
    final report = fuzzTarget(
      seeds,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(5580)),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames.join(',')}')
            .join('\n'));
    expect(report.iterations, 2000);
  });
}
