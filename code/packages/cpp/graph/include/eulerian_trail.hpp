// eulerian_trail.hpp — deterministic edge-once trails for simple undirected graphs.
// ============================================================================

#ifndef GRAPH_EULERIAN_TRAIL_HPP
#define GRAPH_EULERIAN_TRAIL_HPP

#include <algorithm>
#include <cstddef>
#include <deque>
#include <map>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "graph.hpp"

namespace ca {
namespace graph {

// Return a deterministic node sequence that consumes every edge exactly once,
// or nullopt when no trail exists. Edge-free graphs return an engaged empty
// sequence, even when they contain isolated vertices. Loops count twice toward
// degree and once as an edge. The Graph type does not represent multiedges.
inline std::optional<std::vector<std::string>> eulerian_trail(
    const Graph& graph) {
    std::vector<std::string> nodes = graph.nodes();
    std::map<std::string, std::size_t> index;
    for (std::size_t i = 0; i < nodes.size(); ++i) {
        index[nodes[i]] = i;
    }

    std::vector<WeightedEdge> edges = graph.edges();
    for (WeightedEdge& edge : edges) {
        if (edge.right < edge.left) {
            std::swap(edge.left, edge.right);
        }
    }
    std::sort(edges.begin(), edges.end(),
              [](const WeightedEdge& left, const WeightedEdge& right) {
                  if (left.left != right.left) {
                      return left.left < right.left;
                  }
                  return left.right < right.right;
              });
    if (edges.empty()) {
        return std::vector<std::string>{};
    }

    using Incidence = std::pair<std::size_t, std::size_t>;
    std::vector<std::vector<Incidence>> adjacency(nodes.size());
    std::vector<std::size_t> degree(nodes.size(), 0u);
    for (std::size_t edge_id = 0; edge_id < edges.size(); ++edge_id) {
        const std::size_t left = index.at(edges[edge_id].left);
        const std::size_t right = index.at(edges[edge_id].right);
        adjacency[left].emplace_back(right, edge_id);
        adjacency[right].emplace_back(left, edge_id);
        ++degree[left];
        ++degree[right];
    }
    for (std::vector<Incidence>& incidences : adjacency) {
        std::sort(incidences.begin(), incidences.end());
    }

    std::vector<std::size_t> odd_nodes;
    std::size_t start = nodes.size();
    for (std::size_t node = 0; node < nodes.size(); ++node) {
        if (degree[node] != 0u && start == nodes.size()) {
            start = node;
        }
        if ((degree[node] & 1u) != 0u) {
            odd_nodes.push_back(node);
        }
    }
    if (odd_nodes.size() != 0u && odd_nodes.size() != 2u) {
        return std::nullopt;
    }
    if (odd_nodes.size() == 2u) {
        start = odd_nodes.front();
    }

    std::vector<bool> connected(nodes.size(), false);
    std::deque<std::size_t> pending{start};
    connected[start] = true;
    while (!pending.empty()) {
        const std::size_t node = pending.front();
        pending.pop_front();
        for (const Incidence& incidence : adjacency[node]) {
            if (!connected[incidence.first]) {
                connected[incidence.first] = true;
                pending.push_back(incidence.first);
            }
        }
    }
    for (std::size_t node = 0; node < nodes.size(); ++node) {
        if (degree[node] != 0u && !connected[node]) {
            return std::nullopt;
        }
    }

    std::vector<bool> used(edges.size(), false);
    std::vector<std::size_t> cursor(nodes.size(), 0u);
    std::vector<std::size_t> stack{start};
    std::vector<std::size_t> reversed_route;
    reversed_route.reserve(edges.size() + 1u);
    std::size_t used_count = 0;

    while (!stack.empty()) {
        const std::size_t node = stack.back();
        std::size_t& next = cursor[node];
        while (next < adjacency[node].size() && used[adjacency[node][next].second]) {
            ++next;
        }
        if (next == adjacency[node].size()) {
            reversed_route.push_back(node);
            stack.pop_back();
            continue;
        }

        const Incidence incidence = adjacency[node][next];
        ++next;
        if (used[incidence.second]) {
            continue;
        }
        used[incidence.second] = true;
        ++used_count;
        stack.push_back(incidence.first);
    }

    if (used_count != edges.size() || reversed_route.size() != edges.size() + 1u) {
        return std::nullopt;
    }
    std::reverse(reversed_route.begin(), reversed_route.end());
    std::vector<std::string> result;
    result.reserve(reversed_route.size());
    for (std::size_t node : reversed_route) {
        result.push_back(nodes[node]);
    }
    return result;
}

}  // namespace graph
}  // namespace ca

#endif  // GRAPH_EULERIAN_TRAIL_HPP
