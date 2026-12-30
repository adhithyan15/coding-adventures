/// Returns whether every connected component of an undirected graph admits two colors.
/// An isolated node is bipartite; a self-loop is not.
public func isBipartite(_ graph: Graph) -> Bool {
    var colors: [String: Bool] = [:]

    for start in graph.nodes() {
        if colors[start] != nil { continue }
        colors[start] = false
        var queue = [start]
        var cursor = 0

        while cursor < queue.count {
            let node = queue[cursor]
            cursor += 1
            let opposite = !colors[node]!
            // `node` came from this immutable graph's nodes or neighbors.
            // A failed lookup violates that invariant and must not hide an edge.
            for neighbor in try! graph.neighbors(of: node) {
                if let existing = colors[neighbor] {
                    if existing != opposite { return false }
                } else {
                    colors[neighbor] = opposite
                    queue.append(neighbor)
                }
            }
        }
    }

    return true
}
