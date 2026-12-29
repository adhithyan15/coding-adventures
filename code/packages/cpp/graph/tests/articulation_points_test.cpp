// Tests for iterative articulation-point detection on both Graph layouts.
#include "iso_test.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <set>
#include <string>
#include <vector>

#include "articulation_points.hpp"

namespace g = ca::graph;
using Nodes = std::vector<std::string>;

static std::size_t component_count(const g::Graph& graph) {
    std::set<std::string> unseen;
    for (const std::string& node : graph.nodes()) {
        unseen.insert(node);
    }
    std::size_t count = 0;
    while (!unseen.empty()) {
        ++count;
        Nodes pending{*unseen.begin()};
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

// Independent articulation definition: remove each vertex from a graph copy
// and compare the remaining component count with the original graph.
static Nodes removal_oracle(const g::Graph& graph) {
    const std::size_t original = component_count(graph);
    Nodes result;
    for (const std::string& node : graph.nodes()) {
        g::Graph reduced = graph;
        reduced.remove_node(node);
        if (component_count(reduced) > original) {
            result.push_back(node);
        }
    }
    return result;
}

static void check_graph(const g::Graph& graph) {
    const Nodes actual = g::articulation_points(graph);
    const Nodes expected = removal_oracle(graph);
    ISO_CHECK(actual == expected);
    ISO_CHECK(std::is_sorted(actual.begin(), actual.end()));
}

static void check_exhaustive_topologies(g::Repr repr) {
    for (std::size_t node_count = 1; node_count <= 5; ++node_count) {
        const std::size_t edge_slots = node_count * (node_count + 1u) / 2u;
        const std::size_t topology_count = static_cast<std::size_t>(1u)
                                           << edge_slots;
        for (std::size_t mask = 0; mask < topology_count; ++mask) {
            g::Graph graph(repr);
            Nodes nodes;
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
    std::uint32_t state = 0xA471C0DEu;
    for (std::size_t trial = 0; trial < 512; ++trial) {
        const std::size_t node_count = 6u + next_random(state) % 13u;
        g::Graph graph(repr);
        Nodes nodes;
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

static void check_root_and_threshold_examples(g::Repr repr) {
    // A root with one DFS child is not an articulation point.
    g::Graph one_child(repr);
    one_child.add_edge("A", "B", 1.0);
    ISO_CHECK(removal_oracle(one_child).empty());
    ISO_CHECK(g::articulation_points(one_child).empty());

    // For the non-root cut vertex, the child's low value equals the cut
    // vertex discovery value because the descendant has a back edge to it.
    g::Graph equal_threshold(repr);
    equal_threshold.add_edge("0-root", "1-cut", 1.0);
    equal_threshold.add_edge("1-cut", "2-child", 1.0);
    equal_threshold.add_edge("2-child", "3-back", 1.0);
    equal_threshold.add_edge("3-back", "1-cut", 1.0);
    ISO_CHECK((removal_oracle(equal_threshold) == Nodes{"1-cut"}));
    ISO_CHECK((g::articulation_points(equal_threshold) == Nodes{"1-cut"}));
}

static void check_deep_chain() {
    constexpr std::size_t node_count = 30000u;
    g::Graph graph(g::Repr::AdjacencyList);
    Nodes expected;
    for (std::size_t i = 0; i + 1u < node_count; ++i) {
        graph.add_edge("deep-" + std::to_string(i),
                       "deep-" + std::to_string(i + 1u), 1.0);
    }
    for (std::size_t i = 1; i + 1u < node_count; ++i) {
        expected.push_back("deep-" + std::to_string(i));
    }
    std::sort(expected.begin(), expected.end());
    ISO_CHECK(g::articulation_points(graph) == expected);
}

int main() {
    const g::Repr representations[2] = {g::Repr::AdjacencyList,
                                        g::Repr::AdjacencyMatrix};
    for (g::Repr repr : representations) {
        check_root_and_threshold_examples(repr);

        g::Graph empty(repr);
        ISO_CHECK(g::articulation_points(empty).empty());

        g::Graph disconnected(repr);
        disconnected.add_edge("A", "B", 1.0);
        disconnected.add_edge("B", "C", 1.0);
        disconnected.add_edge("X", "Y", 1.0);
        disconnected.add_edge("Z", "Z", 0.0);
        ISO_CHECK((g::articulation_points(disconnected) == Nodes{"B"}));
        check_graph(disconnected);

        check_exhaustive_topologies(repr);
        check_seeded_graphs(repr);
    }

    check_deep_chain();
    return ISO_TEST_RESULT();
}
