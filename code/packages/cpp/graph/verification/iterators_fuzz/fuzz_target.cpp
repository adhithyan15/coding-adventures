// A bounded libFuzzer target. Every input is checked against both graph
// representations and the existing eager BFS/DFS APIs.
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <string>
#include <vector>

#include "graph_iterators.hpp"

namespace g = ca::graph;

using Names = std::vector<std::string>;

static void require_equal(const Names& actual, const Names& expected) {
    if (actual != expected) {
        std::abort();
    }
}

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
    for (const std::string& node : range) {
        result.push_back(node);
        if (result.size() == limit) {
            break;
        }
    }
    return result;
}

extern "C" int LLVMFuzzerTestOneInput(const std::uint8_t* data,
                                      std::size_t size) {
    if (size == 0) {
        return 0;
    }

    const std::size_t node_count = 1u + static_cast<std::size_t>(data[0] % 8u);
    Names nodes;
    for (std::size_t i = 0; i < node_count; ++i) {
        nodes.push_back("n" + std::to_string(i));
    }

    const g::Repr representations[2] = {g::Repr::AdjacencyList,
                                        g::Repr::AdjacencyMatrix};
    for (g::Repr repr : representations) {
        g::Graph graph(repr);
        for (const std::string& node : nodes) {
            graph.add_node(node);
        }

        std::size_t bit = 0;
        for (std::size_t left = 0; left < node_count; ++left) {
            for (std::size_t right = left; right < node_count; ++right) {
                const std::size_t byte_index = 1u + bit / 8u;
                if (byte_index < size &&
                    (data[byte_index] &
                     (static_cast<std::uint8_t>(1u) << (bit % 8u))) != 0) {
                    graph.add_edge(nodes[left], nodes[right], 1.0);
                }
                ++bit;
            }
        }

        const std::size_t start_index =
            static_cast<std::size_t>(data[size - 1u]) % node_count;
        const std::string& start = nodes[start_index];
        const Names expected_bfs = g::bfs(graph, start);
        const Names expected_dfs = g::dfs(graph, start);
        require_equal(collect(g::bfs_range(graph, start)), expected_bfs);
        require_equal(collect(g::dfs_range(graph, start)), expected_dfs);

        const std::size_t bfs_limit =
            1u + static_cast<std::size_t>(data[0]) % expected_bfs.size();
        const std::size_t dfs_limit =
            1u + static_cast<std::size_t>(data[size - 1u]) % expected_dfs.size();
        require_equal(collect_prefix(g::bfs_range(graph, start), bfs_limit),
                      Names(expected_bfs.begin(),
                            expected_bfs.begin() +
                                static_cast<std::ptrdiff_t>(bfs_limit)));
        require_equal(collect_prefix(g::dfs_range(graph, start), dfs_limit),
                      Names(expected_dfs.begin(),
                            expected_dfs.begin() +
                                static_cast<std::ptrdiff_t>(dfs_limit)));
    }
    return 0;
}
