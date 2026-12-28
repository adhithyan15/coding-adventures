// Public copied-header component-partition consumer.
#include "two_edge_connected_components.hpp"

#include <string>
#include <vector>

namespace g = ca::graph;
using Components = std::vector<std::vector<std::string>>;

int main() {
    for (g::Repr repr : {g::Repr::AdjacencyList, g::Repr::AdjacencyMatrix}) {
        g::Graph graph(repr);
        graph.add_edge("A", "B", 1.0);
        graph.add_edge("B", "C", 1.0);
        graph.add_edge("C", "A", 1.0);
        graph.add_edge("C", "D", 1.0);
        graph.add_edge("D", "D", 1.0);
        graph.add_node("Z");
        if (g::two_edge_connected_components(graph) !=
            Components{{"A", "B", "C"}, {"D"}, {"Z"}}) return 1;

        g::Graph path(repr);
        path.add_edge("A", "B", 1.0);
        path.add_edge("B", "C", 1.0);
        if (g::two_edge_connected_components(path) !=
            Components{{"A"}, {"B"}, {"C"}}) return 2;
    }
    return 0;
}
