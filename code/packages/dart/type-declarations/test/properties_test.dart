/// Property tests for `coding_adventures_type_declarations`,
/// using the in-lane `pbt` package: alias-resolution idempotence and
/// termination, union-variant agreement, hint totality and agreement,
/// constructor defaults, and annotated-tree helper agreement — all
/// with fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_type_declarations/type_declarations.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<int> smallInt(int lo, int hi) =>
    Gen.integer(BigInt.from(lo), BigInt.from(hi)).map((i) => i.toInt());

/// A random small kind drawn from an integer seed.
KindDecl kindFromInt(int seed) {
  switch (seed % 11) {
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
      return NamedKind('N${seed % 5}');
    case 7:
      return FunctionKind(arity: seed % 4);
    case 8:
      return const AnyKind();
    case 9:
      return NamedKind('M${seed % 3}');
    default:
      return FunctionKind(arity: seed % 8);
  }
}

/// A random alias table: `A<i> -> kindFromInt(seed + i)`.
TypeDeclarations tableFromSeed(int seed, int size) {
  final d = TypeDeclarations('twig');
  for (var i = 0; i < size; i++) {
    d.namedTypes['A$i'] = AliasDecl(target: kindFromInt(seed + i * 7));
  }
  return d;
}

void main() {
  group('properties', () {
    test('resolve is idempotent', () {
      check(
        'resolve-idempotent',
        checkProperty<int>(
          BigInt.from(5581),
          PbtOptions(numTests: 200, seed: BigInt.from(5581)),
          (rng) => smallInt(0, 1000000).sample(rng),
          (seed) {
            final d = tableFromSeed(seed, 1 + seed % 6);
            final query = kindFromInt(seed ~/ 3);
            final once = d.resolve(query);
            return d.resolve(once) == once;
          },
        ),
      );
    });

    test('resolve terminates on hostile chains', () {
      check(
        'resolve-terminates',
        checkProperty<int>(
          BigInt.from(5582),
          PbtOptions(numTests: 100, seed: BigInt.from(5582)),
          (rng) => smallInt(0, 200).sample(rng),
          (length) {
            // Cycles and 200-deep chains must terminate (depth guard
            // yields Any past 33 advances).
            final d = TypeDeclarations('twig');
            for (var i = 0; i < length; i++) {
              d.namedTypes['A$i'] =
                  AliasDecl(target: NamedKind('A${(i + 1) % 7}'));
            }
            final out = d.resolve(const NamedKind('A0'));
            return out is AnyKind || out is NamedKind;
          },
        ),
      );
    });

    test('resolve never returns an alias-bound Named', () {
      check(
        'resolve-sound',
        checkProperty<int>(
          BigInt.from(5583),
          PbtOptions(numTests: 200, seed: BigInt.from(5583)),
          (rng) => smallInt(0, 1000000).sample(rng),
          (seed) {
            final d = tableFromSeed(seed, 1 + seed % 6);
            final out = d.resolve(kindFromInt(seed ~/ 5));
            // A resolved Named either is unregistered or points at a
            // non-alias declaration — never a live Alias edge.
            if (out is! NamedKind) return true;
            final decl = d.namedTypes[out.name];
            return decl == null || decl is! AliasDecl;
          },
        ),
      );
    });

    test('union variants agree with manual lookup', () {
      check(
        'union-agreement',
        checkProperty<int>(
          BigInt.from(5584),
          PbtOptions(numTests: 100, seed: BigInt.from(5584)),
          (rng) => smallInt(0, 100).sample(rng),
          (seed) {
            final d = TypeDeclarations('twig');
            final variants = [
              for (var i = 0; i < seed % 5; i++)
                VariantDecl(name: 'V$i', fields: const [])
            ];
            d.namedTypes['U'] = UnionDecl(variants: variants);
            final got = d.unionVariants('U');
            if (got == null) return false;
            if (got.length != variants.length) return false;
            for (var i = 0; i < got.length; i++) {
              if (got[i] != variants[i].name) return false;
            }
            return d.unionVariants('Missing') == null;
          },
        ),
      );
    });

    test('every kind maps to a non-empty hint', () {
      check(
        'hint-totality',
        checkProperty<int>(
          BigInt.from(5585),
          PbtOptions(numTests: 100, seed: BigInt.from(5585)),
          (rng) => smallInt(0, 1000000).sample(rng),
          (seed) => kindFromInt(seed).toIirHint().isNotEmpty,
        ),
      );
    });

    test('concrete agreement', () {
      check(
        'concrete-agreement',
        checkProperty<int>(
          BigInt.from(5586),
          PbtOptions(numTests: 100, seed: BigInt.from(5586)),
          (rng) => smallInt(0, 1000000).sample(rng),
          (seed) {
            final k = kindFromInt(seed);
            return k.isConcreteHint() == (k.toIirHint() != 'any');
          },
        ),
      );
    });

    test('fresh declarations start empty and unmoded', () {
      check(
        'fresh-defaults',
        checkProperty<int>(
          BigInt.from(5587),
          PbtOptions(numTests: 20, seed: BigInt.from(5587)),
          (rng) => smallInt(0, 100).sample(rng),
          (seed) {
            final d = TypeDeclarations('lang$seed');
            return d.language == 'lang$seed' &&
                d.namedTypes.isEmpty &&
                d.globals.isEmpty &&
                d.typedMode == null;
          },
        ),
      );
    });

    test('annotated helpers agree', () {
      check(
        'annotated-agreement',
        checkProperty<int>(
          BigInt.from(5588),
          PbtOptions(numTests: 100, seed: BigInt.from(5588)),
          (rng) => smallInt(0, 1000).sample(rng),
          (seed) {
            final kids = <AnnotatedChild>[
              for (var i = 0; i < seed % 4; i++)
                AnnotatedNode(ruleName: 'r$i', kind: kindFromInt(seed + i))
                    .toChild(),
              if (seed.isEven) const TokenChild(text: '(', line: 1, column: 1),
            ];
            final root = AnnotatedNode(
                ruleName: 'root', kind: kindFromInt(seed), children: kids);
            // nodeChildren skips exactly the token leaves.
            final nodes = root.nodeChildren();
            final wantNodes = kids.whereType<NodeChild>().length;
            if (nodes.length != wantNodes) return false;
            // childNode finds the first match or null.
            for (var i = 0; i < seed % 4; i++) {
              if (root.childNode('r$i') == null) return false;
            }
            if (root.childNode('missing') != null) return false;
            // iirHint delegates to the kind.
            return root.iirHint() == root.kind.toIirHint();
          },
        ),
      );
    });
  });
}

extension on AnnotatedNode {
  NodeChild toChild() => NodeChild(this);
}
