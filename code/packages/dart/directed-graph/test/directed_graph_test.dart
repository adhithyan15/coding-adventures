import 'dart:io';

import 'package:coding_adventures_directed_graph/directed_graph.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

void _expectSetEquals<T>(Set<T> actual, Set<T> expected) {
  expect(actual.length).toBe(expected.length);
  expect(actual.containsAll(expected)).toBeTruthy();
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('graph/supports-nodes-and-edges', (_) {
      final graph = Graph();
      graph.addEdge('A', 'B');

      expect(graph.hasNode('A')).toBeTruthy();
      expect(graph.hasNode('B')).toBeTruthy();
      expect(graph.hasEdge('A', 'B')).toBeTruthy();
      expect(graph.predecessors('B')).toEqual(['A']);
      expect(graph.successors('A')).toEqual(['B']);
      return const Pass();
    })
    ..add('graph/topological-sort-orders-dependencies', (_) {
      final graph = Graph();
      graph.addEdge('compile', 'parse');
      graph.addEdge('compile', 'typecheck');
      graph.addEdge('link', 'compile');

      expect(graph.topologicalSort())
          .toEqual(['link', 'compile', 'parse', 'typecheck']);
      return const Pass();
    })
    ..add('graph/detects-cycles', (_) {
      final graph = Graph();
      graph.addEdge('A', 'B');
      graph.addEdge('B', 'C');
      graph.addEdge('C', 'A');

      expect(graph.hasCycle()).toBeTruthy();
      expect(() => graph.topologicalSort()).toThrow(CycleError);
      return const Pass();
    })
    ..add('graph/computes-transitive-closure-and-dependents', (_) {
      final graph = Graph();
      graph.addEdge('A', 'B');
      graph.addEdge('B', 'C');
      graph.addEdge('D', 'B');

      _expectSetEquals(graph.transitiveClosure('A'), {'B', 'C'});
      _expectSetEquals(graph.transitiveDependents('C'), {'A', 'B', 'D'});
      return const Pass();
    })
    ..add('graph/computes-independent-groups', (_) {
      final graph = Graph();
      graph.addEdge('A', 'B');
      graph.addEdge('X', 'Y');

      expect(graph.independentGroups()).toEqual([
        ['A', 'X'],
        ['B', 'Y'],
      ]);
      return const Pass();
    })
    ..add('graph/computes-affected-nodes', (_) {
      final graph = Graph();
      graph.addEdge('A', 'B');
      graph.addEdge('B', 'C');

      _expectSetEquals(graph.affectedNodes({'C'}), {'A', 'B', 'C'});
      expect(graph.affectedNodes({'Z'})).toHaveLength(0);
      return const Pass();
    })
    ..add('graph/supports-self-loops-when-enabled', (_) {
      final graph = Graph(allowSelfLoops: true);
      graph.addEdge('A', 'A');

      expect(graph.hasEdge('A', 'A')).toBeTruthy();
      expect(graph.successors('A')).toEqual(['A']);
      expect(graph.predecessors('A')).toEqual(['A']);
      return const Pass();
    })
    ..add('labeled-directed-graph/tracks-multiple-labels-on-one-edge', (_) {
      final graph = LabeledDirectedGraph();
      graph.addEdge('locked', 'unlocked', 'coin');
      graph.addEdge('locked', 'unlocked', 'token');

      expect(graph.hasEdge('locked', 'unlocked')).toBeTruthy();
      expect(graph.hasEdge('locked', 'unlocked', 'coin')).toBeTruthy();
      _expectSetEquals(
        graph.labels('locked', 'unlocked'),
        {'coin', 'token'},
      );
      return const Pass();
    })
    ..add('labeled-directed-graph/filters-neighbors-by-label', (_) {
      final graph = LabeledDirectedGraph();
      graph.addEdge('locked', 'unlocked', 'coin');
      graph.addEdge('locked', 'locked', 'push');

      expect(graph.successors('locked', 'coin')).toEqual(['unlocked']);
      expect(graph.successors('locked', 'push')).toEqual(['locked']);
      expect(graph.predecessors('locked', 'push')).toEqual(['locked']);
      return const Pass();
    })
    ..add('visualization/renders-plain-graph-formats', (_) {
      final graph = Graph();
      graph.addEdge('A', 'B');

      expect(toDot(graph)).toContain('A -> B');
      expect(toMermaid(graph)).toContain('A --> B');
      expect(toAsciiTable(graph)).toContain('A | B');
      return const Pass();
    })
    ..add('visualization/renders-labeled-graph-formats', (_) {
      final graph = LabeledDirectedGraph();
      graph.addEdge('locked', 'unlocked', 'coin');

      expect(toDot(graph)).toContain('[label="coin"]');
      expect(toMermaid(graph)).toContain('-->|coin|');
      expect(toAsciiTable(graph)).toContain('locked | unlocked | coin');
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
