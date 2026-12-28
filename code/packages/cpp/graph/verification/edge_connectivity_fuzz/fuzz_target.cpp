// Byte-driven independent anchored-cut oracle for edge connectivity.
#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <limits>
#include <string>
#include <utility>
#include <vector>

#include "edge_connectivity.hpp"

namespace g = ca::graph;
using Edge = std::pair<std::size_t, std::size_t>;

static std::size_t cut_oracle(std::size_t count, const std::vector<Edge>& edges) {
    if (count <= 1u) return 0u;
    std::size_t best = std::numeric_limits<std::size_t>::max();
    const std::size_t assignments = static_cast<std::size_t>(1u) << (count - 1u);
    for (std::size_t mask = 0; mask + 1u < assignments; ++mask) {
        std::size_t crossing = 0;
        for (const Edge& edge : edges) {
            const bool a = edge.first == 0u ||
                ((mask & (static_cast<std::size_t>(1u) << (edge.first - 1u))) != 0u);
            const bool b = edge.second == 0u ||
                ((mask & (static_cast<std::size_t>(1u) << (edge.second - 1u))) != 0u);
            if (a != b) ++crossing;
        }
        best = std::min(best, crossing);
    }
    return best;
}

extern "C" int LLVMFuzzerTestOneInput(const std::uint8_t* data,
                                      std::size_t size) {
    if (size == 0u) return 0;
    const std::size_t count = 1u + data[0] % 8u;
    std::vector<std::string> nodes;
    for (std::size_t i = 0; i < count; ++i) nodes.push_back("f" + std::to_string(i));
    std::vector<Edge> edges;
    std::size_t bit = 0;
    for (std::size_t left = 0; left < count; ++left) {
        for (std::size_t right = left; right < count; ++right) {
            const std::size_t byte = 1u + bit / 8u;
            if (byte < size &&
                (data[byte] & static_cast<std::uint8_t>(1u << (bit % 8u))) != 0u) {
                edges.emplace_back(left, right);
            }
            ++bit;
        }
    }
    const std::size_t expected = cut_oracle(count, edges);
    for (g::Repr repr : {g::Repr::AdjacencyList, g::Repr::AdjacencyMatrix}) {
        for (bool reverse : {false, true}) {
            g::Graph graph(repr);
            if (reverse) {
                for (auto node = nodes.rbegin(); node != nodes.rend(); ++node) graph.add_node(*node);
                for (auto edge = edges.rbegin(); edge != edges.rend(); ++edge) {
                    graph.add_edge(nodes[edge->second], nodes[edge->first], -1.0);
                }
            } else {
                for (const std::string& node : nodes) graph.add_node(node);
                for (const Edge& edge : edges) graph.add_edge(nodes[edge.first], nodes[edge.second], 1.0);
            }
            if (g::edge_connectivity(graph) != expected) std::abort();
        }
    }
    return 0;
}
