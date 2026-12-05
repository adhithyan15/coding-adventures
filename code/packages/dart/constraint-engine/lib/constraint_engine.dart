/// Pluggable solver tactics for the Constraint-VM.
///
/// The Dart lane of the Rust `constraint-engine` crate: the engine
/// entry point with SAT (CDCL), LIA (Cooper) and certified QF_BV
/// (bit-blasting) tactics.
library;

export 'src/bv.dart';
export 'src/engine.dart';
export 'src/lia.dart';
export 'src/sat.dart';
