// Standalone public-header consumer for articulation_points().
#include "articulation_points.hpp"

#include <string>
#include <vector>

namespace g = ca::graph;

int main() {
    g::Graph one_child(g::Repr::AdjacencyList);
    one_child.add_edge("A", "B", 1.0);
    if (!g::articulation_points(one_child).empty()) {
        return 1;
    }

    g::Graph threshold(g::Repr::AdjacencyMatrix);
    threshold.add_edge("0-root", "1-cut", 1.0);
    threshold.add_edge("1-cut", "2-child", 1.0);
    threshold.add_edge("2-child", "3-back", 1.0);
    threshold.add_edge("3-back", "1-cut", 1.0);
    if (g::articulation_points(threshold) !=
        std::vector<std::string>{"1-cut"}) {
        return 2;
    }

    g::Graph disconnected(g::Repr::AdjacencyMatrix);
    disconnected.add_edge("A", "B", 1.0);
    disconnected.add_edge("B", "C", 1.0);
    disconnected.add_edge("X", "X", 0.0);
    if (g::articulation_points(disconnected) !=
        std::vector<std::string>{"B"}) {
        return 3;
    }
    return 0;
}
