// Standalone public-header consumer for deterministic bridge endpoint pairs.
#include "bridges.hpp"

#include <string>
#include <utility>
#include <vector>

namespace g = ca::graph;

int main() {
    g::Graph graph(g::Repr::AdjacencyMatrix);
    graph.add_edge("A", "B", 1.0);
    graph.add_edge("B", "C", 1.0);
    graph.add_edge("A", "C", 1.0);
    graph.add_edge("X", "Y", 1.0);
    graph.add_edge("Z", "Z", 0.0);

    const std::vector<g::BridgeEdge> expected{{"X", "Y"}};
    return g::bridges(graph) == expected ? 0 : 1;
}
