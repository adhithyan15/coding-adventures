/// Property tests for `coding_adventures_drat_check`, using the
/// in-lane `pbt` package: text round-trips, deletion symmetry, RAT
/// vacuity, and budget shape — all with fixed seeds.
library;

import 'package:coding_adventures_drat_check/drat_check.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

int _code(int dimacs) => ((dimacs.abs() - 1) << 1) | (dimacs < 0 ? 1 : 0);

/// Signed DIMACS literals over variables 1..[nvars].
Gen<int> _lit(int nvars) =>
    Gen.tuple2(Gen.integer(BigInt.from(1), BigInt.from(nvars)), Gen.boolean())
        .map((t) => t.$2 ? t.$1.toInt() : -t.$1.toInt());

bool _litsEqual(List<int> a, List<int> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

void main() {
  group('properties', () {
    test('formula text round-trips', () {
      final gen = Gen.tuple2(
          Gen.integer(BigInt.zero, BigInt.from(4)),
          Gen.list(
              0, 5, Gen.list(0, 3, Gen.integer(BigInt.zero, BigInt.from(8)))));
      _check(
        'formula round-trip',
        checkProperty<(BigInt, List<List<BigInt>>)>(
          BigInt.from(2501),
          PbtOptions(numTests: 200, seed: BigInt.from(2501)),
          (rng) => gen.sample(rng),
          (input) {
            final nvars = input.$1.toInt();
            final clauses = <List<int>>[
              // Fold to in-range literals; with zero variables every
              // clause is empty (anything else is outside 0).
              for (final raw in input.$2)
                if (nvars == 0)
                  <int>[]
                else
                  [for (final b in raw) (b.toInt() % nvars) + 1]
            ];
            final text = StringBuffer('p cnf $nvars ${clauses.length}\n');
            for (final c in clauses) {
              text.writeAll([...c, 0], ' ');
              text.write('\n');
            }
            final f = parseFormula(text.toString(), 10);
            if (f.numVars != nvars) return false;
            if (f.clauses.length != clauses.length) return false;
            for (var i = 0; i < clauses.length; i++) {
              if (!_litsEqual(
                  f.clauses[i], [for (final l in clauses[i]) _code(l)])) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('proof text round-trips one step per line', () {
      final step = Gen.tuple2(Gen.boolean(), Gen.list(0, 3, _lit(4)));
      final gen = Gen.list(0, 5, step);
      _check(
        'proof round-trip',
        checkProperty<List<(bool, List<int>)>>(
          BigInt.from(2502),
          PbtOptions(numTests: 200, seed: BigInt.from(2502)),
          (rng) => gen.sample(rng),
          (input) {
            final buf = StringBuffer();
            for (final s in input) {
              buf.write('${s.$1 ? 'd ' : ''}${[...s.$2, 0].join(' ')}\n');
            }
            final steps = parseProof(buf.toString(), 10);
            if (steps.length != input.length) return false;
            for (var i = 0; i < input.length; i++) {
              final wantKind = input[i].$1 ? StepKind.delete : StepKind.add;
              if (steps[i].kind != wantKind) return false;
              if (!_litsEqual(
                  steps[i].lits, [for (final l in input[i].$2) _code(l)])) {
                return false;
              }
              if (steps[i].line != i + 1) return false;
            }
            return true;
          },
        ),
      );
    });

    test('deletion removes exactly what was added', () {
      final gen = Gen.list(0, 7, Gen.list(0, 3, _lit(4)));
      _check(
        'deletion symmetry',
        checkProperty<List<List<int>>>(
          BigInt.from(2503),
          PbtOptions(numTests: 100, seed: BigInt.from(2503)),
          (rng) => gen.sample(rng),
          (input) {
            final db = Database(4, 0x7FFFFFFFFFFFFFFF);
            final added = <List<int>>[];
            for (final raw in input) {
              final clause = [for (final l in raw) _code(l)];
              db.add(clause);
              added.add(clause);
            }
            for (final clause in added.reversed) {
              if (!db.delete(clause)) return false;
            }
            for (final clause in added) {
              if (db.delete(clause)) return false;
            }
            if (db.empties != 0) return false;
            if (db.isRup([])) return false;
            if (db.isRup([_code(1)])) return false;
            return db.isRup([_code(1), _code(-1)]);
          },
        ),
      );
    });

    test('rat holds vacuously with no partners', () {
      final gen = Gen.list(1, 3, _lit(4));
      _check(
        'rat vacuity',
        checkProperty<List<int>>(
          BigInt.from(2504),
          PbtOptions(numTests: 50, seed: BigInt.from(2504)),
          (rng) => gen.sample(rng),
          (input) {
            final db = Database(4, 0x7FFFFFFFFFFFFFFF);
            final lemma = [for (final l in input) _code(l)];
            return db.isRat(lemma) && !db.isRat([]);
          },
        ),
      );
    });

    test('budget shape over random refutations', () {
      final gen = Gen.tuple3(
          Gen.integer(BigInt.one, BigInt.from(3)),
          Gen.integer(BigInt.one, BigInt.from(3)),
          Gen.list(0, 3, Gen.list(0, 2, _lit(3))));
      _check(
        'budget shape',
        checkProperty<(BigInt, BigInt, List<List<int>>)>(
          BigInt.from(2505),
          PbtOptions(numTests: 60, seed: BigInt.from(2505)),
          (rng) => gen.sample(rng),
          (input) {
            final nvars = input.$1.toInt();
            final u = (input.$2.toInt() % nvars) + 1;
            final formula = 'p cnf $nvars 2\n$u 0\n${-u} 0\n';
            final buf = StringBuffer();
            for (final raw in input.$3) {
              final lits = [
                for (final l in raw)
                  (((l.abs() - 1) % nvars) + 1) * (l < 0 ? -1 : 1)
              ];
              buf.write('${[...lits, 0].join(' ')}\n');
            }
            buf.write('0\n');
            final proof = buf.toString();
            final full = checkDrat(formula, proof);
            final roomy = checkDratWithLimits(
                formula, proof, Limits(maxWork: full.work + 1));
            if (roomy != full) return false;
            if (full.work > 0) {
              try {
                checkDratWithLimits(
                    formula, proof, Limits(maxWork: full.work - 1));
                return false; // less room must not accept
              } on ResourceLimit {
                return true;
              }
            }
            return true;
          },
        ),
      );
    });
  });
}
