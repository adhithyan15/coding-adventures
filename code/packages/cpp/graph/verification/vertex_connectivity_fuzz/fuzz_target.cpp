#include <algorithm>
#include <cstddef>
#include <queue>
#include <string>
#include <utility>
#include <vector>
#include "vertex_connectivity.hpp"
namespace g = ca::graph;
using Edge = std::pair<std::size_t, std::size_t>;
static bool reaches(std::size_t n, const std::vector<Edge>& edges, std::size_t s, std::size_t t, std::size_t removed) {
    if (((removed >> s) & 1u) || ((removed >> t) & 1u)) return false;
    std::vector<bool> seen(n, false); std::queue<std::size_t> q; seen[s] = true; q.push(s);
    while (!q.empty()) { const auto from=q.front(); q.pop(); if (from==t) return true;
        for (const Edge& e:edges) { if(e.first==e.second) continue; const auto to=e.first==from?e.second:e.second==from?e.first:n;
            if(to!=n && !((removed>>to)&1u) && !seen[to]) { seen[to]=true; q.push(to); } } }
    return false;
}
static std::size_t oracle(std::size_t n, const std::vector<Edge>& edges) {
    if (n <= 1u) return 0u;
    std::vector<std::vector<bool>> adj(n, std::vector<bool>(n, false));
    for (const Edge& edge : edges) {
        if (edge.first != edge.second) adj[edge.first][edge.second] = adj[edge.second][edge.first] = true;
    }
    std::vector<bool> seen(n, false);
    std::queue<std::size_t> q;
    seen[0] = true;
    q.push(0u);
    while (!q.empty()) {
        const std::size_t u = q.front();
        q.pop();
        for (std::size_t v = 0; v < n; ++v) {
            if (adj[u][v] && !seen[v]) { seen[v] = true; q.push(v); }
        }
    }
    if (std::find(seen.begin(), seen.end(), false) != seen.end()) return 0u;
    std::size_t best = n - 1u;
    bool any = false;
    for (std::size_t u = 0; u < n; ++u) {
        for (std::size_t v = u + 1u; v < n; ++v) {
            if (adj[u][v]) continue;
            any = true;
            for (std::size_t rem = 0; rem < (static_cast<std::size_t>(1u) << n); ++rem) {
                if (((rem >> u) & 1u) || ((rem >> v) & 1u)) continue;
                std::size_t size = 0;
                for (std::size_t x = 0; x < n; ++x) size += (rem >> x) & 1u;
                if (size < best && !reaches(n, edges, u, v, rem)) best = size;
            }
        }
    }
    return any ? best : n - 1u;
}
bool vertex_connectivity_fuzz_one(const unsigned char* data,std::size_t size) {
    if (size == 0u) return true;
    const std::size_t n = 2u + data[0] % 7u;
    std::vector<std::string> nodes;
    for (std::size_t i = 0; i < n; ++i) nodes.push_back("f" + std::to_string(i));
    std::vector<Edge> edges;
    std::size_t cursor = 1u;
    for (std::size_t u = 0; u < n; ++u) {
        for (std::size_t v = u; v < n; ++v) {
            if (data[cursor++ % size] % 3u == 0u) edges.emplace_back(u, v);
        }
    }
    const auto expected=oracle(n,edges);
    for(g::Repr repr:{g::Repr::AdjacencyList,g::Repr::AdjacencyMatrix})for(bool reverse:{false,true}){g::Graph graph(repr);
        if(reverse){for(auto it=nodes.rbegin();it!=nodes.rend();++it)graph.add_node(*it);for(auto it=edges.rbegin();it!=edges.rend();++it)graph.add_edge(nodes[it->second],nodes[it->first],-5.0);}
        else{for(const auto& node:nodes)graph.add_node(node);for(const auto& e:edges)graph.add_edge(nodes[e.first],nodes[e.second],2.0);}
        if(g::vertex_connectivity(graph)!=expected)return false;}
    return true;
}
