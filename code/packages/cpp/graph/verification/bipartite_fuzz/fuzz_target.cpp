// Byte-driven parity-DSU differential oracle for is_bipartite().
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <map>
#include <string>
#include <utility>
#include <vector>

#include "bipartite.hpp"

namespace g = ca::graph;

class ParityDsu {
  public:
    explicit ParityDsu(std::size_t size)
        : parent_(size), rank_(size, 0u), parity_(size, 0u) {
        for (std::size_t i = 0; i < size; ++i) {
            parent_[i] = i;
        }
    }

    bool require_opposite(std::size_t left, std::size_t right) {
        const auto lhs = find(left);
        const auto rhs = find(right);
        if (lhs.first == rhs.first) {
            return static_cast<std::uint8_t>(lhs.second ^ rhs.second) == 1u;
        }
        const std::uint8_t relation = static_cast<std::uint8_t>(
            lhs.second ^ rhs.second ^ static_cast<std::uint8_t>(1u));
        if (rank_[lhs.first] < rank_[rhs.first]) {
            parent_[lhs.first] = rhs.first;
            parity_[lhs.first] = relation;
        } else {
            parent_[rhs.first] = lhs.first;
            parity_[rhs.first] = relation;
            if (rank_[lhs.first] == rank_[rhs.first]) {
                ++rank_[lhs.first];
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

extern "C" int LLVMFuzzerTestOneInput(const std::uint8_t* data,
                                      std::size_t size) {
    if (size == 0u) {
        return 0;
    }
    const std::size_t node_count = 1u + data[0] % 8u;
    std::vector<std::string> nodes;
    for (std::size_t i = 0; i < node_count; ++i) {
        nodes.push_back("f" + std::to_string(i));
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
                     static_cast<std::uint8_t>(1u << (bit % 8u))) != 0u) {
                    graph.add_edge(nodes[left], nodes[right], 1.0);
                }
                ++bit;
            }
        }
        if (g::is_bipartite(graph) != parity_dsu_oracle(graph)) {
            std::abort();
        }
    }
    return 0;
}
