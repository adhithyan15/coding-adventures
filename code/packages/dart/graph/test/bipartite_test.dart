import 'dart:math';

import 'package:coding_adventures_graph/graph.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

// This oracle enumerates all assignments, without traversing the graph under
// test or using its coloring algorithm.
bool _canTwoColor(int size, Set<int> edges) {
  for (var assignment = 0; assignment < (1 << size); assignment++) {
    var valid = true;
    for (final edge in edges) {
      final left = edge ~/ size;
      final right = edge % size;
      if (((assignment >> left) & 1) == ((assignment >> right) & 1)) {
        valid = false;
        break;
      }
    }
    if (valid) {
      return true;
    }
  }
  return false;
}

bool _accepts(int size, Set<int> edges, bool result) =>
    result == _canTwoColor(size, edges);

int _key(int size, int left, int right) {
  final first = min(left, right);
  final second = max(left, right);
  return first * size + second;
}

class _Label {
  const _Label(this.id);

  final int id;

  @override
  bool operator ==(Object other) => other is _Label && other.id == id;

  @override
  int get hashCode => id.hashCode;

  @override
  String toString() => 'same-label';
}

void addBipartiteTests(Suite suite) {
  for (final repr in GraphRepr.values) {
    suite.add('bipartite/$repr/component-and-weight-cases', (ctx) {
      final graph = Graph<String>(repr);
      expect(isBipartite(graph)).toBeTruthy();
      graph.addNode('isolated');
      expect(isBipartite(graph)).toBeTruthy();
      graph.addEdge('a', 'b', 0);
      graph.addEdge('b', 'c');
      expect(isBipartite(graph)).toBeTruthy();
      graph.addEdge('c', 'a');
      expect(isBipartite(graph)).toBeFalsy();
      graph.removeEdge('c', 'a');
      expect(isBipartite(graph)).toBeTruthy();
      graph.addEdge('loop', 'loop', 0);
      expect(isBipartite(graph)).toBeFalsy();
      return const Pass();
    });

    suite.add('bipartite/$repr/equality-and-read-only', (ctx) {
      final graph = Graph<_Label>(repr);
      final a = _Label(1);
      final b = _Label(2);
      final c = _Label(3);
      graph.addEdge(a, b, 0);
      graph.addEdge(_Label(2), c);
      final beforeNodes = graph.nodes().toList();
      final beforeEdges = graph.edges().toList();
      expect(isBipartite(graph)).toBeTruthy();
      expect(graph.nodes().toList()).toEqual(beforeNodes);
      expect(graph.edges().toList()).toEqual(beforeEdges);
      graph.addEdge(c, _Label(1));
      expect(isBipartite(graph)).toBeFalsy();
      return const Pass();
    });

    suite.add('bipartite/$repr/finite-coloring-oracle', (ctx) {
      for (var size = 0; size <= 4; size++) {
        final possible = <(int, int)>[];
        for (var left = 0; left < size; left++) {
          for (var right = left; right < size; right++) {
            possible.add((left, right));
          }
        }
        for (var mask = 0; mask < (1 << possible.length); mask++) {
          final graph = Graph<int>(repr);
          for (var node = 0; node < size; node++) {
            graph.addNode(node);
          }
          final model = <int>{};
          for (var bit = 0; bit < possible.length; bit++) {
            if ((mask & (1 << bit)) != 0) {
              final (left, right) = possible[bit];
              model.add(_key(size, left, right));
              graph.addEdge(left, right, bit.isEven ? 0 : 1);
            }
          }
          expect(_accepts(size, model, isBipartite(graph))).toBeTruthy();
        }
      }
      return const Pass();
    });

    suite.add('bipartite/$repr/seeded-mutation-replay', (ctx) {
      const seed = 0xB1A4;
      final random = Random(seed);
      const size = 4;
      for (var history = 0; history < 64; history++) {
        final graph = Graph<int>(repr);
        for (var node = 0; node < size; node++) {
          graph.addNode(node);
        }
        final model = <int>{};
        for (var step = 0; step < 32; step++) {
          final left = random.nextInt(size);
          final right = random.nextInt(size);
          final key = _key(size, left, right);
          if (model.remove(key)) {
            graph.removeEdge(left, right);
          } else {
            model.add(key);
            graph.addEdge(left, right, step.isEven ? 0 : 1);
          }
          if (!_accepts(size, model, isBipartite(graph))) {
            throw BootstrapAssertionError(
              'seed=$seed repr=$repr history=$history step=$step edges=$model',
            );
          }
        }
      }
      return const Pass();
    });

    suite.add('bipartite/$repr/fabricated-wrong-result-rejected', (ctx) {
      final graph = Graph<int>(repr);
      graph.addEdge(0, 1);
      graph.addEdge(1, 2);
      graph.addEdge(2, 0);
      final model = <int>{_key(3, 0, 1), _key(3, 1, 2), _key(3, 2, 0)};
      final actual = isBipartite(graph);
      expect(_accepts(3, model, actual)).toBeTruthy();
      expect(_accepts(3, model, !actual)).toBeFalsy();
      return const Pass();
    });
  }

  suite.add('bipartite/deep-path-iterative', (ctx) {
    final graph = Graph<int>();
    for (var node = 0; node < 10000; node++) {
      graph.addEdge(node, node + 1, 0);
    }
    final beforeNodes = graph.nodes().length;
    final beforeEdges = graph.edges().length;
    expect(isBipartite(graph)).toBeTruthy();
    expect(graph.nodes().length).toBe(beforeNodes);
    expect(graph.edges().length).toBe(beforeEdges);
    graph.addEdge(10000, 0);
    expect(isBipartite(graph)).toBeFalsy();
    return const Pass();
  });
}
