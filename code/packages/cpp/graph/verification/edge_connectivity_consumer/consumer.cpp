// Public copied-header consumer for global unit edge connectivity.
#include "edge_connectivity.hpp"

#include <string>
#include <vector>

namespace g = ca::graph;

int main() {
    for (g::Repr repr : {g::Repr::AdjacencyList, g::Repr::AdjacencyMatrix}) {
        g::Graph empty(repr);
        if (g::edge_connectivity(empty) != 0u) return 1;
        g::Graph singleton(repr);
        singleton.add_edge("L", "L", 8.0);
        if (g::edge_connectivity(singleton) != 0u) return 2;

        g::Graph pair(repr);
        pair.add_edge("A", "B", -100.0);
        if (g::edge_connectivity(pair) != 1u) return 3;

        g::Graph cycle(repr);
        cycle.add_edge("A", "B", 1.0); cycle.add_edge("B", "C", 1.0);
        cycle.add_edge("C", "A", 1.0);
        if (g::edge_connectivity(cycle) != 2u) return 4;

        g::Graph complete(repr);
        const std::vector<std::string> names{"A", "B", "C", "D", "E"};
        for (const std::string& name : names) complete.add_node(name);
        for (std::size_t i = 0; i < names.size(); ++i) {
            for (std::size_t j = i + 1u; j < names.size(); ++j) {
                complete.add_edge(names[i], names[j], 2.0);
            }
        }
        if (g::edge_connectivity(complete) != 4u) return 5;

        g::Graph disconnected(repr);
        disconnected.add_edge("A", "B", 1.0);
        disconnected.add_edge("X", "Y", 1.0);
        if (g::edge_connectivity(disconnected) != 0u) return 6;

        g::Graph figure_eight(repr);
        figure_eight.add_edge("A", "B", 1.0); figure_eight.add_edge("B", "C", 1.0);
        figure_eight.add_edge("C", "A", 1.0); figure_eight.add_edge("A", "D", 1.0);
        figure_eight.add_edge("D", "E", 1.0); figure_eight.add_edge("E", "A", 1.0);
        if (g::edge_connectivity(figure_eight) != 2u) return 7;
    }
    return 0;
}
