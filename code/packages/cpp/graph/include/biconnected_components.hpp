// biconnected_components.hpp — iterative vertex-biconnected edge blocks.
// ============================================================================

#ifndef GRAPH_BICONNECTED_COMPONENTS_HPP
#define GRAPH_BICONNECTED_COMPONENTS_HPP

#include <algorithm>
#include <cstddef>
#include <map>
#include <string>
#include <utility>
#include <vector>

#include "graph.hpp"

namespace ca {
namespace graph {

// Return sorted vertex sets for the graph's vertex-biconnected edge blocks.
// Articulation vertices may occur in several blocks. A bridge forms a
// two-vertex block; vertices without non-loop edges are singleton blocks.
// Loops are ignored and Graph does not represent parallel edges.
inline std::vector<std::vector<std::string>> biconnected_components(
    const Graph& graph) {
    const std::vector<std::string> nodes = graph.nodes();
    std::map<std::string, std::size_t> index;
    for (std::size_t i = 0; i < nodes.size(); ++i) index[nodes[i]] = i;

    struct Edge { std::size_t left; std::size_t right; };
    struct Incidence { std::size_t neighbor; std::size_t edge_id; };
    struct Frame { std::size_t node; std::size_t next; };
    std::vector<Edge> edges;
    for (const WeightedEdge& edge : graph.edges()) {
        const std::size_t left = index.at(edge.left);
        const std::size_t right = index.at(edge.right);
        if (left == right) continue;
        edges.push_back(left < right ? Edge{left, right} : Edge{right, left});
    }
    std::sort(edges.begin(), edges.end(), [](const Edge& a, const Edge& b) {
        return a.left != b.left ? a.left < b.left : a.right < b.right;
    });

    std::vector<std::vector<Incidence>> adjacency(nodes.size());
    for (std::size_t id = 0; id < edges.size(); ++id) {
        adjacency[edges[id].left].push_back({edges[id].right, id});
        adjacency[edges[id].right].push_back({edges[id].left, id});
    }
    for (auto& row : adjacency) {
        std::sort(row.begin(), row.end(), [](const Incidence& a, const Incidence& b) {
            return a.neighbor != b.neighbor ? a.neighbor < b.neighbor
                                            : a.edge_id < b.edge_id;
        });
    }

    const std::size_t absent = nodes.size();
    const std::size_t no_edge = edges.size();
    std::vector<std::size_t> discovery(nodes.size(), 0u);
    std::vector<std::size_t> low(nodes.size(), 0u);
    std::vector<std::size_t> parent(nodes.size(), absent);
    std::vector<std::size_t> parent_edge(nodes.size(), no_edge);
    std::vector<std::size_t> edge_stack;
    std::vector<std::vector<std::string>> blocks;
    std::vector<bool> covered(nodes.size(), false);
    std::size_t clock = 0;

    const auto pop_block = [&](std::size_t stop_edge,
                               std::vector<std::size_t>& stack,
                               std::vector<std::vector<std::string>>& output,
                               std::vector<bool>& is_covered) {
        std::vector<std::size_t> members;
        while (!stack.empty()) {
            const std::size_t id = stack.back();
            stack.pop_back();
            members.push_back(edges[id].left);
            members.push_back(edges[id].right);
            if (id == stop_edge) break;
        }
        std::sort(members.begin(), members.end());
        members.erase(std::unique(members.begin(), members.end()), members.end());
        std::vector<std::string> block;
        for (std::size_t node : members) {
            is_covered[node] = true;
            block.push_back(nodes[node]);
        }
        if (!block.empty()) output.push_back(std::move(block));
    };

    for (std::size_t root = 0; root < nodes.size(); ++root) {
        if (discovery[root] != 0u) continue;
        discovery[root] = low[root] = ++clock;
        std::vector<Frame> frames{{root, 0u}};
        while (!frames.empty()) {
            Frame& frame = frames.back();
            const std::size_t node = frame.node;
            if (frame.next < adjacency[node].size()) {
                const Incidence incidence = adjacency[node][frame.next++];
                if (incidence.edge_id == parent_edge[node]) continue;
                const std::size_t neighbor = incidence.neighbor;
                if (discovery[neighbor] == 0u) {
                    parent[neighbor] = node;
                    parent_edge[neighbor] = incidence.edge_id;
                    edge_stack.push_back(incidence.edge_id);  // tree edge
                    discovery[neighbor] = low[neighbor] = ++clock;
                    frames.push_back({neighbor, 0u});
                } else if (discovery[neighbor] < discovery[node]) {
                    low[node] = std::min(low[node], discovery[neighbor]);
                    edge_stack.push_back(incidence.edge_id);  // back edge
                }
                continue;
            }

            frames.pop_back();
            if (parent[node] != absent) {
                const std::size_t ancestor = parent[node];
                low[ancestor] = std::min(low[ancestor], low[node]);
                if (low[node] >= discovery[ancestor]) {
                    pop_block(parent_edge[node], edge_stack, blocks, covered);
                }
            } else if (!edge_stack.empty()) {
                // A root's remaining edges form its final block.
                pop_block(no_edge, edge_stack, blocks, covered);
            }
        }
    }

    for (std::size_t node = 0; node < nodes.size(); ++node) {
        if (!covered[node]) blocks.push_back({nodes[node]});
    }
    std::sort(blocks.begin(), blocks.end());
    return blocks;
}

}  // namespace graph
}  // namespace ca

#endif  // GRAPH_BICONNECTED_COMPONENTS_HPP
