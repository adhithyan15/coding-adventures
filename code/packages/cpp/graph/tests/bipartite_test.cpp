// Tests for whole-graph two-colorability using assignment and parity-DSU oracles.
#include "iso_test.h"

#include <cstddef>
#include <cstdint>
#include <map>
#include <string>
#include <utility>
#include <vector>

#include "bipartite.hpp"

namespace g = ca::graph;

static bool assignment_oracle(const g::Graph& graph) {
    const std::vector<std::string> nodes = graph.nodes();
    std::map<std::string, std::size_t> index;
    for (std::size_t i = 0; i < nodes.size(); ++i) {
        index[nodes[i]] = i;
    }
    const std::size_t assignments = static_cast<std::size_t>(1u) << nodes.size();
    for (std::size_t mask = 0; mask < assignments; ++mask) {
        bool valid = true;
        for (const g::WeightedEdge& edge : graph.edges()) {
            const std::size_t left = index.at(edge.left);
            const std::size_t right = index.at(edge.right);
            const bool left_color = ((mask >> left) & 1u) != 0u;
            const bool right_color = ((mask >> right) & 1u) != 0u;
            if (left == right || left_color == right_color) {
                valid = false;
                break;
            }
        }
        if (valid) {
            return true;
        }
    }
    return false;
}

class ParityDsu {
  public:
    explicit ParityDsu(std::size_t size)
        : parent_(size), rank_(size, 0u), parity_(size, 0u) {
        for (std::size_t i = 0; i < size; ++i) {
            parent_[i] = i;
        }
    }

    // Add the constraint color[left] XOR color[right] == 1.
    bool require_opposite(std::size_t left, std::size_t right) {
        const auto left_root = find(left);
        const auto right_root = find(right);
        if (left_root.first == right_root.first) {
            return static_cast<std::uint8_t>(left_root.second ^ right_root.second)
                   == 1u;
        }

        const std::uint8_t root_parity = static_cast<std::uint8_t>(
            left_root.second ^ right_root.second ^ static_cast<std::uint8_t>(1u));
        if (rank_[left_root.first] < rank_[right_root.first]) {
            parent_[left_root.first] = right_root.first;
            parity_[left_root.first] = root_parity;
        } else {
            parent_[right_root.first] = left_root.first;
            parity_[right_root.first] = root_parity;
            if (rank_[left_root.first] == rank_[right_root.first]) {
                ++rank_[left_root.first];
            }
        }
        return true;
    }

  private:
    std::pair<std::size_t, std::uint8_t> find(std::size_t node) {
        if (parent_[node] == node) {
            return {node, 0u};
        }
        const auto root = find(parent_[node]);
        parity_[node] = static_cast<std::uint8_t>(parity_[node] ^ root.second);
        parent_[node] = root.first;
        return {parent_[node], parity_[node]};
    }

    std::vector<std::size_t> parent_;
    std::vector<std::size_t> rank_;
    std::vector<std::uint8_t> parity_;
};

static bool parity_dsu_oracle(const g::Graph& graph) {
    const std::vector<std::string> nodes = graph.nodes();
    std::map<std::string, std::size_t> index;
    for (std::size_t i = 0; i < nodes.size(); ++i) {
        index[nodes[i]] = i;
    }
    ParityDsu dsu(nodes.size());
    for (const g::WeightedEdge& edge : graph.edges()) {
        if (!dsu.require_opposite(index.at(edge.left), index.at(edge.right))) {
            return false;
        }
    }
    return true;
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
            ISO_CHECK(g::is_bipartite(graph) == assignment_oracle(graph));
        }
    }
}

static std::uint32_t next_random(std::uint32_t& state) {
    state = state * 1664525u + 1013904223u;
    return state;
}

static void check_seeded_graphs(g::Repr repr) {
    std::uint32_t state = 0xB1B4A17Eu;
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
        ISO_CHECK(g::is_bipartite(graph) == parity_dsu_oracle(graph));
    }
}

static void check_examples(g::Repr repr) {
    g::Graph empty(repr);
    ISO_CHECK(g::is_bipartite(empty));

    g::Graph isolated(repr);
    isolated.add_node("isolated");
    ISO_CHECK(g::is_bipartite(isolated));

    g::Graph loop(repr);
    loop.add_edge("L", "L", 0.0);
    ISO_CHECK(!g::is_bipartite(loop));

    g::Graph odd_cycle(repr);
    odd_cycle.add_edge("A", "B", -1.0);
    odd_cycle.add_edge("B", "C", 0.0);
    odd_cycle.add_edge("C", "A", 2.0);
    ISO_CHECK(!g::is_bipartite(odd_cycle));

    g::Graph even_cycle(repr);
    even_cycle.add_edge("A", "B", 1.0);
    even_cycle.add_edge("B", "C", 1.0);
    even_cycle.add_edge("C", "D", 1.0);
    even_cycle.add_edge("D", "A", 1.0);
    ISO_CHECK(g::is_bipartite(even_cycle));

    g::Graph weighted_path(repr);
    weighted_path.add_edge("P", "Q", -17.0);
    weighted_path.add_edge("Q", "R", 0.0);
    ISO_CHECK(g::is_bipartite(weighted_path));

    g::Graph disconnected(repr);
    disconnected.add_edge("A", "B", 1.0);
    disconnected.add_edge("B", "C", 1.0);
    disconnected.add_edge("X", "Y", 1.0);
    disconnected.add_edge("Y", "Z", 1.0);
    disconnected.add_edge("Z", "X", 1.0);
    ISO_CHECK(!g::is_bipartite(disconnected));
}

static void check_deep_path() {
    constexpr std::size_t node_count = 30000u;
    g::Graph graph(g::Repr::AdjacencyList);
    for (std::size_t i = 0; i + 1u < node_count; ++i) {
        graph.add_edge("deep-" + std::to_string(i),
                       "deep-" + std::to_string(i + 1u), 1.0);
    }
    ISO_CHECK(g::is_bipartite(graph));
}

int main() {
    const g::Repr representations[2] = {g::Repr::AdjacencyList,
                                        g::Repr::AdjacencyMatrix};
    for (g::Repr repr : representations) {
        check_examples(repr);
        check_exhaustive_topologies(repr);
        check_seeded_graphs(repr);
    }
    check_deep_path();
    return ISO_TEST_RESULT();
}
