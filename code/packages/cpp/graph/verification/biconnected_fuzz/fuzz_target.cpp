// Byte-driven simple-cycle edge-co-occurrence oracle for BCC blocks.
#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <map>
#include <string>
#include <utility>
#include <vector>

#include "biconnected_components.hpp"

namespace g = ca::graph;
using Edge = std::pair<std::size_t, std::size_t>;
using Components = std::vector<std::vector<std::string>>;

struct Sets {
    explicit Sets(std::size_t n) : parent(n), rank(n, 0u) {
        for (std::size_t i = 0; i < n; ++i) parent[i] = i;
    }
    std::size_t find(std::size_t x) {
        if (parent[x] != x) parent[x] = find(parent[x]);
        return parent[x];
    }
    void unite(std::size_t a, std::size_t b) {
        a = find(a); b = find(b);
        if (a == b) return;
        if (rank[a] < rank[b]) std::swap(a, b);
        parent[b] = a;
        if (rank[a] == rank[b]) ++rank[a];
    }
    std::vector<std::size_t> parent;
    std::vector<unsigned> rank;
};

static bool cycle_mask(const std::vector<Edge>& edges, std::size_t count,
                       std::size_t mask) {
    std::vector<std::size_t> degree(count, 0u);
    std::vector<std::vector<std::size_t>> adjacency(count);
    std::size_t selected = 0, start = count;
    for (std::size_t id = 0; id < edges.size(); ++id) {
        if ((mask & (static_cast<std::size_t>(1u) << id)) == 0u) continue;
        ++selected;
        const auto [a, b] = edges[id];
        ++degree[a]; ++degree[b];
        adjacency[a].push_back(b); adjacency[b].push_back(a);
        start = a;
    }
    if (selected < 3u) return false;
    for (std::size_t d : degree) if (d != 0u && d != 2u) return false;
    std::vector<bool> seen(count, false);
    std::vector<std::size_t> pending{start};
    seen[start] = true;
    while (!pending.empty()) {
        const std::size_t node = pending.back(); pending.pop_back();
        for (std::size_t next : adjacency[node]) {
            if (!seen[next]) { seen[next] = true; pending.push_back(next); }
        }
    }
    for (std::size_t i = 0; i < count; ++i) if (degree[i] && !seen[i]) return false;
    return true;
}

static Components oracle(const std::vector<std::string>& nodes,
                         const std::vector<Edge>& edges) {
    Sets sets(edges.size());
    const std::size_t limit = static_cast<std::size_t>(1u) << edges.size();
    for (std::size_t mask = 1u; mask < limit; ++mask) {
        if (!cycle_mask(edges, nodes.size(), mask)) continue;
        std::size_t first = edges.size();
        for (std::size_t id = 0; id < edges.size(); ++id) {
            if ((mask & (static_cast<std::size_t>(1u) << id)) != 0u) {
                if (first == edges.size()) first = id;
                else sets.unite(first, id);
            }
        }
    }
    std::map<std::size_t, std::vector<std::size_t>> groups;
    std::vector<bool> has_edge(nodes.size(), false);
    for (std::size_t id = 0; id < edges.size(); ++id) {
        groups[sets.find(id)].push_back(id);
        has_edge[edges[id].first] = has_edge[edges[id].second] = true;
    }
    Components output;
    for (const auto& group : groups) {
        std::vector<std::size_t> members;
        for (std::size_t id : group.second) {
            members.push_back(edges[id].first); members.push_back(edges[id].second);
        }
        std::sort(members.begin(), members.end());
        members.erase(std::unique(members.begin(), members.end()), members.end());
        std::vector<std::string> block;
        for (std::size_t node : members) block.push_back(nodes[node]);
        output.push_back(block);
    }
    for (std::size_t node = 0; node < nodes.size(); ++node) {
        if (!has_edge[node]) output.push_back({nodes[node]});
    }
    std::sort(output.begin(), output.end());
    return output;
}

extern "C" int LLVMFuzzerTestOneInput(const std::uint8_t* data,
                                      std::size_t size) {
    if (size == 0u) return 0;
    const std::size_t count = 1u + data[0] % 5u;
    std::vector<std::string> nodes;
    for (std::size_t i = 0; i < count; ++i) nodes.push_back("f" + std::to_string(i));
    std::vector<Edge> edges;
    std::size_t bit = 0;
    for (std::size_t left = 0; left < count; ++left) {
        for (std::size_t right = left; right < count; ++right) {
            const std::size_t byte = 1u + bit / 8u;
            if (left != right && byte < size &&
                (data[byte] & static_cast<std::uint8_t>(1u << (bit % 8u))) != 0u) {
                edges.emplace_back(left, right);
            }
            ++bit;
        }
    }
    const Components expected = oracle(nodes, edges);
    for (g::Repr repr : {g::Repr::AdjacencyList, g::Repr::AdjacencyMatrix}) {
        g::Graph graph(repr);
        for (const std::string& node : nodes) graph.add_node(node);
        for (const Edge& edge : edges) graph.add_edge(nodes[edge.first], nodes[edge.second], 1.0);
        if (g::biconnected_components(graph) != expected) std::abort();
    }
    return 0;
}
