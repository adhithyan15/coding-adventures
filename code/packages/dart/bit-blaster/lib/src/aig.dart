/// And-inverter graphs: circuits of two-input AND gates and
/// inverters, structurally hashed, with 64-way simulation.
library;

/// A possibly-inverted reference to an AIG node:
/// `2·node + complement`.
final class Edge implements Comparable<Edge> {
  const Edge._(this._code);

  /// The constant `false`.
  static const Edge False = Edge._(0);

  /// The constant `true`.
  static const Edge True = Edge._(1);

  /// The edge for a Boolean constant.
  static Edge constant(bool value) => value ? Edge.True : Edge.False;

  /// The edge for [node], inverted when [complemented].
  static Edge _new(int node, bool complemented) {
    // coverage:ignore-line
    if (node >= (1 << 31)) throw RangeError('AIG exceeds 2^31 nodes');
    return Edge._((node << 1) | (complemented ? 1 : 0));
  }

  final int _code;

  /// The node this edge points at.
  int node() => _code >> 1;

  /// Whether the edge carries an inverter.
  bool isComplemented() => _code & 1 == 1;

  /// Whether the edge is one of the two constants.
  bool isConstant() => node() == 0;

  /// Adds (or removes) an inverter.
  Edge negate() => Edge._(_code ^ 1);

  @override
  bool operator ==(Object other) => other is Edge && other._code == _code;

  @override
  int get hashCode => _code.hashCode;

  @override
  int compareTo(Edge other) => _code.compareTo(other._code);

  @override
  String toString() => 'Edge($_code)';
}

/// What a node is.
sealed class Node {
  const Node();
}

/// Node 0, the constant `false`.
final class NodeFalse extends Node {
  const NodeFalse();

  @override
  bool operator ==(Object other) => other is NodeFalse;

  @override
  int get hashCode => 0xfa15e;
}

/// The `i`-th input.
final class NodeInput extends Node {
  const NodeInput(this.index);

  final int index;

  @override
  bool operator ==(Object other) => other is NodeInput && other.index == index;

  @override
  int get hashCode => index.hashCode;
}

/// The AND of two edges, in canonical order (first ≤ second).
final class NodeAnd extends Node {
  const NodeAnd(this.a, this.b);

  final Edge a;
  final Edge b;

  @override
  bool operator ==(Object other) =>
      other is NodeAnd && other.a == a && other.b == b;

  @override
  int get hashCode => Object.hash(a, b);
}

/// An and-inverter graph.
class Aig {
  Aig()
      : nodes = [const NodeFalse()],
        inputNodes = [],
        strash = {};

  Aig._(
      {required this.nodes,
      required this.inputNodes,
      required this.strash,
      required this.andCalls});

  /// A copy: nodes, inputs, structural hash and call count.
  Aig clone() => Aig._(
        nodes: List<Node>.of(nodes),
        inputNodes: List<int>.of(inputNodes),
        strash: Map<(Edge, Edge), int>.of(strash),
        andCalls: andCalls,
      );

  final List<Node> nodes;

  /// `inputNodes[i]` is the node of input `i`.
  final List<int> inputNodes;

  /// Structural hash: operands → existing AND node.
  final Map<(Edge, Edge), int> strash;

  /// How many times [and] has been called, including calls that
  /// simplified away or hit the structural hash. Node count measures
  /// the circuit; this measures the *work* of building it, which a
  /// caller facing hostile input can bound.
  int andCalls = 0;

  /// A fresh input. Inputs are numbered `0, 1, 2, …` in creation
  /// order.
  Edge input() {
    final node = nodes.length;
    nodes.add(NodeInput(inputNodes.length));
    inputNodes.add(node);
    return Edge._new(node, false);
  }

  /// Number of inputs.
  int numInputs() => inputNodes.length;

  /// The (positive) edge of input `i`, if it exists.
  Edge? inputEdge(int i) =>
      i >= 0 && i < inputNodes.length ? Edge._new(inputNodes[i], false) : null;

  /// Number of nodes (the constant, inputs and ANDs).
  int numNodes() => nodes.length;

  /// Number of AND gates.
  int numAnds() => nodes.length - 1 - inputNodes.length;

  /// Number of [and] calls so far (the work of construction).
  int numAndCalls() => andCalls;

  /// What node [index] is.
  Node node(int index) => nodes[index];

  /// `a ∧ b`, simplified and structurally hashed.
  Edge and(Edge a, Edge b) {
    andCalls += 1;
    var first = a;
    var second = b;
    if (first.compareTo(second) > 0) {
      final t = first;
      first = second;
      second = t;
    }
    // Smallest edge first, so constants (node 0) come first.
    if (first == Edge.False) {
      return Edge.False;
    }
    if (first == Edge.True) {
      return second;
    }
    if (first == second) {
      return first;
    }
    if (first == second.negate()) {
      return Edge.False;
    }
    final hit = strash[(first, second)];
    if (hit != null) {
      return Edge._new(hit, false);
    }
    final node = nodes.length;
    nodes.add(NodeAnd(first, second));
    strash[(first, second)] = node;
    return Edge._new(node, false);
  }

  /// `a ∨ b = ¬(¬a ∧ ¬b)` (De Morgan).
  Edge or(Edge a, Edge b) => and(a.negate(), b.negate()).negate();

  /// `a ⊕ b = (a ∨ b) ∧ ¬(a ∧ b)`: three AND gates.
  Edge xor(Edge a, Edge b) {
    final either = or(a, b);
    final both = and(a, b);
    return and(either, both.negate());
  }

  /// `a ⇔ b`, the complement of XOR.
  Edge xnor(Edge a, Edge b) => xor(a, b).negate();

  /// `a ⇒ b = ¬a ∨ b`.
  Edge implies(Edge a, Edge b) => or(a.negate(), b);

  /// `if s then t else e = (s ∧ t) ∨ (¬s ∧ e)`.
  Edge mux(Edge s, Edge t, Edge e) {
    if (t == e) {
      return t;
    }
    final whenTrue = and(s, t);
    final whenFalse = and(s.negate(), e);
    return or(whenTrue, whenFalse);
  }

  /// The AND of many edges (`TRUE` for none).
  Edge andAll(List<Edge> edges) {
    var acc = Edge.True;
    for (final e in edges) {
      acc = and(acc, e);
    }
    return acc;
  }

  /// The OR of many edges (`FALSE` for none).
  Edge orAll(List<Edge> edges) {
    var acc = Edge.False;
    for (final e in edges) {
      acc = or(acc, e);
    }
    return acc;
  }

  /// Evaluates every node on 64 input patterns at once.
  ///
  /// `inputs[i]` holds input `i`'s value in each of 64 patterns, one
  /// per bit. The result holds every node's 64 values, indexed by
  /// node; read an edge's values with [edgeValue]. Nodes are
  /// evaluated in index order, which is topological.
  List<int> simulate(List<int> inputs) {
    if (inputs.length < numInputs()) {
      throw ArgumentError('one input word per input is required');
    }
    final values = <int>[];
    for (final node in nodes) {
      final int v;
      switch (node) {
        case NodeFalse():
          v = 0;
        case NodeInput(:final index):
          v = inputs[index];
        case NodeAnd(:final a, :final b):
          v = edgeValue(values, a) & edgeValue(values, b);
      }
      values.add(v);
    }
    return values;
  }

  /// Evaluates one edge on one input assignment.
  bool eval(Edge edge, List<bool> inputs) {
    final words = [for (final b in inputs) b ? 1 : 0];
    final values = simulate(words);
    return edgeValue(values, edge) & 1 == 1;
  }
}

/// The 64 simulated values of [edge], given every node's values.
int edgeValue(List<int> values, Edge edge) {
  final v = values[edge.node()];
  return edge.isComplemented() ? ~v : v;
}
