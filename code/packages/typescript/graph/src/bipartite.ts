import type { Graph } from "./graph.js";

/** Return whether every component of an undirected graph admits two colors. */
export function isBipartite<T>(graph: Graph<T>): boolean {
  const colors = new Map<T, boolean>();

  for (const root of graph.nodes()) {
    if (colors.has(root)) {
      continue;
    }

    colors.set(root, false);
    const queue: T[] = [root];
    for (let head = 0; head < queue.length; head++) {
      const node = queue[head]!;
      const color = colors.get(node)!;
      for (const neighbor of graph.neighbors(node)) {
        if (!colors.has(neighbor)) {
          colors.set(neighbor, !color);
          queue.push(neighbor);
        } else if (colors.get(neighbor) === color) {
          return false;
        }
      }
    }
  }

  return true;
}
