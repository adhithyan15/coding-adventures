// articulation_points.hpp — deterministic cut vertices of an undirected graph.
// ==========================================================================
//
// Articulation points are defined by original-component-count vertex removal.
// The iterative low-link traversal handles disconnected components and loops
// without consuming the native call stack.

#ifndef GRAPH_ARTICULATION_POINTS_HPP
#define GRAPH_ARTICULATION_POINTS_HPP

#include <algorithm>
#include <cstddef>
#include <map>
#include <set>
#include <string>
#include <utility>
#include <vector>

#include "graph.hpp"

namespace ca {
namespace graph {

// Return the sorted node IDs whose removal increases the original number of
// connected components. Edge weights and properties do not affect the result.
inline std::vector<std::string> articulation_points(const Graph& graph) {
    std::map<std::string, std::size_t> discovery;
    std::map<std::string, std::size_t> low;
    std::set<std::string> points;
    std::size_t clock = 0;

    struct Frame {
        std::string node;
        std::string parent;
        bool has_parent;
        std::vector<std::string> neighbors;
        std::size_t next_neighbor;
        std::size_t child_count;
    };

    for (const std::string& root : graph.nodes()) {
        if (discovery.find(root) != discovery.end()) {
            continue;
        }

        discovery[root] = clock;
        low[root] = clock;
        ++clock;
        std::vector<Frame> pending;
        pending.push_back(
            {root, std::string{}, false, graph.neighbors(root), 0, 0});

        while (!pending.empty()) {
            Frame& frame = pending.back();
            if (frame.next_neighbor == frame.neighbors.size()) {
                Frame finished = std::move(frame);
                pending.pop_back();
                if (finished.has_parent) {
                    Frame& parent = pending.back();
                    low[finished.parent] =
                        std::min(low[finished.parent], low[finished.node]);
                    if (parent.has_parent) {
                        if (low[finished.node] >= discovery[finished.parent]) {
                            points.insert(finished.parent);
                        }
                    } else if (parent.child_count > 1u) {
                        points.insert(finished.parent);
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
                ++frame.child_count;
                discovery[neighbor] = clock;
                low[neighbor] = clock;
                ++clock;
                pending.push_back({neighbor, current, true,
                                   graph.neighbors(neighbor), 0, 0});
            } else {
                low[current] = std::min(low[current], found->second);
            }
        }
    }

    return std::vector<std::string>(points.begin(), points.end());
}

}  // namespace graph
}  // namespace ca

#endif  // GRAPH_ARTICULATION_POINTS_HPP
