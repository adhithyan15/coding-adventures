// Byte-driven differential oracle for articulation_points().
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <set>
#include <string>
#include <utility>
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

extern "C" int LLVMFuzzerTestOneInput(const std::uint8_t* data,
                                      std::size_t size) {
    if (size == 0u) {
        return 0;
    }
    const std::size_t node_count = 1u + data[0] % 8u;
    Nodes nodes;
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
        if (g::articulation_points(graph) != removal_oracle(graph)) {
            std::abort();
        }
    }
    return 0;
}
