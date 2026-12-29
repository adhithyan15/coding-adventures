// Standalone C++17 public-header consumer; it intentionally knows no repo paths.
#include "graph_iterators.hpp"

#include <string>
#include <vector>

namespace g = ca::graph;

static std::vector<std::string> collect(const g::GraphTraversalRange& range) {
    std::vector<std::string> nodes;
    for (const std::string& node : range) {
        nodes.push_back(node);
    }
    return nodes;
}

int main() {
    const g::Repr representations[2] = {g::Repr::AdjacencyList,
                                        g::Repr::AdjacencyMatrix};
    for (g::Repr repr : representations) {
        g::Graph graph(repr);
        graph.add_edge("A", "B", 1.0);
        graph.add_edge("A", "C", 1.0);
        graph.add_edge("B", "D", 1.0);
        graph.add_edge("C", "D", 1.0);

        if (collect(g::bfs_range(graph, "A")) != g::bfs(graph, "A")) {
            return 1;
        }
        if (collect(g::dfs_range(graph, "A")) != g::dfs(graph, "A")) {
            return 2;
        }

        std::vector<std::string> prefix;
        for (const std::string& node : g::bfs_range(graph, "A")) {
            prefix.push_back(node);
            break;
        }
        if (prefix != std::vector<std::string>{"A"}) {
            return 3;
        }

        g::GraphTraversalRange range = g::dfs_range(graph, "A");
        auto left = range.begin();
        auto right = range.begin();
        if (left != right) {
            return 4;
        }
        auto left_copy = left;
        ++left;
        if (*left != "B" || *right != "A" || *left_copy != "A") {
            return 5;
        }
    }
    return 0;
}
