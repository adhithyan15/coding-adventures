// bipartite.hpp — whole-graph two-colorability for an undirected Graph.
// ======================================================================

#ifndef GRAPH_BIPARTITE_HPP
#define GRAPH_BIPARTITE_HPP

#include <deque>
#include <map>
#include <string>

#include "graph.hpp"

namespace ca {
namespace graph {

// Return whether every connected component can be colored with two colors so
// every edge joins opposite colors. Empty graphs and isolated nodes are
// bipartite; a self-loop is an immediate contradiction. Edge weights do not
// affect the answer.
inline bool is_bipartite(const Graph& graph) {
    std::map<std::string, bool> color;
    for (const std::string& start : graph.nodes()) {
        if (color.find(start) != color.end()) {
            continue;
        }

        color[start] = false;
        std::deque<std::string> pending{start};
        while (!pending.empty()) {
            const std::string node = pending.front();
            pending.pop_front();
            const bool node_color = color.find(node)->second;
            for (const std::string& neighbor : graph.neighbors(node)) {
                if (neighbor == node) {
                    return false;
                }
                const auto found = color.find(neighbor);
                if (found == color.end()) {
                    color[neighbor] = !node_color;
                    pending.push_back(neighbor);
                } else if (found->second == node_color) {
                    return false;
                }
            }
        }
    }
    return true;
}

}  // namespace graph
}  // namespace ca

#endif  // GRAPH_BIPARTITE_HPP
