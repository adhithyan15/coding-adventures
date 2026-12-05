/// Tseitin encoding: circuits to clauses, in linear size.
///
/// Every gate gets its own variable and three clauses; inverted
/// edges cost nothing. Only the cone of the requested edge is
/// encoded, only once, via an explicit stack (no recursion).
library;

import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart' as sat;

import 'aig.dart';

/// Something clauses can be written into: a solver or a CNF formula.
///
/// The reference declares this as a trait on the solver and formula
/// types; Dart cannot add an interface to another package's classes,
/// so the two adapters below carry the implementations.
abstract class ClauseSink {
  /// A fresh variable.
  sat.Var freshVar();

  /// Adds a clause.
  void add(List<sat.Lit> clause);
}

/// A [ClauseSink] writing into a solver.
class SolverSink implements ClauseSink {
  SolverSink(this.solver);

  final sat.Solver solver;

  @override
  sat.Var freshVar() => solver.newVar();

  @override
  void add(List<sat.Lit> clause) {
    solver.addClause(clause);
  }
}

/// A [ClauseSink] writing into a CNF formula.
class CnfSink implements ClauseSink {
  CnfSink(this.cnf);

  final sat.Cnf cnf;

  @override
  sat.Var freshVar() {
    cnf.numVars += 1;
    return sat.Var.fromIndex(cnf.numVars - 1);
  }

  @override
  void add(List<sat.Lit> clause) {
    cnf.addClause(clause);
  }
}

/// The incremental Tseitin encoder for one AIG.
class Tseitin {
  Tseitin();

  /// The SAT variable of each AIG node, once encoded.
  final List<sat.Var?> varOf = [];

  /// The SAT variable of AIG node [node], if it has been encoded.
  sat.Var? nodeVar(int node) =>
      node >= 0 && node < varOf.length ? varOf[node] : null;

  /// The SAT literal of [edge], encoding its cone into [sink] first.
  sat.Lit lit(Aig aig, Edge edge, ClauseSink sink) {
    while (varOf.length < aig.numNodes()) {
      varOf.add(null);
    }
    // Post-order walk: a node is encoded once both operands are.
    final stack = [edge.node()];
    while (stack.isNotEmpty) {
      final n = stack.last;
      if (varOf[n] != null) {
        stack.removeLast();
        continue;
      }
      switch (aig.node(n)) {
        case NodeFalse():
          final v = sink.freshVar();
          sink.add([v.negative()]); // the constant node is false
          varOf[n] = v;
          stack.removeLast();
        case NodeInput():
          varOf[n] = sink.freshVar();
          stack.removeLast();
        case NodeAnd(:final a, :final b):
          final pending = <int>[];
          if (varOf[a.node()] == null) {
            pending.add(a.node());
          }
          if (varOf[b.node()] == null) {
            pending.add(b.node());
          }
          if (pending.isNotEmpty) {
            stack.addAll(pending);
            continue;
          }
          final out = sink.freshVar();
          final la = _edgeLit(a);
          final lb = _edgeLit(b);
          sink.add([out.negative(), la]);
          sink.add([out.negative(), lb]);
          sink.add([out.positive(), la.negate(), lb.negate()]);
          varOf[n] = out;
          stack.removeLast();
      }
    }
    return _edgeLit(edge);
  }

  /// Asserts that [edge] is true: encodes its cone and adds it as a
  /// unit clause.
  void assertTrue(Aig aig, Edge edge, ClauseSink sink) {
    final l = lit(aig, edge, sink);
    sink.add([l]);
  }

  /// The literal of an edge whose node is already encoded.
  sat.Lit _edgeLit(Edge edge) {
    final v = varOf[edge.node()]!;
    return v.lit(edge.isComplemented());
  }

  /// Reads the value of AIG input [input] out of a solver model, if
  /// that input was encoded. (An input outside every asserted cone
  /// is unconstrained; callers usually treat it as `false`.)
  bool? inputValue(Aig aig, int input, List<bool> model) {
    final e = aig.inputEdge(input);
    if (e == null) {
      return null;
    }
    final v = nodeVar(e.node());
    if (v == null) {
      return null;
    }
    return v.index < model.length ? model[v.index] : null;
  }
}
