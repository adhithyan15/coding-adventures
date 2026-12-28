// vertex_connectivity.hpp — deterministic global unit-vertex connectivity.
// ============================================================================

#ifndef GRAPH_VERTEX_CONNECTIVITY_HPP
#define GRAPH_VERTEX_CONNECTIVITY_HPP

#include <algorithm>
#include <cstddef>
#include <map>
#include <queue>
#include <string>
#include <vector>

#include "graph.hpp"

namespace ca {
namespace graph {
namespace vertex_connectivity_detail {

struct ResidualEdge {
    std::size_t to;
    std::size_t reverse;
    std::size_t capacity;
};

inline void add_arc(std::vector<std::vector<ResidualEdge>>& network,
                    std::size_t from, std::size_t to, std::size_t capacity) {
    const std::size_t forward_reverse = network[to].size();
    const std::size_t reverse_reverse = network[from].size();
    network[from].push_back({to, forward_reverse, capacity});
    network[to].push_back({from, reverse_reverse, 0u});
}

inline std::size_t vertex_disjoint_paths(
    std::size_t node_count,
    const std::vector<std::vector<bool>>& adjacent,
    std::size_t source_vertex, std::size_t sink_vertex,
    std::size_t stop_at) {
    // Internal vertices have unit capacity. V is an effective infinity because
    // every finite separator has size at most V-2.
    const std::size_t infinity = node_count;
    std::vector<std::vector<ResidualEdge>> network(node_count * 2u);
    for (std::size_t vertex = 0; vertex < node_count; ++vertex) {
        const std::size_t capacity =
            vertex == source_vertex || vertex == sink_vertex ? infinity : 1u;
        add_arc(network, vertex * 2u, vertex * 2u + 1u, capacity);
    }
    for (std::size_t left = 0; left < node_count; ++left) {
        for (std::size_t right = left + 1u; right < node_count; ++right) {
            if (!adjacent[left][right]) continue;
            add_arc(network, left * 2u + 1u, right * 2u, infinity);
            add_arc(network, right * 2u + 1u, left * 2u, infinity);
        }
    }

    const std::size_t source = source_vertex * 2u + 1u;
    const std::size_t sink = sink_vertex * 2u;
    std::size_t flow = 0u;
    while (flow < stop_at) {
        std::vector<std::size_t> parent_vertex(network.size(), network.size());
        std::vector<std::size_t> parent_edge(network.size(), 0u);
        std::queue<std::size_t> pending;
        parent_vertex[source] = source;
        pending.push(source);
        while (!pending.empty() && parent_vertex[sink] == network.size()) {
            const std::size_t from = pending.front();
            pending.pop();
            for (std::size_t edge_index = 0; edge_index < network[from].size(); ++edge_index) {
                const ResidualEdge& edge = network[from][edge_index];
                if (edge.capacity == 0u || parent_vertex[edge.to] != network.size()) continue;
                parent_vertex[edge.to] = from;
                parent_edge[edge.to] = edge_index;
                pending.push(edge.to);
            }
        }
        if (parent_vertex[sink] == network.size()) break;

        std::size_t amount = stop_at - flow;
        for (std::size_t at = sink; at != source; at = parent_vertex[at]) {
            const ResidualEdge& edge = network[parent_vertex[at]][parent_edge[at]];
            amount = std::min(amount, edge.capacity);
        }
        for (std::size_t at = sink; at != source; at = parent_vertex[at]) {
            const std::size_t from = parent_vertex[at];
            const std::size_t edge_index = parent_edge[at];
            const std::size_t reverse = network[from][edge_index].reverse;
            network[from][edge_index].capacity -= amount;
            network[at][reverse].capacity += amount;
        }
        flow += amount;
    }
    return flow;
}

}  // namespace vertex_connectivity_detail

// Return the minimum number of non-endpoint vertices whose removal separates
// some pair of surviving vertices in a connected simple undirected graph.
// Disconnected graphs and graphs with at most one node return zero; complete
// graphs return V-1. Loops and weights are ignored; parallel edges are not
// representable by Graph.
inline std::size_t vertex_connectivity(const Graph& graph) {
    const std::vector<std::string> nodes = graph.nodes();
    const std::size_t count = nodes.size();
    if (count <= 1u) return 0u;

    std::map<std::string, std::size_t> index;
    for (std::size_t i = 0; i < count; ++i) index[nodes[i]] = i;
    std::vector<std::vector<bool>> adjacent(count, std::vector<bool>(count, false));
    for (const WeightedEdge& edge : graph.edges()) {
        const std::size_t left = index.at(edge.left);
        const std::size_t right = index.at(edge.right);
        if (left == right) continue;
        adjacent[left][right] = true;
        adjacent[right][left] = true;
    }

    std::vector<bool> reached(count, false);
    std::queue<std::size_t> pending;
    reached[0] = true;
    pending.push(0u);
    while (!pending.empty()) {
        const std::size_t from = pending.front();
        pending.pop();
        for (std::size_t to = 0; to < count; ++to) {
            if (adjacent[from][to] && !reached[to]) {
                reached[to] = true;
                pending.push(to);
            }
        }
    }
    if (std::find(reached.begin(), reached.end(), false) != reached.end()) return 0u;

    std::size_t best = count - 1u;
    for (std::size_t left = 0; left < count; ++left) {
        for (std::size_t right = left + 1u; right < count; ++right) {
            if (adjacent[left][right]) continue;
            const std::size_t paths = vertex_connectivity_detail::vertex_disjoint_paths(
                count, adjacent, left, right, best);
            best = std::min(best, paths);
            if (best == 1u) return 1u;
        }
    }
    return best;
}

}  // namespace graph
}  // namespace ca

#endif  // GRAPH_VERTEX_CONNECTIVITY_HPP
