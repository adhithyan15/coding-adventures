// External consumer: only copied public headers and C++17/pthread are used.
#include "concurrent_graph.hpp"

#include <string>
#include <thread>
#include <vector>

namespace g = ca::graph;

static std::vector<std::string> collect(const g::GraphTraversalRange& range) {
    std::vector<std::string> result;
    for (const std::string& node : range) result.push_back(node);
    return result;
}

int main() {
    for (g::Repr repr : {g::Repr::AdjacencyList, g::Repr::AdjacencyMatrix}) {
        g::ConcurrentGraph owner(repr);
        g::ConcurrentGraph shared = owner;
        std::thread writer([shared] () mutable {
            shared.add_edge("a", "b", 0.0);
            shared.set_graph_property("origin", g::PropertyValue::String("thread"));
        });
        writer.join();
        if (!owner.has_edge("a", "b") || owner.edge_weight("a", "b") != 0.0)
            return 1;
        if (owner.graph_properties().count("origin") != 1u) return 2;
        const g::Graph frozen = owner.snapshot();
        const g::GraphTraversalRange lazy = owner.bfs_range("a");
        owner.remove_edge("a", "b");
        if (!frozen.has_edge("a", "b")) return 3;
        if (collect(lazy) != std::vector<std::string>({"a", "b"})) return 4;
    }
    return 0;
}
