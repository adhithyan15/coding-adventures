// edge_connectivity.hpp — deterministic global unit-edge min-cut.
// ============================================================================

#ifndef GRAPH_EDGE_CONNECTIVITY_HPP
#define GRAPH_EDGE_CONNECTIVITY_HPP

#include <algorithm>
#include <cstddef>
#include <limits>
#include <map>
#include <string>
#include <vector>

#include "graph.hpp"

namespace ca {
namespace graph {

// Return the minimum number of simple undirected edges crossing a nontrivial
// vertex cut. Loops and weights are ignored. Disconnected graphs and graphs
// with at most one node return zero. Parallel edges are not representable.
inline std::size_t edge_connectivity(const Graph& graph) {
    const std::vector<std::string> nodes = graph.nodes();
    const std::size_t count = nodes.size();
    if (count <= 1u) return 0u;

    std::map<std::string, std::size_t> index;
    for (std::size_t i = 0; i < count; ++i) index[nodes[i]] = i;
    std::vector<std::vector<std::size_t>> capacity(
        count, std::vector<std::size_t>(count, 0u));
    for (const WeightedEdge& edge : graph.edges()) {
        const std::size_t left = index.at(edge.left);
        const std::size_t right = index.at(edge.right);
        if (left == right) continue;
        capacity[left][right] = 1u;
        capacity[right][left] = 1u;
    }

    std::vector<std::size_t> active(count);
    for (std::size_t i = 0; i < count; ++i) active[i] = i;
    std::size_t best = std::numeric_limits<std::size_t>::max();
    while (active.size() > 1u) {
        std::vector<std::size_t> connection(count, 0u);
        std::vector<bool> added(count, false);
        std::size_t previous = count;

        for (std::size_t phase = 0; phase < active.size(); ++phase) {
            std::size_t selected = count;
            for (std::size_t node : active) {
                if (!added[node] &&
                    (selected == count || connection[node] > connection[selected])) {
                    selected = node;
                }
            }

            if (phase + 1u == active.size()) {
                best = std::min(best, connection[selected]);
                for (std::size_t node : active) {
                    if (node == selected || node == previous) continue;
                    capacity[previous][node] += capacity[selected][node];
                    capacity[node][previous] = capacity[previous][node];
                }
                const auto found = std::find(active.begin(), active.end(), selected);
                active.erase(found);
                break;
            }

            added[selected] = true;
            previous = selected;
            for (std::size_t node : active) {
                if (!added[node]) connection[node] += capacity[selected][node];
            }
        }
    }
    return best;
}

}  // namespace graph
}  // namespace ca

#endif  // GRAPH_EDGE_CONNECTIVITY_HPP
