/// Iterative destruction for AST ownership boundaries — ported
/// as a documented no-op.
///
/// The reference walks the tree with an explicit work stack because
/// Rust's derived drop recurses (a deep tree can overflow a small
/// caller stack on destruction). Dart has no destructors: dropping
/// the last reference lets the tracing collector reclaim the tree
/// without recursion. There is nothing to do here, and this function
/// exists only so the call graph ports 1:1 — future Dart passes that
/// reject a candidate or replace an intermediate program call it
/// exactly where the reference does.
library;

import 'program.dart';

/// Consume and destroy [program]. A no-op: the collector reclaims
/// the (now unreferenced) tree without recursive calls.
void disposeProgram(Program program) {}
