// Pairwise edge-removal oracle for deterministic 2-edge-connected components.
#include "iso_test.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <map>
#include <set>
#include <string>
#include <utility>
#include <vector>

#include "two_edge_connected_components.hpp"

namespace g = ca::graph;
using Endpoint = std::pair<std::string, std::string>;
using Components = std::vector<std::vector<std::string>>;

static std::vector<g::WeightedEdge> edges_of(const g::Graph& graph) {
    return graph.edges();
}

static bool connected_without_edge(const g::Graph& graph,
                                   const std::string& source,
                                   const std::string& target,
                                   std::size_t removed_edge) {
    if (source == target) return true;
    const std::vector<std::string> nodes = graph.nodes();
    const std::vector<g::WeightedEdge> edges = edges_of(graph);
    std::map<std::string, std::vector<std::string>> adjacency;
    for (const std::string& node : nodes) adjacency[node];
    for (std::size_t id = 0; id < edges.size(); ++id) {
        if (id == removed_edge) continue;
        adjacency[edges[id].left].push_back(edges[id].right);
        adjacency[edges[id].right].push_back(edges[id].left);
    }
    std::set<std::string> visited{source};
    std::vector<std::string> pending{source};
    while (!pending.empty()) {
        const std::string node = pending.back();
        pending.pop_back();
        for (const std::string& neighbor : adjacency[node]) {
            if (visited.insert(neighbor).second) {
                if (neighbor == target) return true;
                pending.push_back(neighbor);
            }
        }
    }
    return false;
}

static bool remains_connected_after_every_single_edge_removal(
    const g::Graph& graph, const std::string& left, const std::string& right) {
    const std::vector<g::WeightedEdge> edges = edges_of(graph);
    if (!connected_without_edge(graph, left, right, edges.size())) return false;
    for (std::size_t removed = 0; removed < edges.size(); ++removed) {
        if (!connected_without_edge(graph, left, right, removed)) return false;
    }
    return true;
}

static Components pairwise_oracle(const g::Graph& graph) {
    const std::vector<std::string> nodes = graph.nodes();
    std::vector<bool> assigned(nodes.size(), false);
    Components result;
    for (std::size_t left = 0; left < nodes.size(); ++left) {
        if (assigned[left]) continue;
        std::vector<std::string> component;
        for (std::size_t right = left; right < nodes.size(); ++right) {
            if (!assigned[right] &&
                remains_connected_after_every_single_edge_removal(
                    graph, nodes[left], nodes[right])) {
                assigned[right] = true;
                component.push_back(nodes[right]);
            }
        }
        std::sort(component.begin(), component.end());
        result.push_back(component);
    }
    std::sort(result.begin(), result.end());
    return result;
}

static void check_graph(const g::Graph& graph) {
    const Components actual = g::two_edge_connected_components(graph);
    const Components expected = pairwise_oracle(graph);
    ISO_CHECK(actual == expected);
    ISO_CHECK(std::is_sorted(actual.begin(), actual.end()));
    std::vector<std::string> flattened;
    for (const auto& component : actual) {
        ISO_CHECK(!component.empty());
        ISO_CHECK(std::is_sorted(component.begin(), component.end()));
        flattened.insert(flattened.end(), component.begin(), component.end());
    }
    std::sort(flattened.begin(), flattened.end());
    ISO_CHECK(flattened == graph.nodes());
    ISO_CHECK(g::two_edge_connected_components(graph) == actual);
}

static void exhaustive_topologies(g::Repr repr) {
    for (std::size_t count = 1; count <= 5; ++count) {
        const std::size_t edge_slots = count * (count + 1u) / 2u;
        const std::size_t topologies = static_cast<std::size_t>(1u) << edge_slots;
        for (std::size_t mask = 0; mask < topologies; ++mask) {
            g::Graph graph(repr);
            std::vector<std::string> nodes;
            for (std::size_t node = 0; node < count; ++node) {
                nodes.push_back("n" + std::to_string(node));
                graph.add_node(nodes.back());
            }
            std::size_t bit = 0;
            for (std::size_t left = 0; left < count; ++left) {
                for (std::size_t right = left; right < count; ++right) {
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

static void seeded_graphs(g::Repr repr) {
    std::uint32_t state = 0x2E2C0A11u;
    for (std::size_t trial = 0; trial < 512; ++trial) {
        const std::size_t count = 6u + next_random(state) % 13u;
        g::Graph graph(repr);
        std::vector<std::string> nodes;
        for (std::size_t node = 0; node < count; ++node) {
            nodes.push_back("s" + std::to_string(node));
            graph.add_node(nodes.back());
        }
        for (std::size_t left = 0; left < count; ++left) {
            for (std::size_t right = left; right < count; ++right) {
                if (next_random(state) % 7u == 0u) {
                    graph.add_edge(nodes[left], nodes[right], 1.0);
                }
            }
        }
        check_graph(graph);
    }
}

static void deep_path(g::Repr repr) {
    constexpr std::size_t count = 30000u;
    g::Graph graph(repr);
    for (std::size_t i = 0; i + 1u < count; ++i) {
        graph.add_edge("p" + std::to_string(i),
                       "p" + std::to_string(i + 1u), 1.0);
    }
    const Components actual = g::two_edge_connected_components(graph);
    ISO_CHECK(actual.size() == count);
    for (const auto& component : actual) ISO_CHECK(component.size() == 1u);
}

int main() {
    for (g::Repr repr : {g::Repr::AdjacencyList, g::Repr::AdjacencyMatrix}) {
        g::Graph empty(repr);
        empty.add_node("z");
        empty.add_node("a");
        ISO_CHECK((g::two_edge_connected_components(empty) ==
                   Components{{"a"}, {"z"}}));

        g::Graph cycle_and_tail(repr);
        cycle_and_tail.add_edge("A", "B", 1.0);
        cycle_and_tail.add_edge("B", "C", 1.0);
        cycle_and_tail.add_edge("C", "A", 1.0);
        cycle_and_tail.add_edge("C", "D", 1.0);
        cycle_and_tail.add_edge("D", "D", 1.0);
        check_graph(cycle_and_tail);
        ISO_CHECK((g::two_edge_connected_components(cycle_and_tail) ==
                   Components{{"A", "B", "C"}, {"D"}}));

        g::Graph disconnected(repr);
        disconnected.add_edge("A", "B", 1.0);
        disconnected.add_edge("X", "Y", 1.0);
        disconnected.add_node("iso");
        check_graph(disconnected);

        exhaustive_topologies(repr);
        seeded_graphs(repr);
    }
    deep_path(g::Repr::AdjacencyList);
    return ISO_TEST_RESULT();
}
