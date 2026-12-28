// two_edge_connected_components.hpp — components after removing all bridges.
// ============================================================================

#ifndef GRAPH_TWO_EDGE_CONNECTED_COMPONENTS_HPP
#define GRAPH_TWO_EDGE_CONNECTED_COMPONENTS_HPP

#include <algorithm>
#include <deque>
#include <set>
#include <string>
#include <utility>
#include <vector>

#include "bridges.hpp"

namespace ca {
namespace graph {

// Partition nodes into maximal sets that stay connected after any one edge
// deletion. Isolates are singleton components. Components and node IDs are
// sorted; loops do not join distinct nodes. Graph does not represent multiedges.
inline std::vector<std::vector<std::string>> two_edge_connected_components(
    const Graph& graph) {
    const std::vector<std::string> nodes = graph.nodes();
    const std::vector<std::pair<std::string, std::string>> bridge_edges =
        bridges(graph);
    const std::set<std::pair<std::string, std::string>> bridge_set(
        bridge_edges.begin(), bridge_edges.end());

    std::set<std::string> visited;
    std::vector<std::vector<std::string>> components;
    for (const std::string& start : nodes) {
        if (visited.find(start) != visited.end()) {
            continue;
        }
        std::vector<std::string> component;
        std::deque<std::string> pending{start};
        visited.insert(start);
        while (!pending.empty()) {
            const std::string node = pending.front();
            pending.pop_front();
            component.push_back(node);
            for (const std::string& neighbor : graph.neighbors(node)) {
                const std::pair<std::string, std::string> edge =
                    node < neighbor ? std::make_pair(node, neighbor)
                                    : std::make_pair(neighbor, node);
                if (bridge_set.find(edge) != bridge_set.end()) {
                    continue;
                }
                if (visited.insert(neighbor).second) {
                    pending.push_back(neighbor);
                }
            }
        }
        std::sort(component.begin(), component.end());
        components.push_back(std::move(component));
    }
    std::sort(components.begin(), components.end());
    return components;
}

}  // namespace graph
}  // namespace ca

#endif  // GRAPH_TWO_EDGE_CONNECTED_COMPONENTS_HPP
