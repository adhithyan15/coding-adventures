import 'dart:collection';

import 'graph.dart';

/// Whether every connected component admits a two-coloring.
///
/// Node identity follows the graph's map and set equality semantics. The
/// graph's public accessors provide the nodes and neighbors in either storage
/// representation; this query does not modify them.
bool isBipartite<T>(Graph<T> graph) {
  final colors = <T, int>{};
  final queue = ListQueue<T>();

  for (final start in graph.nodes()) {
    if (colors.containsKey(start)) {
      continue;
    }

    colors[start] = 0;
    queue.addLast(start);
    while (queue.isNotEmpty) {
      final node = queue.removeFirst();
      final color = colors[node]!;
      for (final neighbor in graph.neighbors(node)) {
        if (!colors.containsKey(neighbor)) {
          colors[neighbor] = 1 - color;
          queue.addLast(neighbor);
        } else if (colors[neighbor] == color) {
          return false;
        }
      }
    }
  }

  return true;
}
