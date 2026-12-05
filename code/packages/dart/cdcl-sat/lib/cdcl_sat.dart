/// A conflict-driven clause-learning SAT solver.
///
/// The Dart lane of the Rust `cdcl-sat` crate (VER09): two watched
/// literals, first-UIP learning, backjumping, VSIDS, Luby restarts,
/// assumptions, and DRAT proofs for the trusted kernel.
library;

export 'src/dimacs.dart';
export 'src/heap.dart';
export 'src/lit.dart';
export 'src/luby.dart';
export 'src/proof.dart';
export 'src/solver.dart';
