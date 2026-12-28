// bridges.hpp — deterministic bridges of a simple undirected graph.
// ====================================================================
//
// A bridge is an edge whose removal increases the connected-component count.
// The Graph API has no parallel-edge representation, so Tarjan's parent-edge
// rule is sufficient. Self-loops never disconnect a graph and are not returned.

#ifndef GRAPH_BRIDGES_HPP
#define GRAPH_BRIDGES_HPP

#include <algorithm>
#include <cstddef>
#include <map>
#include <string>
#include <utility>
#include <vector>

#include "graph.hpp"

namespace ca {
namespace graph {

using BridgeEdge = std::pair<std::string, std::string>;

// Return every bridge as a canonical (left <= right) endpoint pair, sorted in
// lexicographic order. All disconnected components are traversed. Edge
// weights and properties do not affect connectivity.
inline std::vector<BridgeEdge> bridges(const Graph& graph) {
    std::map<std::string, std::size_t> discovery;
    std::map<std::string, std::size_t> low;
    std::vector<BridgeEdge> result;
    std::size_t clock = 0;

    struct Frame {
        std::string node;
        std::string parent;
        bool has_parent;
        std::vector<std::string> neighbors;
        std::size_t next_neighbor;
    };

    for (const std::string& node : graph.nodes()) {
        if (discovery.find(node) != discovery.end()) {
            continue;
        }

        discovery[node] = clock;
        low[node] = clock;
        ++clock;
        std::vector<Frame> pending;
        pending.push_back({node, std::string{}, false, graph.neighbors(node), 0});

        while (!pending.empty()) {
            Frame& frame = pending.back();
            if (frame.next_neighbor == frame.neighbors.size()) {
                Frame finished = std::move(frame);
                pending.pop_back();
                if (finished.has_parent) {
                    low[finished.parent] =
                        std::min(low[finished.parent], low[finished.node]);
                    if (low[finished.node] > discovery[finished.parent]) {
                        if (finished.node <= finished.parent) {
                            result.emplace_back(finished.node, finished.parent);
                        } else {
                            result.emplace_back(finished.parent, finished.node);
                        }
                    }
                }
                continue;
            }

            const std::string current = frame.node;
            const std::string neighbor = frame.neighbors[frame.next_neighbor];
            ++frame.next_neighbor;
            if (frame.has_parent && neighbor == frame.parent) {
                continue;
            }

            const auto found = discovery.find(neighbor);
            if (found == discovery.end()) {
                discovery[neighbor] = clock;
                low[neighbor] = clock;
                ++clock;
                pending.push_back(
                    {neighbor, current, true, graph.neighbors(neighbor), 0});
            } else {
                low[current] = std::min(low[current], found->second);
            }
        }
    }

    std::sort(result.begin(), result.end());
    return result;
}

}  // namespace graph
}  // namespace ca

#endif  // GRAPH_BRIDGES_HPP
