import 'dart:io';

import 'package:coding_adventures_graph/graph.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

import 'bipartite_test.dart';

final representations = <GraphRepr>[
  GraphRepr.adjacencyList,
  GraphRepr.adjacencyMatrix,
];

String reprSlug(GraphRepr repr) => switch (repr) {
      GraphRepr.adjacencyList => 'adjacency-list',
      GraphRepr.adjacencyMatrix => 'adjacency-matrix',
    };

void expectSetEquals<T>(Set<T> actual, Set<T> expected) {
  expect(actual.length).toBe(expected.length);
  expect(actual.containsAll(expected)).toBeTruthy();
}

T expectThrows<T extends Object>(void Function() body) {
  try {
    body();
  } on T catch (err) {
    return err;
  }
  throw BootstrapAssertionError('expected $T to be thrown');
}

Graph<String> makeGraph(GraphRepr repr) {
  final graph = Graph<String>(repr);
  graph.addEdge('London', 'Paris', 300);
  graph.addEdge('London', 'Amsterdam', 520);
  graph.addEdge('Paris', 'Berlin', 878);
  graph.addEdge('Amsterdam', 'Berlin', 655);
  graph.addEdge('Amsterdam', 'Brussels', 180);
  return graph;
}

Graph<String> makeTriangle(GraphRepr repr) {
  final graph = Graph<String>(repr);
  graph.addEdge('A', 'B');
  graph.addEdge('B', 'C');
  graph.addEdge('C', 'A');
  return graph;
}

Graph<String> makePath(GraphRepr repr) {
  final graph = Graph<String>(repr);
  graph.addEdge('A', 'B');
  graph.addEdge('B', 'C');
  return graph;
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('construction/defaults-to-adjacency-list', (ctx) {
      expect(Graph<String>().repr).toBe(GraphRepr.adjacencyList);
      return const Pass();
    });

  for (final repr in representations) {
    final slug = reprSlug(repr);

    suite
      ..add('construction/tracks-empty-state-$slug', (ctx) {
        final graph = Graph<String>(repr);
        expect(graph.size).toBe(0);
        expect(graph.nodes().isEmpty).toBeTruthy();
        return const Pass();
      })
      ..add('node-operations/adds-and-removes-$slug', (ctx) {
        final graph = Graph<String>(repr);
        graph.addNode('A');
        graph.addNode('B');
        expect(graph.hasNode('A')).toBeTruthy();
        expect(graph.size).toBe(2);

        graph.removeNode('A');
        expect(graph.hasNode('A')).toBeFalsy();
        expect(graph.hasNode('B')).toBeTruthy();
        expect(graph.size).toBe(1);
        return const Pass();
      })
      ..add('node-operations/remove-missing-throws-$slug', (ctx) {
        final graph = Graph<String>(repr);
        expectThrows<NodeNotFoundError<String>>(
          () => graph.removeNode('missing'),
        );
        return const Pass();
      })
      ..add('edge-operations/undirected-edges-$slug', (ctx) {
        final graph = Graph<String>(repr);
        graph.addEdge('A', 'B', 2.5);
        expect(graph.hasEdge('A', 'B')).toBeTruthy();
        expect(graph.hasEdge('B', 'A')).toBeTruthy();
        expect(graph.edgeWeight('A', 'B')).toBe(2.5);
        expect(graph.edgeWeight('B', 'A')).toBe(2.5);
        return const Pass();
      })
      ..add('edge-operations/self-loop-visible-$slug', (ctx) {
        final graph = Graph<String>(repr);
        graph.addEdge('A', 'A');
        expect(graph.hasEdge('A', 'A')).toBeTruthy();
        expectSetEquals(graph.neighbors('A'), {'A'});
        return const Pass();
      })
      ..add('edge-operations/zero-weight-preserved-$slug', (ctx) {
        final graph = Graph<String>(repr);
        graph.addEdge('A', 'B', 0);
        expect(graph.edgeWeight('A', 'B')).toBe(0.0);
        expect(graph.edges().single.weight).toBe(0.0);
        return const Pass();
      })
      ..add('edge-operations/remove-edge-keeps-nodes-$slug', (ctx) {
        final graph = Graph<String>(repr);
        graph.addEdge('A', 'B');
        graph.removeEdge('A', 'B');
        expect(graph.hasNode('A')).toBeTruthy();
        expect(graph.hasNode('B')).toBeTruthy();
        expect(graph.hasEdge('A', 'B')).toBeFalsy();
        return const Pass();
      })
      ..add('edge-operations/deduplicates-edges-$slug', (ctx) {
        final graph = Graph<String>(repr);
        graph.addEdge('A', 'B', 1);
        graph.addEdge('B', 'C', 2);
        expect(graph.edges()).toHaveLength(2);
        return const Pass();
      })
      ..add('property-bags/graph-node-edge-properties-$slug', (ctx) {
        final graph = Graph<String>(repr);

        graph.setGraphProperty('name', 'city-map');
        graph.setGraphProperty('version', 1);
        expect(graph.graphProperties()).toEqual({'name': 'city-map', 'version': 1});
        graph.removeGraphProperty('version');
        expect(graph.graphProperties()).toEqual({'name': 'city-map'});

        graph.addNode('A', {'kind': 'input'});
        graph.addNode('A', {'trainable': false});
        graph.setNodeProperty('A', 'slot', 0);
        expect(graph.nodeProperties('A')).toEqual({
          'kind': 'input',
          'trainable': false,
          'slot': 0,
        });
        graph.removeNodeProperty('A', 'slot');
        expect(graph.nodeProperties('A')).toEqual({
          'kind': 'input',
          'trainable': false,
        });

        graph.addEdge('A', 'B', 2.5, {'role': 'distance'});
        expect(graph.edgeProperties('B', 'A')).toEqual({
          'role': 'distance',
          'weight': 2.5,
        });
        graph.setEdgeProperty('B', 'A', 'weight', 7);
        expect(graph.edgeWeight('A', 'B')).toBe(7.0);
        graph.setEdgeProperty('A', 'B', 'trainable', true);
        graph.removeEdgeProperty('A', 'B', 'role');
        expect(graph.edgeProperties('A', 'B')).toEqual({
          'weight': 7.0,
          'trainable': true,
        });

        graph.removeEdge('A', 'B');
        expectThrows<EdgeNotFoundError<String>>(
          () => graph.edgeProperties('A', 'B'),
        );
        return const Pass();
      })
      ..add('neighborhood-queries/neighbors-weights-degree-$slug', (ctx) {
        final graph = makeGraph(repr);
        expectSetEquals(
          graph.neighbors('Amsterdam'),
          {'Berlin', 'Brussels', 'London'},
        );
        expect(graph.degree('Amsterdam')).toBe(3);
        expect(graph.neighborsWeighted('Amsterdam')['London']).toBe(520.0);
        expect(graph.neighborsWeighted('Amsterdam')['Brussels']).toBe(180.0);
        return const Pass();
      })
      ..add('traversals/bfs-$slug', (ctx) {
        expect(bfs(makePath(repr), 'A')).toEqual(['A', 'B', 'C']);
        return const Pass();
      })
      ..add('traversals/dfs-$slug', (ctx) {
        expect(dfs(makePath(repr), 'A')).toEqual(['A', 'B', 'C']);
        return const Pass();
      })
      ..add('traversals/limits-to-reachable-$slug', (ctx) {
        final graph = Graph<String>(repr);
        graph.addEdge('A', 'B');
        graph.addNode('C');
        expectSetEquals(bfs(graph, 'A').toSet(), {'A', 'B'});
        expectSetEquals(dfs(graph, 'A').toSet(), {'A', 'B'});
        return const Pass();
      })
      ..add('connectivity/connected-$slug', (ctx) {
        expect(isConnected(makeGraph(repr))).toBeTruthy();
        return const Pass();
      })
      ..add('connectivity/disconnected-$slug', (ctx) {
        final graph = Graph<String>(repr);
        graph.addEdge('A', 'B');
        graph.addNode('C');
        expect(isConnected(graph)).toBeFalsy();
        return const Pass();
      })
      ..add('connectivity/components-$slug', (ctx) {
        final graph = Graph<String>(repr);
        graph.addEdge('A', 'B');
        graph.addEdge('B', 'C');
        graph.addEdge('D', 'E');
        graph.addNode('F');

        final components = connectedComponents(graph);
        expect(components).toHaveLength(3);
        expect(
          components.any(
            (component) =>
                component.length == 3 && component.containsAll({'A', 'B', 'C'}),
          ),
        ).toBeTruthy();
        expect(
          components.any(
            (component) =>
                component.length == 2 && component.containsAll({'D', 'E'}),
          ),
        ).toBeTruthy();
        expect(
          components.any(
            (component) =>
                component.length == 1 && component.containsAll({'F'}),
          ),
        ).toBeTruthy();
        return const Pass();
      })
      ..add('cycle-detection/triangle-$slug', (ctx) {
        expect(hasCycle(makeTriangle(repr))).toBeTruthy();
        return const Pass();
      })
      ..add('cycle-detection/path-$slug', (ctx) {
        expect(hasCycle(makePath(repr))).toBeFalsy();
        return const Pass();
      })
      ..add('shortest-path/unweighted-$slug', (ctx) {
        expect(shortestPath(makePath(repr), 'A', 'C')).toEqual(['A', 'B', 'C']);
        return const Pass();
      })
      ..add('shortest-path/prefers-lower-weight-$slug', (ctx) {
        final graph = Graph<String>(repr);
        graph.addEdge('A', 'B', 1);
        graph.addEdge('B', 'D', 10);
        graph.addEdge('A', 'C', 3);
        graph.addEdge('C', 'D', 3);
        expect(shortestPath(graph, 'A', 'D')).toEqual(['A', 'C', 'D']);
        return const Pass();
      })
      ..add('shortest-path/no-path-empty-$slug', (ctx) {
        final graph = Graph<String>(repr);
        graph.addNode('A');
        graph.addNode('B');
        expect(shortestPath(graph, 'A', 'B')).toHaveLength(0);
        return const Pass();
      })
      ..add('shortest-path/city-example-$slug', (ctx) {
        expect(shortestPath(makeGraph(repr), 'London', 'Berlin')).toEqual([
          'London',
          'Amsterdam',
          'Berlin',
        ]);
        return const Pass();
      })
      ..add('mst/v-minus-1-edges-$slug', (ctx) {
        final graph = makeGraph(repr);
        expect(minimumSpanningTree(graph)).toHaveLength(graph.size - 1);
        return const Pass();
      })
      ..add('mst/cheapest-edges-triangle-$slug', (ctx) {
        final graph = Graph<String>(repr);
        graph.addEdge('A', 'B', 1);
        graph.addEdge('B', 'C', 2);
        graph.addEdge('C', 'A', 4);
        final total = minimumSpanningTree(
          graph,
        ).fold<double>(0, (sum, edge) => sum + edge.weight);
        expect(total).toBe(3.0);
        return const Pass();
      })
      ..add('mst/throws-on-disconnected-$slug', (ctx) {
        final graph = Graph<String>(repr);
        graph.addEdge('A', 'B');
        graph.addNode('C');
        expectThrows<GraphNotConnectedError>(
          () => minimumSpanningTree(graph),
        );
        return const Pass();
      })
      ..add('edge-cases/numeric-nodes-$slug', (ctx) {
        final graph = Graph<int>(repr);
        graph.addEdge(1, 2);
        graph.addEdge(2, 3);
        expect(shortestPath(graph, 1, 3)).toEqual([1, 2, 3]);
        return const Pass();
      })
      ..add('edge-cases/record-nodes-$slug', (ctx) {
        final origin = (0, 0);
        final north = (0, 1);
        final east = (1, 1);
        final graph = Graph<(int, int)>(repr);
        graph.addEdge(origin, north);
        graph.addEdge(north, east);
        expect(isConnected(graph)).toBeTruthy();
        return const Pass();
      })
      ..add('edge-cases/complete-k4-$slug', (ctx) {
        final graph = Graph<String>(repr);
        final nodes = ['A', 'B', 'C', 'D'];
        for (var i = 0; i < nodes.length; i++) {
          for (var j = i + 1; j < nodes.length; j++) {
            graph.addEdge(nodes[i], nodes[j]);
          }
        }

        expect(graph.edges()).toHaveLength(6);
        expect(isConnected(graph)).toBeTruthy();
        expect(hasCycle(graph)).toBeTruthy();
        expect(minimumSpanningTree(graph)).toHaveLength(3);
        return const Pass();
      });
  }

  suite.add('edge-cases/1000-node-sparse-path', (ctx) {
    final graph = Graph<int>(GraphRepr.adjacencyList);
    for (var i = 0; i < 999; i++) {
      graph.addEdge(i, i + 1);
    }

    expect(graph.size).toBe(1000);
    expect(isConnected(graph)).toBeTruthy();
    expect(hasCycle(graph)).toBeFalsy();
    return const Pass();
  });

  addBipartiteTests(suite);
  exitCode = await runMain(suite, args);
}
