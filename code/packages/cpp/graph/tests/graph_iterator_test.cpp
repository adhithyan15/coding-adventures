// Tests for the C++17 lazy BFS/DFS ranges. These mirror the eager API for both
// graph representations and keep all loops portable under strict C++17.
#include "iso_test.h"

#include <cstdint>
#include <iterator>
#include <set>
#include <string>
#include <type_traits>
#include <utility>
#include <vector>

#include "graph_iterators.hpp"

namespace g = ca::graph;
using Names = std::vector<std::string>;

static Names collect(const g::GraphTraversalRange& range) {
    Names result;
    for (const std::string& node : range) {
        result.push_back(node);
    }
    return result;
}

static Names collect_prefix(const g::GraphTraversalRange& range,
                            std::size_t limit) {
    Names result;
    if (limit == 0) {
        return result;
    }
    for (const std::string& node : range) {
        result.push_back(node);
        if (result.size() == limit) {
            break;
        }
    }
    return result;
}

static Names prefix(const Names& names, std::size_t limit) {
    if (limit > names.size()) {
        limit = names.size();
    }
    return Names(names.begin(), names.begin() + static_cast<std::ptrdiff_t>(limit));
}

static void check_reachable_once(const g::Graph& graph,
                                 const std::string& start,
                                 const Names& traversal) {
    std::set<std::string> reachable;
    std::vector<std::string> pending{start};
    while (!pending.empty()) {
        std::string node = std::move(pending.back());
        pending.pop_back();
        if (!reachable.insert(node).second) {
            continue;
        }
        for (const std::string& neighbor : graph.neighbors(node)) {
            if (reachable.find(neighbor) == reachable.end()) {
                pending.push_back(neighbor);
            }
        }
    }

    const std::set<std::string> yielded(traversal.begin(), traversal.end());
    ISO_CHECK(yielded == reachable);
    ISO_CHECK(yielded.size() == traversal.size());
}

static void check_eager_parity(g::Graph& graph, const std::string& start) {
    const Names expected_bfs = g::bfs(graph, start);
    const Names expected_dfs = g::dfs(graph, start);
    ISO_CHECK(collect(g::bfs_range(graph, start)) == expected_bfs);
    ISO_CHECK(collect(g::dfs_range(graph, start)) == expected_dfs);
    check_reachable_once(graph, start, collect(g::bfs_range(graph, start)));
    check_reachable_once(graph, start, collect(g::dfs_range(graph, start)));

    const std::size_t cutoffs[] = {
        1u, (expected_bfs.size() + 1u) / 2u, expected_bfs.size()};
    for (std::size_t limit : cutoffs) {
        ISO_CHECK(collect_prefix(g::bfs_range(graph, start), limit) ==
                  prefix(expected_bfs, limit));
        ISO_CHECK(collect_prefix(g::dfs_range(graph, start), limit) ==
                  prefix(expected_dfs, limit));
    }
}

static void check_exhaustive_topologies(g::Repr repr) {
    for (std::size_t node_count = 1; node_count <= 4; ++node_count) {
        const std::size_t edge_slots = node_count * (node_count + 1u) / 2u;
        const std::size_t topology_count = static_cast<std::size_t>(1u)
                                           << edge_slots;
        for (std::size_t mask = 0; mask < topology_count; ++mask) {
            g::Graph graph(repr);
            Names nodes;
            for (std::size_t i = 0; i < node_count; ++i) {
                nodes.push_back("n" + std::to_string(i));
                graph.add_node(nodes.back());
            }

            std::size_t bit = 0;
            for (std::size_t left = 0; left < node_count; ++left) {
                for (std::size_t right = left; right < node_count; ++right) {
                    if ((mask & (static_cast<std::size_t>(1u) << bit)) != 0) {
                        graph.add_edge(nodes[left], nodes[right], 1.0);
                    }
                    ++bit;
                }
            }

            for (const std::string& start : nodes) {
                check_eager_parity(graph, start);
            }
        }
    }
}

static std::uint32_t next_random(std::uint32_t& state) {
    state = state * 1664525u + 1013904223u;
    return state;
}

static void check_seeded_properties(g::Repr repr) {
    std::uint32_t state = 0x47524150u;
    for (std::size_t trial = 0; trial < 512; ++trial) {
        const std::size_t node_count = 1u + next_random(state) % 12u;
        g::Graph graph(repr);
        Names nodes;
        for (std::size_t i = 0; i < node_count; ++i) {
            nodes.push_back("p" + std::to_string(i));
            graph.add_node(nodes.back());
        }
        for (std::size_t left = 0; left < node_count; ++left) {
            for (std::size_t right = left; right < node_count; ++right) {
                if (next_random(state) % 5u == 0u) {
                    graph.add_edge(nodes[left], nodes[right], 1.0);
                }
            }
        }
        const std::size_t start_index = next_random(state) % node_count;
        check_eager_parity(graph, nodes[start_index]);
    }
}

int main() {
    static_assert(std::is_base_of<std::forward_iterator_tag,
                                  std::iterator_traits<
                                      g::GraphTraversalRange::iterator>::
                                          iterator_category>::value,
                  "GraphTraversalRange::iterator is a forward iterator");

    const g::Repr reprs[2] = {g::Repr::AdjacencyList,
                              g::Repr::AdjacencyMatrix};
    for (g::Repr repr : reprs) {
        // Neighbor ties and cycles must preserve the eager traversal order.
        {
            g::Graph graph(repr);
            graph.add_edge("A", "B", 1.0);
            graph.add_edge("A", "C", 1.0);
            graph.add_edge("B", "D", 1.0);
            graph.add_edge("C", "D", 1.0);
            graph.add_edge("D", "A", 1.0);
            check_eager_parity(graph, "A");
        }

        // A self-loop yields the start once; breaking after the first element
        // leaves the lazy cursor without expanding its neighbors.
        {
            g::Graph graph(repr);
            graph.add_edge("A", "A", 0.0);
            graph.add_edge("A", "B", 1.0);
            ISO_CHECK((collect_prefix(g::bfs_range(graph, "A"), 1u) ==
                       Names{"A"}));
            ISO_CHECK((collect_prefix(g::dfs_range(graph, "A"), 1u) ==
                       Names{"A"}));
            check_eager_parity(graph, "A");
        }

        // Every begin() starts independently. Cursor copies carry independent
        // frontier state, while their logical range identity is preserved.
        {
            g::Graph graph(repr);
            graph.add_edge("A", "B", 1.0);
            graph.add_edge("B", "C", 1.0);
            const g::GraphTraversalRange range = g::bfs_range(graph, "A");
            auto first = range.begin();
            auto second = range.begin();
            ISO_CHECK(first == second);
            const g::GraphTraversalRange range_copy = range;
            ISO_CHECK(range_copy.begin() == second);
            ISO_CHECK_EQ_UINT(
                static_cast<unsigned>(std::distance(range.begin(), range.end())),
                g::bfs(graph, "A").size());
            auto copied = first;
            ++first;
            ISO_CHECK(*first == "B");
            ISO_CHECK(*second == "A");
            ISO_CHECK(*copied == "A");
            auto previous = first++;
            ISO_CHECK(*previous == "B");
            ISO_CHECK(*first == "C");
            ISO_CHECK(first != second);

            const g::GraphTraversalRange other = g::bfs_range(graph, "A");
            ISO_CHECK(other.begin() != second);
            ISO_CHECK(range.end() == other.end());
        }

        // Factory validation is eager. Topology and source lifetime are
        // detached at factory time, including changes before begin().
        {
            g::Graph graph(repr);
            graph.add_node("A");
            bool threw = false;
            try {
                (void)g::bfs_range(graph, "missing");
            } catch (const g::Error& error) {
                threw = error.kind() == g::ErrorKind::NodeNotFound &&
                        std::string(error.what()) ==
                            "node not found: missing";
            }
            ISO_CHECK(threw);

            const g::GraphTraversalRange range = g::dfs_range(graph, "A");
            auto cursor = range.begin();
            ISO_CHECK(*cursor == "A");
            graph.add_edge("A", "B", 1.0);
            ++cursor;
            ISO_CHECK(cursor == range.end());
            ISO_CHECK((collect(range) == Names{"A"}));
            ISO_CHECK((collect(g::dfs_range(graph, "A")) ==
                       Names{"A", "B"}));
            graph.remove_node("A");
            ISO_CHECK((collect(range) == Names{"A"}));
        }

        // A range owns a detached topology snapshot and remains usable after
        // its source graph has been destroyed.
        {
            g::GraphTraversalRange range = [&]() {
                g::Graph graph(repr);
                graph.add_edge("A", "B", 1.0);
                return g::bfs_range(graph, "A");
            }();
            ISO_CHECK((collect(range) == Names{"A", "B"}));
        }

        check_exhaustive_topologies(repr);
        check_seeded_properties(repr);
    }

    return ISO_TEST_RESULT();
}
