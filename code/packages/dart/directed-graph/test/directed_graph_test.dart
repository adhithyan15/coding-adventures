import 'dart:io';

import 'package:coding_adventures_directed_graph/directed_graph.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

void _expectThrows<E extends Object>(void Function() fn) {
  try {
    fn();
  } on E {
    return;
  }
  throw BootstrapAssertionError('expected $E to be thrown');
}

void _expectSetEquals(Set<String> actual, Set<String> expected) {
  expect(actual.length).toBe(expected.length);
  for (final item in expected) {
    expect(actual).toContain(item);
  }
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('Graph/supports_nodes_and_edges', (ctx) {
      final graph = Graph();
      graph.addEdge('A', 'B');

      expect(graph.hasNode('A')).toBeTruthy();
      expect(graph.hasNode('B')).toBeTruthy();
      expect(graph.hasEdge('A', 'B')).toBeTruthy();
      expect(graph.predecessors('B')).toEqual(['A']);
      expect(graph.successors('A')).toEqual(['B']);
      return const Pass();
    })
    ..add('Graph/topological_sort_orders_dependencies', (ctx) {
      final graph = Graph();
      graph.addEdge('compile', 'parse');
      graph.addEdge('compile', 'typecheck');
      graph.addEdge('link', 'compile');

      expect(
        graph.topologicalSort(),
      ).toEqual(['link', 'compile', 'parse', 'typecheck']);
      return const Pass();
    })
    ..add('Graph/detects_cycles', (ctx) {
      final graph = Graph();
      graph.addEdge('A', 'B');
      graph.addEdge('B', 'C');
      graph.addEdge('C', 'A');

      expect(graph.hasCycle()).toBeTruthy();
      _expectThrows<CycleError>(() => graph.topologicalSort());
      return const Pass();
    })
    ..add('Graph/computes_transitive_closure_and_dependents', (ctx) {
      final graph = Graph();
      graph.addEdge('A', 'B');
      graph.addEdge('B', 'C');
      graph.addEdge('D', 'B');

      _expectSetEquals(graph.transitiveClosure('A'), {'B', 'C'});
      _expectSetEquals(graph.transitiveDependents('C'), {'A', 'B', 'D'});
      return const Pass();
    })
    ..add('Graph/computes_independent_groups', (ctx) {
      final graph = Graph();
      graph.addEdge('A', 'B');
      graph.addEdge('X', 'Y');

      expect(graph.independentGroups()).toEqual([
        ['A', 'X'],
        ['B', 'Y'],
      ]);
      return const Pass();
    })
    ..add('Graph/computes_affected_nodes', (ctx) {
      final graph = Graph();
      graph.addEdge('A', 'B');
      graph.addEdge('B', 'C');

      _expectSetEquals(graph.affectedNodes({'C'}), {'A', 'B', 'C'});
      expect(graph.affectedNodes({'Z'})).toHaveLength(0);
      return const Pass();
    })
    ..add('Graph/supports_self_loops_when_enabled', (ctx) {
      final graph = Graph(allowSelfLoops: true);
      graph.addEdge('A', 'A');

      expect(graph.hasEdge('A', 'A')).toBeTruthy();
      expect(graph.successors('A')).toEqual(['A']);
      expect(graph.predecessors('A')).toEqual(['A']);
      return const Pass();
    })
    ..add('LabeledDirectedGraph/tracks_multiple_labels_on_one_edge', (ctx) {
      final graph = LabeledDirectedGraph();
      graph.addEdge('locked', 'unlocked', 'coin');
      graph.addEdge('locked', 'unlocked', 'token');

      expect(graph.hasEdge('locked', 'unlocked')).toBeTruthy();
      expect(graph.hasEdge('locked', 'unlocked', 'coin')).toBeTruthy();
      _expectSetEquals(graph.labels('locked', 'unlocked'), {'coin', 'token'});
      return const Pass();
    })
    ..add('LabeledDirectedGraph/filters_neighbors_by_label', (ctx) {
      final graph = LabeledDirectedGraph();
      graph.addEdge('locked', 'unlocked', 'coin');
      graph.addEdge('locked', 'locked', 'push');

      expect(graph.successors('locked', 'coin')).toEqual(['unlocked']);
      expect(graph.successors('locked', 'push')).toEqual(['locked']);
      expect(graph.predecessors('locked', 'push')).toEqual(['locked']);
      return const Pass();
    })
    ..add('Visualization/renders_plain_graph_formats', (ctx) {
      final graph = Graph();
      graph.addEdge('A', 'B');

      expect(toDot(graph)).toContain('A -> B');
      expect(toMermaid(graph)).toContain('A --> B');
      expect(toAsciiTable(graph)).toContain('A | B');
      return const Pass();
    })
    ..add('Visualization/renders_labeled_graph_formats', (ctx) {
      final graph = LabeledDirectedGraph();
      graph.addEdge('locked', 'unlocked', 'coin');

      expect(toDot(graph)).toContain('[label="coin"]');
      expect(toMermaid(graph)).toContain('-->|coin|');
      expect(toAsciiTable(graph)).toContain('locked | unlocked | coin');
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
