// Vertex-biconnected edge-block oracle from simple-cycle co-occurrence.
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

#include "biconnected_components.hpp"

namespace g = ca::graph;
using Edge = std::pair<std::size_t, std::size_t>;
using Components = std::vector<std::vector<std::string>>;

struct DisjointSet {
    explicit DisjointSet(std::size_t count) : parent(count), rank(count, 0u) {
        for (std::size_t i = 0; i < count; ++i) parent[i] = i;
    }
    std::size_t find(std::size_t item) {
        if (parent[item] != item) parent[item] = find(parent[item]);
        return parent[item];
    }
    void unite(std::size_t left, std::size_t right) {
        left = find(left); right = find(right);
        if (left == right) return;
        if (rank[left] < rank[right]) std::swap(left, right);
        parent[right] = left;
        if (rank[left] == rank[right]) ++rank[left];
    }
    std::vector<std::size_t> parent;
    std::vector<unsigned> rank;
};

static std::vector<Edge> non_loop_edges(const g::Graph& graph,
                                        const std::vector<std::string>& nodes) {
    std::map<std::string, std::size_t> index;
    for (std::size_t i = 0; i < nodes.size(); ++i) index[nodes[i]] = i;
    std::vector<Edge> edges;
    for (const g::WeightedEdge& edge : graph.edges()) {
        std::size_t left = index.at(edge.left), right = index.at(edge.right);
        if (left == right) continue;
        if (right < left) std::swap(left, right);
        edges.emplace_back(left, right);
    }
    std::sort(edges.begin(), edges.end());
    return edges;
}

static bool selected_mask_is_one_simple_cycle(const std::vector<Edge>& edges,
                                               std::size_t mask,
                                               std::size_t node_count) {
    std::vector<std::size_t> degree(node_count, 0u);
    std::vector<std::vector<std::size_t>> adjacency(node_count);
    std::size_t selected = 0;
    std::size_t start = node_count;
    for (std::size_t id = 0; id < edges.size(); ++id) {
        if ((mask & (static_cast<std::size_t>(1u) << id)) == 0u) continue;
        ++selected;
        const auto [left, right] = edges[id];
        ++degree[left]; ++degree[right];
        adjacency[left].push_back(right);
        adjacency[right].push_back(left);
        start = left;
    }
    if (selected < 3u) return false;
    for (std::size_t node = 0; node < node_count; ++node) {
        if (degree[node] != 0u && degree[node] != 2u) return false;
    }
    std::vector<bool> visited(node_count, false);
    std::vector<std::size_t> pending{start};
    visited[start] = true;
    while (!pending.empty()) {
        const std::size_t node = pending.back(); pending.pop_back();
        for (std::size_t neighbor : adjacency[node]) {
            if (!visited[neighbor]) {
                visited[neighbor] = true;
                pending.push_back(neighbor);
            }
        }
    }
    for (std::size_t node = 0; node < node_count; ++node) {
        if (degree[node] != 0u && !visited[node]) return false;
    }
    return true;
}

static void union_cycle_edges_by_masks(const std::vector<Edge>& edges,
                                       std::size_t node_count,
                                       DisjointSet& sets) {
    const std::size_t limit = static_cast<std::size_t>(1u) << edges.size();
    for (std::size_t mask = 1u; mask < limit; ++mask) {
        if (!selected_mask_is_one_simple_cycle(edges, mask, node_count)) continue;
        std::size_t first = edges.size();
        for (std::size_t id = 0; id < edges.size(); ++id) {
            if ((mask & (static_cast<std::size_t>(1u) << id)) != 0u) {
                if (first == edges.size()) first = id;
                else sets.unite(first, id);
            }
        }
    }
}

static void union_cycle_edges_by_dfs(const std::vector<Edge>& edges,
                                     std::size_t node_count,
                                     DisjointSet& sets) {
    std::vector<std::vector<std::pair<std::size_t, std::size_t>>> adjacency(node_count);
    for (std::size_t id = 0; id < edges.size(); ++id) {
        adjacency[edges[id].first].push_back({edges[id].second, id});
        adjacency[edges[id].second].push_back({edges[id].first, id});
    }
    for (std::size_t start = 0; start < node_count; ++start) {
        std::vector<bool> on_path(node_count, false);
        std::vector<std::size_t> path_edges;
        on_path[start] = true;
        std::function<void(std::size_t)> visit = [&](std::size_t node) {
            for (const auto& [neighbor, edge_id] : adjacency[node]) {
                if (neighbor == start && path_edges.size() >= 2u) {
                    const std::size_t first = path_edges.front();
                    sets.unite(first, edge_id);
                    for (std::size_t id : path_edges) sets.unite(first, id);
                } else if (neighbor > start && !on_path[neighbor]) {
                    on_path[neighbor] = true;
                    path_edges.push_back(edge_id);
                    visit(neighbor);
                    path_edges.pop_back();
                    on_path[neighbor] = false;
                }
            }
        };
        visit(start);
    }
}

static Components cycle_oracle(const g::Graph& graph, bool use_masks) {
    const std::vector<std::string> nodes = graph.nodes();
    const std::vector<Edge> edges = non_loop_edges(graph, nodes);
    DisjointSet sets(edges.size());
    if (use_masks) union_cycle_edges_by_masks(edges, nodes.size(), sets);
    else union_cycle_edges_by_dfs(edges, nodes.size(), sets);

    std::map<std::size_t, std::vector<std::size_t>> edge_groups;
    std::vector<bool> has_non_loop_edge(nodes.size(), false);
    for (std::size_t id = 0; id < edges.size(); ++id) {
        const std::size_t root = sets.find(id);
        edge_groups[root].push_back(id);
        has_non_loop_edge[edges[id].first] = true;
        has_non_loop_edge[edges[id].second] = true;
    }
    Components result;
    for (const auto& group : edge_groups) {
        std::vector<std::size_t> members;
        for (std::size_t id : group.second) {
            members.push_back(edges[id].first);
            members.push_back(edges[id].second);
        }
        std::sort(members.begin(), members.end());
        members.erase(std::unique(members.begin(), members.end()), members.end());
        std::vector<std::string> block;
        for (std::size_t node : members) block.push_back(nodes[node]);
        result.push_back(block);
    }
    for (std::size_t node = 0; node < nodes.size(); ++node) {
        if (!has_non_loop_edge[node]) result.push_back({nodes[node]});
    }
    std::sort(result.begin(), result.end());
    return result;
}

static void check_graph(const g::Graph& graph, bool use_masks) {
    const Components expected = cycle_oracle(graph, use_masks);
    const Components actual = g::biconnected_components(graph);
    ISO_CHECK(actual == expected);
    ISO_CHECK(std::is_sorted(actual.begin(), actual.end()));
    for (const auto& block : actual) {
        ISO_CHECK(!block.empty());
        ISO_CHECK(std::is_sorted(block.begin(), block.end()));
    }
    ISO_CHECK(g::biconnected_components(graph) == actual);
}

static void exhaustive_topologies(g::Repr repr) {
    for (std::size_t count = 1; count <= 5; ++count) {
        const std::size_t slots = count * (count + 1u) / 2u;
        const std::size_t topology_count = static_cast<std::size_t>(1u) << slots;
        for (std::size_t mask = 0; mask < topology_count; ++mask) {
            g::Graph graph(repr);
            std::vector<std::string> nodes;
            for (std::size_t i = 0; i < count; ++i) {
                nodes.push_back("n" + std::to_string(i));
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
            check_graph(graph, true);
        }
    }
}

static std::uint32_t next_random(std::uint32_t& state) {
    state = state * 1664525u + 1013904223u;
    return state;
}

static void seeded_graphs(g::Repr repr) {
    std::uint32_t state = 0xB1C0A11u;
    for (std::size_t trial = 0; trial < 512u; ++trial) {
        const std::size_t count = 6u + next_random(state) % 3u;
        g::Graph graph(repr);
        std::vector<std::string> nodes;
        for (std::size_t i = 0; i < count; ++i) {
            nodes.push_back("s" + std::to_string(i));
            graph.add_node(nodes.back());
        }
        for (std::size_t left = 0; left < count; ++left) {
            for (std::size_t right = left; right < count; ++right) {
                if (next_random(state) % 5u == 0u) {
                    graph.add_edge(nodes[left], nodes[right], 1.0);
                }
            }
        }
        check_graph(graph, false);
    }
}

static void deep_path() {
    constexpr std::size_t count = 30000u;
    g::Graph graph(g::Repr::AdjacencyList);
    for (std::size_t i = 0; i + 1u < count; ++i) {
        graph.add_edge("p" + std::to_string(i),
                       "p" + std::to_string(i + 1u), 1.0);
    }
    const Components blocks = g::biconnected_components(graph);
    Components expected;
    for (const g::WeightedEdge& edge : graph.edges()) {
        expected.push_back({edge.left, edge.right});
    }
    std::sort(expected.begin(), expected.end());
    ISO_CHECK(blocks.size() == count - 1u);
    for (const auto& block : blocks) ISO_CHECK(block.size() == 2u);
    ISO_CHECK(blocks == expected);
}

int main() {
    for (g::Repr repr : {g::Repr::AdjacencyList, g::Repr::AdjacencyMatrix}) {
        g::Graph figure_eight(repr);
        figure_eight.add_edge("A", "B", 1.0);
        figure_eight.add_edge("B", "C", 1.0);
        figure_eight.add_edge("C", "A", 1.0);
        figure_eight.add_edge("A", "D", 1.0);
        figure_eight.add_edge("D", "E", 1.0);
        figure_eight.add_edge("E", "A", 1.0);
        figure_eight.add_edge("E", "F", 1.0);
        figure_eight.add_edge("F", "F", 1.0);
        figure_eight.add_node("Z");
        check_graph(figure_eight, true);
        ISO_CHECK((g::biconnected_components(figure_eight) ==
                   Components{{"A", "B", "C"}, {"A", "D", "E"},
                              {"E", "F"}, {"Z"}}));

        g::Graph root_cases(repr);
        root_cases.add_edge("R", "A", 1.0);
        root_cases.add_edge("R", "B", 1.0);
        root_cases.add_edge("R", "C", 1.0);
        root_cases.add_edge("A", "B", 1.0);
        check_graph(root_cases, true);

        g::Graph disconnected(repr);
        disconnected.add_edge("A", "B", 1.0);
        disconnected.add_edge("X", "Y", 1.0);
        disconnected.add_node("iso");
        check_graph(disconnected, true);

        exhaustive_topologies(repr);
        seeded_graphs(repr);
    }
    deep_path();
    return ISO_TEST_RESULT();
}
