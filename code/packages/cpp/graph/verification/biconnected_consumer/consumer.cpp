// Public copied-header consumer for biconnected_components.hpp.
#include "biconnected_components.hpp"

#include <string>
#include <vector>

namespace g = ca::graph;
using Components = std::vector<std::vector<std::string>>;

int main() {
    for (g::Repr repr : {g::Repr::AdjacencyList, g::Repr::AdjacencyMatrix}) {
        g::Graph graph(repr);
        graph.add_edge("A", "B", 1.0); graph.add_edge("B", "C", 1.0);
        graph.add_edge("C", "A", 1.0);
        graph.add_edge("A", "D", 1.0); graph.add_edge("D", "E", 1.0);
        graph.add_edge("E", "A", 1.0);
        graph.add_edge("E", "F", 1.0); graph.add_edge("F", "F", 1.0);
        graph.add_node("Z");
        if (g::biconnected_components(graph) !=
            Components{{"A", "B", "C"}, {"A", "D", "E"},
                       {"E", "F"}, {"Z"}}) return 1;
    }
    return 0;
}
