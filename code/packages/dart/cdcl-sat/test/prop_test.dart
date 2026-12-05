/// Property tests for `coding_adventures_cdcl_sat`, using the
/// in-lane `pbt` package: DIMACS round-trips, solver-vs-brute-force
/// agreement with model and core soundness, and determinism — all
/// with fixed seeds.
library;

import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

import 'common.dart' show bruteForceSat;

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Cnf _cnfOf(int nvars, List<List<int>> raw) {
  final cnf = Cnf.empty(nvars);
  for (final c in raw) {
    cnf.addClause([for (final d in c) Lit.fromDimacs(d)!]);
  }
  return cnf;
}

bool _modelsEqual(List<bool> a, List<bool> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

void main() {
  group('properties', () {
    test('dimacs text round-trips', () {
      final gen = Gen.tuple2(
          Gen.integer(BigInt.from(1), BigInt.from(6)),
          Gen.list(
              0, 6, Gen.list(0, 4, Gen.integer(BigInt.zero, BigInt.from(11)))));
      _check(
        'dimacs round-trip',
        checkProperty<(BigInt, List<List<BigInt>>)>(
          BigInt.from(2601),
          PbtOptions(numTests: 200, seed: BigInt.from(2601)),
          (rng) => gen.sample(rng),
          (input) {
            final nvars = input.$1.toInt();
            final clauses = <List<int>>[
              for (final raw in input.$2)
                [
                  for (final b in raw)
                    ((b.toInt() % nvars) + 1) * (b.toInt().isEven ? 1 : -1)
                ]
            ];
            final cnf = _cnfOf(nvars, clauses);
            final back = parseDimacs(writeDimacs(cnf));
            return back == cnf;
          },
        ),
      );
    });

    test('solve agrees with brute force, models verify', () {
      final gen = Gen.tuple2(
          Gen.integer(BigInt.from(1), BigInt.from(9)),
          Gen.list(0, 12,
              Gen.list(0, 3, Gen.integer(BigInt.zero, BigInt.from(17)))));
      _check(
        'solve vs brute force',
        checkProperty<(BigInt, List<List<BigInt>>)>(
          BigInt.from(2602),
          PbtOptions(numTests: 300, seed: BigInt.from(2602)),
          (rng) => gen.sample(rng),
          (input) {
            final nvars = input.$1.toInt();
            final raw = <List<int>>[
              for (final c in input.$2)
                [
                  for (final b in c)
                    ((b.toInt() % nvars) + 1) * (b.toInt().isEven ? 1 : -1)
                ]
            ];
            final cnf = _cnfOf(nvars, raw);
            final expected = bruteForceSat(cnf, []);
            final s = Solver.fromCnf(cnf);
            switch (s.solve()) {
              case SolveResult.Sat:
                return expected && cnf.isSatisfiedBy(s.model());
              case SolveResult.Unsat:
                return !expected;
              case SolveResult.Unknown:
                return false; // no budget was set
            }
          },
        ),
      );
    });

    test('assumption cores are sound', () {
      final gen = Gen.tuple3(
          Gen.integer(BigInt.from(2), BigInt.from(8)),
          Gen.list(
              0, 10, Gen.list(0, 3, Gen.integer(BigInt.zero, BigInt.from(15)))),
          Gen.list(0, 3, Gen.integer(BigInt.zero, BigInt.from(15))));
      _check(
        'core soundness',
        checkProperty<(BigInt, List<List<BigInt>>, List<BigInt>)>(
          BigInt.from(2603),
          PbtOptions(numTests: 300, seed: BigInt.from(2603)),
          (rng) => gen.sample(rng),
          (input) {
            final nvars = input.$1.toInt();
            int fold(BigInt b) =>
                ((b.toInt() % nvars) + 1) * (b.toInt().isEven ? 1 : -1);
            final cnf = _cnfOf(nvars, [
              for (final c in input.$2) [for (final b in c) fold(b)]
            ]);
            final assumptions = [
              for (final b in input.$3) Lit.fromDimacs(fold(b))!
            ];
            final expected = bruteForceSat(cnf, assumptions);
            final s = Solver.fromCnf(cnf);
            switch (s.solveWithAssumptions(assumptions)) {
              case SolveResult.Sat:
                return expected &&
                    cnf.isSatisfiedBy(s.model()) &&
                    assumptions.every(
                        (l) => s.model()[l.variable.index] != l.isNegated());
              case SolveResult.Unsat:
                if (expected) {
                  return false;
                }
                final core = s.failedAssumptions();
                return core.every((l) => assumptions.contains(l)) &&
                    !bruteForceSat(cnf, core);
              case SolveResult.Unknown:
                return false;
            }
          },
        ),
      );
    });

    test('same formula same verdict model stats and proof', () {
      final gen = Gen.tuple2(
          Gen.integer(BigInt.from(1), BigInt.from(10)),
          Gen.list(0, 14,
              Gen.list(0, 3, Gen.integer(BigInt.zero, BigInt.from(19)))));
      _check(
        'determinism',
        checkProperty<(BigInt, List<List<BigInt>>)>(
          BigInt.from(2604),
          PbtOptions(numTests: 150, seed: BigInt.from(2604)),
          (rng) => gen.sample(rng),
          (input) {
            final nvars = input.$1.toInt();
            final cnf = _cnfOf(nvars, [
              for (final c in input.$2)
                [
                  for (final b in c)
                    ((b.toInt() % nvars) + 1) * (b.toInt().isEven ? 1 : -1)
                ]
            ]);
            final s1 = Solver.fromCnfWithProof(cnf);
            final r1 = s1.solve();
            final s2 = Solver.fromCnfWithProof(cnf);
            final r2 = s2.solve();
            return r1 == r2 &&
                _modelsEqual(s1.model(), s2.model()) &&
                s1.stats() == s2.stats() &&
                s1.proof()!.toDratText() == s2.proof()!.toDratText();
          },
        ),
      );
    });

    test('heap pops interleave in order', () {
      final gen = Gen.list(0, 30, Gen.integer(BigInt.zero, BigInt.from(99)));
      _check(
        'heap interleave',
        checkProperty<List<BigInt>>(
          BigInt.from(2605),
          PbtOptions(numTests: 150, seed: BigInt.from(2605)),
          (rng) => gen.sample(rng),
          (input) {
            // Even positions insert fresh variables, odd positions
            // bump and pop: the popped sequence stays ordered within
            // each drain.
            final activity = List<double>.filled(20, 0.0);
            final h = VarHeap();
            var inserted = 0;
            final drained = <double>[];
            for (var i = 0; i < input.length; i++) {
              final v = input[i].toInt() % 20;
              if (i.isEven && inserted < 20) {
                activity[inserted] = input[i].toDouble();
                h.insert(inserted, activity);
                inserted += 1;
              } else {
                activity[v] += 1.0;
                h.increased(v, activity);
                final top = h.popMax(activity);
                if (top != null) {
                  drained.add(activity[top]);
                }
              }
            }
            // Drain the rest: globally non-increasing from here.
            final tail = <double>[];
            while (true) {
              final top = h.popMax(activity);
              if (top == null) {
                break;
              }
              tail.add(activity[top]);
            }
            for (var i = 0; i + 1 < tail.length; i++) {
              if (tail[i] < tail[i + 1]) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });
  });
}
