// Independent vertex-removal/BFS oracle for global vertex connectivity.
#include "iso_test.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <limits>
#include <queue>
#include <string>
#include <utility>
#include <vector>

#include "vertex_connectivity.hpp"

namespace g = ca::graph;
using Edge = std::pair<std::size_t, std::size_t>;

static bool reaches(std::size_t count, const std::vector<Edge>& edges,
                    std::size_t source, std::size_t sink, std::size_t removed) {
    if (((removed >> source) & 1u) || ((removed >> sink) & 1u)) return false;
    std::vector<bool> seen(count, false);
    std::queue<std::size_t> pending;
    pending.push(source);
    seen[source] = true;
    while (!pending.empty()) {
        const std::size_t from = pending.front();
        pending.pop();
        if (from == sink) return true;
        for (const Edge& edge : edges) {
            if (edge.first == edge.second) continue;
            std::size_t to = count;
            if (edge.first == from) to = edge.second;
            else if (edge.second == from) to = edge.first;
            if (to != count && ((removed >> to) & 1u) == 0u && !seen[to]) {
                seen[to] = true;
                pending.push(to);
            }
        }
    }
    return false;
}

static std::size_t oracle(std::size_t count, const std::vector<Edge>& edges) {
    if (count <= 1u) return 0u;
    std::vector<std::vector<bool>> adjacent(count, std::vector<bool>(count, false));
    for (const Edge& edge : edges) {
        if (edge.first != edge.second) adjacent[edge.first][edge.second] = adjacent[edge.second][edge.first] = true;
    }
    std::vector<bool> seen(count, false);
    std::queue<std::size_t> pending;
    pending.push(0u);
    seen[0] = true;
    while (!pending.empty()) {
        const std::size_t from = pending.front();
        pending.pop();
        for (std::size_t to = 0; to < count; ++to) {
            if (adjacent[from][to] && !seen[to]) { seen[to] = true; pending.push(to); }
        }
    }
    if (std::find(seen.begin(), seen.end(), false) != seen.end()) return 0u;

    std::size_t best = count - 1u;
    bool any_nonadjacent = false;
    for (std::size_t left = 0; left < count; ++left) {
        for (std::size_t right = left + 1u; right < count; ++right) {
            if (adjacent[left][right]) continue;
            any_nonadjacent = true;
            for (std::size_t removed = 0; removed < (static_cast<std::size_t>(1u) << count); ++removed) {
                if (((removed >> left) & 1u) || ((removed >> right) & 1u)) continue;
                std::size_t size = 0u;
                for (std::size_t node = 0; node < count; ++node) size += (removed >> node) & 1u;
                if (size < best && !reaches(count, edges, left, right, removed)) best = size;
            }
        }
    }
    return any_nonadjacent ? best : count - 1u;
}

static g::Graph build(g::Repr repr, const std::vector<std::string>& nodes,
                      const std::vector<Edge>& edges, bool reverse) {
    g::Graph graph(repr);
    if (reverse) {
        for (auto node = nodes.rbegin(); node != nodes.rend(); ++node) graph.add_node(*node);
        for (auto edge = edges.rbegin(); edge != edges.rend(); ++edge) graph.add_edge(nodes[edge->second], nodes[edge->first], -9.0);
    } else {
        for (const std::string& node : nodes) graph.add_node(node);
        for (const Edge& edge : edges) {
            const double weight = (edge.first + edge.second) % 2u ? std::numeric_limits<double>::infinity() : 0.0;
            graph.add_edge(nodes[edge.first], nodes[edge.second], weight);
        }
    }
    return graph;
}

static void check(std::size_t count, const std::vector<Edge>& edges) {
    std::vector<std::string> nodes;
    for (std::size_t i = 0; i < count; ++i) nodes.push_back("v" + std::to_string(i));
    const std::size_t expected = oracle(count, edges);
    for (g::Repr repr : {g::Repr::AdjacencyList, g::Repr::AdjacencyMatrix}) {
        const g::Graph forward = build(repr, nodes, edges, false);
        const g::Graph reverse = build(repr, nodes, edges, true);
        ISO_CHECK(g::vertex_connectivity(forward) == expected);
        ISO_CHECK(g::vertex_connectivity(reverse) == expected);
        ISO_CHECK(g::vertex_connectivity(forward) == g::vertex_connectivity(reverse));
    }
}

static void exhaustive() {
    for (std::size_t count = 1; count <= 5; ++count) {
        const std::size_t slots = count * (count + 1u) / 2u;
        for (std::size_t mask = 0; mask < (static_cast<std::size_t>(1u) << slots); ++mask) {
            std::vector<Edge> edges;
            std::size_t bit = 0u;
            for (std::size_t left = 0; left < count; ++left) {
                for (std::size_t right = left; right < count; ++right, ++bit) {
                    if ((mask >> bit) & 1u) edges.emplace_back(left, right);
                }
            }
            check(count, edges);
        }
    }
}

static std::uint32_t next(std::uint32_t& state) { state = state * 1664525u + 1013904223u; return state; }

static void seeded() {
    std::uint32_t state = 0xA17C0A11u;
    for (std::size_t trial = 0; trial < 512u; ++trial) {
        const std::size_t count = 6u + next(state) % 5u;
        std::vector<Edge> edges;
        for (std::size_t left = 0; left < count; ++left)
            for (std::size_t right = left; right < count; ++right)
                if (next(state) % 4u == 0u) edges.emplace_back(left, right);
        check(count, edges);
    }
}

static void fixtures() {
    check(0u, {}); check(1u, {}); check(1u, {{0u, 0u}});
    check(2u, {{0u, 1u}});  // K2 = 1.
    check(3u, {{0u, 1u}, {1u, 2u}, {0u, 2u}});  // K3 = 2.
    check(4u, {{0u, 1u}, {1u, 2u}, {2u, 3u}});  // path = 1.
    check(4u, {{0u, 1u}, {1u, 2u}, {2u, 3u}, {3u, 0u}});  // cycle = 2.
    check(4u, {{0u, 1u}, {2u, 3u}});  // disconnected = 0.
    check(5u, {{0u, 1u}, {1u, 2u}, {0u, 2u}, {0u, 3u}, {3u, 4u}, {0u, 4u}}); // figure-eight = 2.
    std::vector<Edge> complete;
    for (std::size_t left = 0; left < 6u; ++left)
        for (std::size_t right = left + 1u; right < 6u; ++right) complete.emplace_back(left, right);
    ISO_CHECK(oracle(6u, complete) == 5u);
    check(6u, complete);  // K6 = 5.
}

int main() { fixtures(); exhaustive(); seeded(); return ISO_TEST_RESULT(); }
