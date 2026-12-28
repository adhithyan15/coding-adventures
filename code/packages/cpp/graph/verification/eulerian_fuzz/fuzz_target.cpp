// Byte-driven Euler trail oracle and edge-consumption validator.
#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <map>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "eulerian_trail.hpp"

namespace g = ca::graph;
using Endpoints = std::pair<std::string, std::string>;
using Trail = std::optional<std::vector<std::string>>;

static bool theorem_oracle(const g::Graph& graph) {
    const std::vector<std::string> nodes = graph.nodes();
    const std::vector<g::WeightedEdge> edges = graph.edges();
    if (edges.empty()) {
        return true;
    }
    std::map<std::string, std::size_t> index;
    for (std::size_t i = 0; i < nodes.size(); ++i) {
        index[nodes[i]] = i;
    }
    std::vector<std::size_t> degree(nodes.size(), 0u);
    std::vector<std::vector<std::size_t>> adjacency(nodes.size());
    for (const g::WeightedEdge& edge : edges) {
        const std::size_t left = index.at(edge.left);
        const std::size_t right = index.at(edge.right);
        ++degree[left];
        ++degree[right];
        adjacency[left].push_back(right);
        adjacency[right].push_back(left);
    }
    std::size_t odd = 0;
    std::size_t start = nodes.size();
    for (std::size_t node = 0; node < nodes.size(); ++node) {
        if ((degree[node] & 1u) != 0u) {
            ++odd;
        }
        if (degree[node] != 0u && start == nodes.size()) {
            start = node;
        }
    }
    if (odd != 0u && odd != 2u) {
        return false;
    }
    std::vector<bool> visited(nodes.size(), false);
    std::vector<std::size_t> pending{start};
    visited[start] = true;
    while (!pending.empty()) {
        const std::size_t node = pending.back();
        pending.pop_back();
        for (std::size_t neighbor : adjacency[node]) {
            if (!visited[neighbor]) {
                visited[neighbor] = true;
                pending.push_back(neighbor);
            }
        }
    }
    for (std::size_t node = 0; node < nodes.size(); ++node) {
        if (degree[node] != 0u && !visited[node]) {
            return false;
        }
    }
    return true;
}

static bool consumes_every_edge(const g::Graph& graph,
                                const std::vector<std::string>& trail) {
    const std::vector<g::WeightedEdge> edges = graph.edges();
    if (edges.empty()) {
        return trail.empty();
    }
    if (trail.size() != edges.size() + 1u) {
        return false;
    }
    std::map<Endpoints, bool> used;
    for (const g::WeightedEdge& edge : edges) {
        used[{std::min(edge.left, edge.right), std::max(edge.left, edge.right)}] =
            false;
    }
    for (std::size_t i = 1; i < trail.size(); ++i) {
        const Endpoints pair{std::min(trail[i - 1u], trail[i]),
                             std::max(trail[i - 1u], trail[i])};
        const auto found = used.find(pair);
        if (found == used.end() || found->second) {
            return false;
        }
        found->second = true;
    }
    for (const auto& edge : used) {
        if (!edge.second) {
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
        const Trail trail = g::eulerian_trail(graph);
        if (trail.has_value() != theorem_oracle(graph)) {
            std::abort();
        }
        if (trail.has_value() && !consumes_every_edge(graph, *trail)) {
            std::abort();
        }
    }
    return 0;
}
