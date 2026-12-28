// Standalone public-header consumer for whole-graph bipartiteness.
#include "bipartite.hpp"

namespace g = ca::graph;

int main() {
    g::Graph empty(g::Repr::AdjacencyList);
    if (!g::is_bipartite(empty)) {
        return 1;
    }

    g::Graph one_edge(g::Repr::AdjacencyList);
    one_edge.add_edge("A", "B", 1.0);
    if (!g::is_bipartite(one_edge)) {
        return 2;
    }

    g::Graph loop(g::Repr::AdjacencyMatrix);
    loop.add_edge("L", "L", 0.0);
    if (g::is_bipartite(loop)) {
        return 3;
    }

    g::Graph odd_cycle(g::Repr::AdjacencyMatrix);
    odd_cycle.add_edge("A", "B", 1.0);
    odd_cycle.add_edge("B", "C", 1.0);
    odd_cycle.add_edge("C", "A", 1.0);
    if (g::is_bipartite(odd_cycle)) {
        return 4;
    }

    g::Graph disconnected(g::Repr::AdjacencyList);
    disconnected.add_edge("A", "B", 1.0);
    disconnected.add_edge("B", "C", 1.0);
    disconnected.add_edge("X", "Y", 1.0);
    disconnected.add_edge("Y", "Z", 1.0);
    disconnected.add_edge("Z", "W", 1.0);
    disconnected.add_edge("W", "X", 1.0);
    disconnected.add_node("isolated");
    return g::is_bipartite(disconnected) ? 0 : 5;
}
