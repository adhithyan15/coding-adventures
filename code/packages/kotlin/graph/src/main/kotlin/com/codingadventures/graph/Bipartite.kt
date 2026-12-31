package com.codingadventures.graph

/**
 * Decide whether every edge can join two differently colored groups.
 *
 * A color is assigned when a node enters the queue, so each node enters only
 * once. The graph's neighbor list records edge presence, including an edge
 * whose weight is zero. A loop reaches its own already colored endpoint and
 * immediately contradicts the two-color rule.
 *
 * Traversing every component matters: an odd cycle can be disconnected from
 * the first node. This uses Graph's public snapshot-style accessors and does
 * not alter its nodes, edges, weights, or property bags.
 */
fun Graph.isBipartite(): Boolean {
    val color = mutableMapOf<String, Boolean>()
    val queue = ArrayDeque<String>()

    for (start in nodes()) {
        if (start in color) continue
        color[start] = false
        queue.addLast(start)

        while (queue.isNotEmpty()) {
            val node = queue.removeFirst()
            val opposite = !color.getValue(node)
            for (neighbor in neighbors(node)) {
                val existing = color[neighbor]
                if (existing == null) {
                    color[neighbor] = opposite
                    queue.addLast(neighbor)
                } else if (existing != opposite) {
                    return false
                }
            }
        }
    }

    return true
}
