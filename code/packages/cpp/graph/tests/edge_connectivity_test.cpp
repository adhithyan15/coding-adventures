// Exact anchored-cut oracle for the global unit-edge min-cut.
#include "iso_test.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <limits>
#include <string>
#include <utility>
#include <vector>

#include "edge_connectivity.hpp"

namespace g = ca::graph;
using Edge = std::pair<std::size_t, std::size_t>;

static std::size_t anchored_cut_oracle(std::size_t node_count,
                                       const std::vector<Edge>& edges) {
    if (node_count <= 1u) return 0u;
    std::size_t best = std::numeric_limits<std::size_t>::max();
    const std::size_t assignments = static_cast<std::size_t>(1u) << (node_count - 1u);
    for (std::size_t mask = 0; mask + 1u < assignments; ++mask) {
        std::size_t crossing = 0;
        for (const Edge& edge : edges) {
            const bool left_side = edge.first == 0u ||
                ((mask & (static_cast<std::size_t>(1u) << (edge.first - 1u))) != 0u);
            const bool right_side = edge.second == 0u ||
                ((mask & (static_cast<std::size_t>(1u) << (edge.second - 1u))) != 0u);
            if (left_side != right_side) ++crossing;
        }
        best = std::min(best, crossing);
    }
    return best;
}

static g::Graph build_graph(g::Repr repr, const std::vector<std::string>& nodes,
                            const std::vector<Edge>& edges, bool reverse_order) {
    g::Graph graph(repr);
    if (reverse_order) {
        for (auto node = nodes.rbegin(); node != nodes.rend(); ++node) graph.add_node(*node);
        for (auto edge = edges.rbegin(); edge != edges.rend(); ++edge) {
            graph.add_edge(nodes[edge->second], nodes[edge->first], -3.0);
        }
    } else {
        for (const std::string& node : nodes) graph.add_node(node);
        for (const Edge& edge : edges) {
            const double weight = (edge.first + edge.second) % 2u == 0u
                ? 1.0 : std::numeric_limits<double>::infinity();
            graph.add_edge(nodes[edge.first], nodes[edge.second], weight);
        }
    }
    return graph;
}

static void check_model(std::size_t node_count, const std::vector<Edge>& edges) {
    std::vector<std::string> nodes;
    for (std::size_t i = 0; i < node_count; ++i) nodes.push_back("n" + std::to_string(i));
    const std::size_t expected = anchored_cut_oracle(node_count, edges);
    for (g::Repr repr : {g::Repr::AdjacencyList, g::Repr::AdjacencyMatrix}) {
        const g::Graph forward = build_graph(repr, nodes, edges, false);
        const g::Graph reversed = build_graph(repr, nodes, edges, true);
        const std::size_t actual = g::edge_connectivity(forward);
        ISO_CHECK(actual == expected);
        ISO_CHECK(g::edge_connectivity(reversed) == expected);
        ISO_CHECK(g::edge_connectivity(reversed) == actual);
    }
}

static void exhaustive_loop_inclusive_topologies() {
    for (std::size_t node_count = 1; node_count <= 5; ++node_count) {
        const std::size_t slots = node_count * (node_count + 1u) / 2u;
        const std::size_t topology_count = static_cast<std::size_t>(1u) << slots;
        for (std::size_t mask = 0; mask < topology_count; ++mask) {
            std::vector<Edge> edges;
            std::size_t bit = 0;
            for (std::size_t left = 0; left < node_count; ++left) {
                for (std::size_t right = left; right < node_count; ++right) {
                    if ((mask & (static_cast<std::size_t>(1u) << bit)) != 0u) {
                        edges.emplace_back(left, right);
                    }
                    ++bit;
                }
            }
            check_model(node_count, edges);
        }
    }
}

static std::uint32_t next_random(std::uint32_t& state) {
    state = state * 1664525u + 1013904223u;
    return state;
}

static void seeded_adjacency_models() {
    std::uint32_t state = 0xED6EC011u;
    for (std::size_t trial = 0; trial < 256u; ++trial) {
        const std::size_t node_count = 6u + next_random(state) % 7u;
        std::vector<Edge> edges;
        for (std::size_t left = 0; left < node_count; ++left) {
            for (std::size_t right = left; right < node_count; ++right) {
                if (next_random(state) % 5u == 0u) edges.emplace_back(left, right);
            }
        }
        check_model(node_count, edges);
    }
}

static void explicit_fixtures() {
    check_model(0u, {});
    check_model(1u, {});
    check_model(1u, {{0u, 0u}});
    check_model(2u, {{0u, 1u}});  // K2 = 1.
    check_model(3u, {{0u, 1u}, {1u, 2u}, {0u, 2u}});  // cycle = 2.

    std::vector<Edge> complete;
    for (std::size_t left = 0; left < 5u; ++left) {
        for (std::size_t right = left + 1u; right < 5u; ++right) {
            complete.emplace_back(left, right);
        }
    }
    ISO_CHECK(anchored_cut_oracle(5u, complete) == 4u);
    check_model(5u, complete);  // K5 = 4.

    check_model(4u, {{0u, 1u}, {2u, 3u}});  // disconnected = 0.
    check_model(5u, {{0u, 1u}, {1u, 2u}, {0u, 2u},
                     {0u, 3u}, {3u, 4u}, {0u, 4u}});  // figure-eight = 2.
    check_model(5u, {{0u, 1u}, {1u, 2u}, {0u, 2u}, {3u, 3u}, {4u, 4u}});
}

int main() {
    explicit_fixtures();
    exhaustive_loop_inclusive_topologies();
    seeded_adjacency_models();
    return ISO_TEST_RESULT();
}
