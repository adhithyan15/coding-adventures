// Byte-driven pairwise edge-deletion oracle for component partitions.
#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <map>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "two_edge_connected_components.hpp"

namespace g = ca::graph;
using Endpoint = std::pair<std::size_t, std::size_t>;
using Components = std::vector<std::vector<std::string>>;

static std::vector<std::size_t> labels_after_deletion(
    std::size_t node_count, const std::vector<Endpoint>& edges,
    std::size_t removed) {
    std::vector<std::vector<std::size_t>> adjacency(node_count);
    for (std::size_t id = 0; id < edges.size(); ++id) {
        if (id == removed) continue;
        adjacency[edges[id].first].push_back(edges[id].second);
        adjacency[edges[id].second].push_back(edges[id].first);
    }
    std::vector<std::size_t> labels(node_count, node_count);
    std::size_t component = 0;
    for (std::size_t seed = 0; seed < node_count; ++seed) {
        if (labels[seed] != node_count) continue;
        std::vector<std::size_t> pending{seed};
        labels[seed] = component;
        while (!pending.empty()) {
            const std::size_t node = pending.back();
            pending.pop_back();
            for (std::size_t neighbor : adjacency[node]) {
                if (labels[neighbor] == node_count) {
                    labels[neighbor] = component;
                    pending.push_back(neighbor);
                }
            }
        }
        ++component;
    }
    return labels;
}

static std::vector<std::vector<bool>> pairwise_oracle(
    std::size_t node_count, const std::vector<Endpoint>& edges) {
    std::vector<std::vector<bool>> relation(
        node_count, std::vector<bool>(node_count, true));
    for (std::size_t removed = 0; removed <= edges.size(); ++removed) {
        const std::vector<std::size_t> labels =
            labels_after_deletion(node_count, edges, removed);
        for (std::size_t left = 0; left < node_count; ++left) {
            for (std::size_t right = 0; right < node_count; ++right) {
                relation[left][right] = relation[left][right] &&
                                       labels[left] == labels[right];
            }
        }
    }
    return relation;
}

extern "C" int LLVMFuzzerTestOneInput(const std::uint8_t* data,
                                      std::size_t size) {
    if (size == 0u) return 0;
    const std::size_t node_count = 1u + data[0] % 8u;
    std::vector<std::string> nodes;
    for (std::size_t i = 0; i < node_count; ++i) {
        nodes.push_back("f" + std::to_string(i));
    }
    std::vector<Endpoint> edges;
    std::size_t bit = 0;
    for (std::size_t left = 0; left < node_count; ++left) {
        for (std::size_t right = left; right < node_count; ++right) {
            const std::size_t byte_index = 1u + bit / 8u;
            if (byte_index < size &&
                (data[byte_index] & static_cast<std::uint8_t>(1u << (bit % 8u))) != 0u) {
                edges.emplace_back(left, right);
            }
            ++bit;
        }
    }
    const auto expected = pairwise_oracle(node_count, edges);
    for (g::Repr repr : {g::Repr::AdjacencyList, g::Repr::AdjacencyMatrix}) {
        g::Graph graph(repr);
        for (const std::string& node : nodes) graph.add_node(node);
        for (const Endpoint& edge : edges) {
            graph.add_edge(nodes[edge.first], nodes[edge.second], 1.0);
        }
        const Components actual = g::two_edge_connected_components(graph);
        std::vector<std::size_t> label(node_count, node_count);
        std::vector<bool> seen(node_count, false);
        for (std::size_t component = 0; component < actual.size(); ++component) {
            if (!std::is_sorted(actual[component].begin(), actual[component].end())) std::abort();
            for (const std::string& node : actual[component]) {
                const auto found = std::find(nodes.begin(), nodes.end(), node);
                if (found == nodes.end()) std::abort();
                const std::size_t index = static_cast<std::size_t>(found - nodes.begin());
                if (seen[index]) std::abort();
                seen[index] = true;
                label[index] = component;
            }
        }
        for (std::size_t left = 0; left < node_count; ++left) {
            if (!seen[left]) std::abort();
            for (std::size_t right = 0; right < node_count; ++right) {
                if ((label[left] == label[right]) != expected[left][right]) std::abort();
            }
        }
    }
    return 0;
}
