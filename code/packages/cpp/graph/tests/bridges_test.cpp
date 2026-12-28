// Tests for deterministic bridges on simple undirected graphs.
#include "iso_test.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <map>
#include <set>
#include <string>
#include <utility>
#include <vector>

#include "bridges.hpp"

namespace g = ca::graph;
using Edge = g::BridgeEdge;
using Edges = std::vector<Edge>;

static std::size_t component_count(const g::Graph& graph) {
    std::set<std::string> unseen;
    for (const std::string& node : graph.nodes()) {
        unseen.insert(node);
    }

    std::size_t count = 0;
    while (!unseen.empty()) {
        ++count;
        std::vector<std::string> pending{*unseen.begin()};
        unseen.erase(pending.back());
        while (!pending.empty()) {
            std::string node = std::move(pending.back());
            pending.pop_back();
            for (const std::string& neighbor : graph.neighbors(node)) {
                if (unseen.erase(neighbor) != 0u) {
                    pending.push_back(neighbor);
                }
            }
        }
    }
    return count;
}

// Independent definition: an edge is a bridge exactly when removing it
// increases the number of connected components.
static Edges edge_removal_oracle(const g::Graph& graph) {
    const std::size_t before = component_count(graph);
    Edges expected;
    for (const g::WeightedEdge& edge : graph.edges()) {
        g::Graph reduced = graph;
        reduced.remove_edge(edge.left, edge.right);
        if (component_count(reduced) > before) {
            if (edge.left <= edge.right) {
                expected.emplace_back(edge.left, edge.right);
            } else {
                expected.emplace_back(edge.right, edge.left);
            }
        }
    }
    std::sort(expected.begin(), expected.end());
    return expected;
}

static void check_graph(const g::Graph& graph) {
    const Edges actual = g::bridges(graph);
    const Edges expected = edge_removal_oracle(graph);
    ISO_CHECK(actual == expected);
    ISO_CHECK(std::is_sorted(actual.begin(), actual.end()));
    for (const Edge& edge : actual) {
        ISO_CHECK(edge.first <= edge.second);
        ISO_CHECK(edge.first != edge.second);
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
            check_graph(graph);
        }
    }
}

static std::uint32_t next_random(std::uint32_t& state) {
    state = state * 1664525u + 1013904223u;
    return state;
}

static void check_seeded_graphs(g::Repr repr) {
    std::uint32_t state = 0xB12D63u;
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
        check_graph(graph);
    }
}

static Edges faulty_ancestor_bridges(const g::Graph& graph) {
    std::map<std::string, std::size_t> discovery;
    Edges result;
    std::size_t clock = 0;
    std::function<void(const std::string&, const std::string&, bool)> visit;
    visit = [&](const std::string& node, const std::string& parent,
                bool has_parent) {
        discovery[node] = clock++;
        for (const std::string& neighbor : graph.neighbors(node)) {
            if (has_parent && neighbor == parent) {
                continue;
            }
            const auto found = discovery.find(neighbor);
            if (found == discovery.end()) {
                visit(neighbor, node, true);
            } else if (found->second < discovery[node]) {
                // Mutant: every visited ancestor edge is reported, without a
                // low-link check to see whether another path reconnects it.
                result.emplace_back(std::min(node, neighbor),
                                    std::max(node, neighbor));
            }
        }
    };
    for (const std::string& node : graph.nodes()) {
        if (discovery.find(node) == discovery.end()) {
            visit(node, std::string{}, false);
        }
    }
    std::sort(result.begin(), result.end());
    result.erase(std::unique(result.begin(), result.end()), result.end());
    return result;
}

static Edges faulty_loop_bridges(const g::Graph& graph) {
    Edges result;
    for (const std::string& node : graph.nodes()) {
        if (graph.has_edge(node, node)) {
            // Mutant: wrongly treats a loop as an edge that disconnects its
            // vertex when removed.
            result.emplace_back(node, node);
        }
    }
    return result;
}

static void check_negative_controls(g::Repr repr) {
    // A faulty DFS low-link implementation that reports a visited ancestor as
    // a bridge must be rejected by the independent edge-removal oracle.
    g::Graph triangle(repr);
    triangle.add_edge("A", "B", 1.0);
    triangle.add_edge("B", "C", 1.0);
    triangle.add_edge("A", "C", 1.0);
    const Edges expected_triangle = edge_removal_oracle(triangle);
    const Edges faulty_ancestor = faulty_ancestor_bridges(triangle);
    ISO_CHECK(expected_triangle.empty());
    ISO_CHECK(expected_triangle != faulty_ancestor);

    // A second mutant reports every self-loop as a bridge; the same oracle
    // must reject it.
    g::Graph loop(repr);
    loop.add_edge("L", "L", 0.0);
    const Edges expected_loop = edge_removal_oracle(loop);
    const Edges faulty_loop = faulty_loop_bridges(loop);
    ISO_CHECK(expected_loop.empty());
    ISO_CHECK(expected_loop != faulty_loop);
}

static void check_deep_chain() {
    constexpr std::size_t node_count = 30000u;
    g::Graph graph(g::Repr::AdjacencyList);
    Edges expected;
    for (std::size_t i = 0; i + 1u < node_count; ++i) {
        const std::string left = "deep-" + std::to_string(i);
        const std::string right = "deep-" + std::to_string(i + 1u);
        graph.add_edge(left, right, 1.0);
        expected.emplace_back(std::min(left, right), std::max(left, right));
    }
    std::sort(expected.begin(), expected.end());
    ISO_CHECK(g::bridges(graph) == expected);
}

int main() {
    const g::Repr representations[2] = {g::Repr::AdjacencyList,
                                        g::Repr::AdjacencyMatrix};
    for (g::Repr repr : representations) {
        check_negative_controls(repr);

        g::Graph empty(repr);
        ISO_CHECK(g::bridges(empty).empty());

        g::Graph disconnected(repr);
        disconnected.add_edge("A", "B", 2.0);
        disconnected.add_edge("B", "C", 2.0);
        disconnected.add_edge("X", "Y", 2.0);
        disconnected.add_edge("Z", "Z", 0.0);
        ISO_CHECK((g::bridges(disconnected) ==
                   Edges{{"A", "B"}, {"B", "C"}, {"X", "Y"}}));
        check_graph(disconnected);

        check_exhaustive_topologies(repr);
        check_seeded_graphs(repr);
    }

    check_deep_chain();
    return ISO_TEST_RESULT();
}
