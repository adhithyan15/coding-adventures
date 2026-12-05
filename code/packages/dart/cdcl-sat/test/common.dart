/// Helpers shared by the integration tests: a deterministic
/// generator, random formulas, brute force, and pigeonhole
/// instances.
library;

import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart';

/// Remainder of the `u64` bit pattern [state] modulo [n].
///
/// Dart's `%` on a negative dividend does not match `u64` remainder,
/// so a negative state (high bit set) is reduced via
/// `2^64 mod n`, computed without overflow.
int u64mod(int state, int n) {
  if (state >= 0) {
    return state % n;
  }
  final p32 = (1 << 32) % n;
  final p = (p32 * p32) % n;
  return (p + state) % n;
}

/// xorshift64: a tiny deterministic generator, so failures reproduce
/// and the crate needs no dependencies.
///
/// The state is the reference's `u64` bit pattern in a signed int
/// (literals that do not fit int64 are written as their signed
/// two's-complement value); `>>>` keeps the right shift logical and
/// [u64mod] keeps remainders exact.
class Rng {
  Rng(this.state);

  int state;

  int next() {
    state ^= state << 13;
    state ^= state >>> 7;
    state ^= state << 17;
    return state;
  }

  int below(int n) => u64mod(next(), n);

  Lit lit(int vars) => Var.fromIndex(below(vars)).lit(next() & 1 == 1);
}

/// A random formula over [vars] variables: mostly 3-literal clauses,
/// with some 1-, 2- and 4-literal ones so units and binaries are
/// exercised too.
Cnf randomCnf(Rng rng, int vars, int clauses) {
  final cnf = Cnf.empty(vars);
  for (var i = 0; i < clauses; i++) {
    final int width;
    switch (rng.below(10)) {
      case 0:
        width = 1;
      case 1 || 2:
        width = 2;
      case 3:
        width = 4;
      default:
        width = 3;
    }
    cnf.addClause([for (var j = 0; j < width; j++) rng.lit(vars)]);
  }
  return cnf;
}

/// Every assignment of the formula's variables, as bit patterns.
bool bruteForceSat(Cnf cnf, List<Lit> fixed) {
  final n = cnf.numVars;
  for (var bits = 0; bits < (1 << n); bits++) {
    final a = [for (var i = 0; i < n; i++) bits >> i & 1 == 1];
    if (fixed.every((l) => a[l.variable.index] != l.isNegated()) &&
        cnf.isSatisfiedBy(a)) {
      return true;
    }
  }
  return false;
}

/// PHP(n+1, n): n+1 pigeons in n holes, one pigeon per hole. Always
/// UNSAT, and exponentially hard for resolution, so it makes the
/// solver learn, backjump, restart and reduce its database for real.
Cnf pigeonhole(int holes) {
  final pigeons = holes + 1;
  Var x(int p, int h) => Var.fromIndex(p * holes + h);
  final cnf = Cnf.empty(pigeons * holes);
  for (var p = 0; p < pigeons; p++) {
    cnf.addClause([for (var h = 0; h < holes; h++) x(p, h).positive()]);
  }
  for (var h = 0; h < holes; h++) {
    for (var p = 0; p < pigeons; p++) {
      for (var q = p + 1; q < pigeons; q++) {
        cnf.addClause([x(p, h).negative(), x(q, h).negative()]);
      }
    }
  }
  return cnf;
}
