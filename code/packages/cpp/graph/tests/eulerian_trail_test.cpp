// Tests for deterministic Eulerian trails using edge IDs, including loops.
#include "iso_test.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <limits>
#include <map>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "eulerian_trail.hpp"

namespace g = ca::graph;
using Edge = std::pair<std::size_t, std::size_t>;
using Endpoint = std::pair<std::string, std::string>;
using Trail = std::optional<std::vector<std::string>>;

static std::vector<Edge> edge_ids(const g::Graph& graph,
                                  const std::vector<std::string>& nodes) {
    std::map<std::string, std::size_t> index;
    for (std::size_t i = 0; i < nodes.size(); ++i) {
        index[nodes[i]] = i;
    }
    std::vector<Edge> edges;
    for (const g::WeightedEdge& edge : graph.edges()) {
        std::size_t left = index.at(edge.left);
        std::size_t right = index.at(edge.right);
        if (right < left) {
            std::swap(left, right);
        }
        edges.emplace_back(left, right);
    }
    std::sort(edges.begin(), edges.end());
    return edges;
}

static bool brute_edge_id_oracle(const g::Graph& graph) {
    const std::vector<std::string> nodes = graph.nodes();
    const std::vector<Edge> edges = edge_ids(graph, nodes);
    if (edges.empty()) {
        return true;
    }

    std::vector<std::size_t> degree(nodes.size(), 0u);
    std::vector<std::vector<std::size_t>> incident(nodes.size());
    for (std::size_t id = 0; id < edges.size(); ++id) {
        ++degree[edges[id].first];
        ++degree[edges[id].second];
        incident[edges[id].first].push_back(id);
        incident[edges[id].second].push_back(id);
    }

    // A trail cannot cross between distinct edge-bearing components. This
    // independent graph walk avoids enumerating impossible edge sequences.
    std::size_t start = nodes.size();
    for (std::size_t node = 0; node < nodes.size(); ++node) {
        if (degree[node] != 0u) {
            start = node;
            break;
        }
    }
    std::vector<bool> connected(nodes.size(), false);
    std::vector<std::size_t> pending{start};
    connected[start] = true;
    while (!pending.empty()) {
        const std::size_t node = pending.back();
        pending.pop_back();
        for (std::size_t id : incident[node]) {
            const std::size_t neighbor = edges[id].first == node
                                             ? edges[id].second
                                             : edges[id].first;
            if (!connected[neighbor]) {
                connected[neighbor] = true;
                pending.push_back(neighbor);
            }
        }
    }
    for (std::size_t node = 0; node < nodes.size(); ++node) {
        if (degree[node] != 0u && !connected[node]) {
            return false;
        }
    }

    const std::size_t masks = static_cast<std::size_t>(1u) << edges.size();
    std::vector<std::uint8_t> failed(nodes.size() * masks, 0u);
    const auto search = [&](auto&& self, std::size_t current, std::uint32_t used,
                            std::size_t used_count) -> bool {
        if (used_count == edges.size()) {
            return true;
        }
        const std::size_t key = current * masks + used;
        if (failed[key] != 0u) {
            return false;
        }
        for (std::size_t id = 0; id < edges.size(); ++id) {
            const std::uint32_t bit = static_cast<std::uint32_t>(1u << id);
            if ((used & bit) != 0u ||
                (edges[id].first != current && edges[id].second != current)) {
                continue;
            }
            const std::size_t next = edges[id].first == current
                                         ? edges[id].second
                                         : edges[id].first;
            if (self(self, next, used | bit, used_count + 1u)) {
                return true;
            }
        }
        failed[key] = 1u;
        return false;
    };

    for (std::size_t node = 0; node < nodes.size(); ++node) {
        if (degree[node] != 0u && search(search, node, 0u, 0u)) {
            return true;
        }
    }
    return false;
}

// Larger-graph theorem oracle: all edge-bearing vertices must be connected,
// and the number of odd-degree vertices must be zero or two.
static bool theorem_oracle(const g::Graph& graph) {
    const std::vector<std::string> nodes = graph.nodes();
    const std::vector<Edge> edges = edge_ids(graph, nodes);
    if (edges.empty()) {
        return true;
    }
    std::vector<std::size_t> degree(nodes.size(), 0u);
    std::vector<std::vector<std::size_t>> adjacency(nodes.size());
    for (const Edge& edge : edges) {
        ++degree[edge.first];
        ++degree[edge.second];
        adjacency[edge.first].push_back(edge.second);
        adjacency[edge.second].push_back(edge.first);
    }
    std::size_t odd = 0;
    std::size_t start = nodes.size();
    for (std::size_t node = 0; node < nodes.size(); ++node) {
        if ((degree[node] & 1u) != 0u) {
            ++odd;
        }
        if (degree[node] != 0u && start == nodes.size()) {
            start = node;
        }
    }
    if (odd != 0u && odd != 2u) {
        return false;
    }
    std::vector<bool> visited(nodes.size(), false);
    std::vector<std::size_t> pending{start};
    visited[start] = true;
    while (!pending.empty()) {
        const std::size_t node = pending.back();
        pending.pop_back();
        for (std::size_t neighbor : adjacency[node]) {
            if (!visited[neighbor]) {
                visited[neighbor] = true;
                pending.push_back(neighbor);
            }
        }
    }
    for (std::size_t node = 0; node < nodes.size(); ++node) {
        if (degree[node] != 0u && !visited[node]) {
            return false;
        }
    }
    return true;
}

static bool route_consumes_all_edges(const g::Graph& graph, const Trail& trail) {
    if (!trail.has_value()) {
        return false;
    }
    const std::vector<g::WeightedEdge> weighted_edges = graph.edges();
    if (weighted_edges.empty()) {
        return trail->empty();
    }
    if (trail->size() != weighted_edges.size() + 1u) {
        return false;
    }

    std::map<Endpoint, std::size_t> id_by_pair;
    for (std::size_t id = 0; id < weighted_edges.size(); ++id) {
        std::string left = weighted_edges[id].left;
        std::string right = weighted_edges[id].right;
        if (right < left) {
            std::swap(left, right);
        }
        id_by_pair[{left, right}] = id;
    }
    std::vector<bool> used(weighted_edges.size(), false);
    for (std::size_t i = 1; i < trail->size(); ++i) {
        std::string left = (*trail)[i - 1u];
        std::string right = (*trail)[i];
        if (right < left) {
            std::swap(left, right);
        }
        const auto found = id_by_pair.find({left, right});
        if (found == id_by_pair.end() || used[found->second]) {
            return false;
        }
        used[found->second] = true;
    }
    return std::all_of(used.begin(), used.end(), [](bool value) { return value; });
}

static void check_small_graph(const g::Graph& graph) {
    const bool expected = brute_edge_id_oracle(graph);
    const Trail actual = g::eulerian_trail(graph);
    ISO_CHECK(actual.has_value() == expected);
    if (actual.has_value()) {
        ISO_CHECK(route_consumes_all_edges(graph, actual));
        ISO_CHECK(g::eulerian_trail(graph) == actual);
    }
}

static void check_exhaustive_topologies(g::Repr repr) {
    for (std::size_t node_count = 1; node_count <= 5; ++node_count) {
        const std::size_t edge_slots = node_count * (node_count + 1u) / 2u;
        const std::size_t topology_count = static_cast<std::size_t>(1u)
                                           << edge_slots;
        for (std::size_t mask = 0; mask < topology_count; ++mask) {
            g::Graph graph(repr);
            std::vector<std::string> nodes;
            for (std::size_t i = 0; i < node_count; ++i) {
                nodes.push_back("n" + std::to_string(i));
                graph.add_node(nodes.back());
            }
            std::size_t bit = 0;
            for (std::size_t left = 0; left < node_count; ++left) {
                for (std::size_t right = left; right < node_count; ++right) {
                    if ((mask & (static_cast<std::size_t>(1u) << bit)) != 0u) {
                        graph.add_edge(nodes[left], nodes[right], 1.0);
                    }
                    ++bit;
                }
            }
            check_small_graph(graph);
        }
    }
}

static std::uint32_t next_random(std::uint32_t& state) {
    state = state * 1664525u + 1013904223u;
    return state;
}

static void check_seeded_graphs(g::Repr repr) {
    std::uint32_t state = 0xE017A11u;
    for (std::size_t trial = 0; trial < 512; ++trial) {
        const std::size_t node_count = 6u + next_random(state) % 13u;
        g::Graph graph(repr);
        std::vector<std::string> nodes;
        for (std::size_t i = 0; i < node_count; ++i) {
            nodes.push_back("s" + std::to_string(i));
            graph.add_node(nodes.back());
        }
        for (std::size_t left = 0; left < node_count; ++left) {
            for (std::size_t right = left; right < node_count; ++right) {
                if (next_random(state) % 7u == 0u) {
                    graph.add_edge(nodes[left], nodes[right], 1.0);
                }
            }
        }
        const bool expected = theorem_oracle(graph);
        const Trail actual = g::eulerian_trail(graph);
        ISO_CHECK(actual.has_value() == expected);
        if (actual.has_value()) {
            ISO_CHECK(route_consumes_all_edges(graph, actual));
        }
    }
}

static void check_long_path() {
    constexpr std::size_t node_count = 30000u;
    g::Graph graph(g::Repr::AdjacencyList);
    for (std::size_t i = 0; i + 1u < node_count; ++i) {
        graph.add_edge("deep-" + std::to_string(i),
                       "deep-" + std::to_string(i + 1u), 1.0);
    }
    const Trail trail = g::eulerian_trail(graph);
    ISO_CHECK(trail.has_value());
    if (trail.has_value()) {
        ISO_CHECK(trail->size() == node_count);
        ISO_CHECK(route_consumes_all_edges(graph, trail));
    }
}

int main() {
    const g::Repr representations[2] = {g::Repr::AdjacencyList,
                                        g::Repr::AdjacencyMatrix};
    for (g::Repr repr : representations) {
        g::Graph edge_free(repr);
        edge_free.add_node("isolated");
        const Trail empty_trail = g::eulerian_trail(edge_free);
        ISO_CHECK(empty_trail.has_value());
        ISO_CHECK(empty_trail->empty());

        g::Graph loop(repr);
        loop.add_edge("L", "L", 0.0);
        check_small_graph(loop);
        ISO_CHECK((g::eulerian_trail(loop) ==
                   Trail{std::vector<std::string>{"L", "L"}}));

        g::Graph disconnected(repr);
        disconnected.add_edge("A", "B", 1.0);
        disconnected.add_edge("X", "Y", 1.0);
        disconnected.add_node("isolated");
        ISO_CHECK(!g::eulerian_trail(disconnected).has_value());

        g::Graph square(repr);
        square.add_edge("A", "B", 1.0);
        square.add_edge("B", "C", 1.0);
        square.add_edge("C", "D", 1.0);
        square.add_edge("D", "A", 1.0);
        check_small_graph(square);

        g::Graph weighted(repr);
        weighted.add_edge("A", "B", -17.0);
        weighted.add_edge("B", "C", std::numeric_limits<double>::infinity());
        const Trail weighted_route = g::eulerian_trail(weighted);
        ISO_CHECK(weighted_route.has_value());
        if (weighted_route.has_value()) {
            ISO_CHECK(route_consumes_all_edges(weighted, weighted_route));
        }

        check_exhaustive_topologies(repr);
        check_seeded_graphs(repr);
    }
    check_long_path();
    return ISO_TEST_RESULT();
}
