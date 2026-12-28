// Public copied-header consumer for eulerian_trail.hpp.
#include "eulerian_trail.hpp"

#include <optional>
#include <string>
#include <vector>

namespace g = ca::graph;
using Trail = std::optional<std::vector<std::string>>;

static bool consumes(const g::Graph& graph, const Trail& trail) {
    if (!trail.has_value()) return false;
    const auto edges = graph.edges();
    if (edges.empty()) return trail->empty();
    if (trail->size() != edges.size() + 1u) return false;
    std::vector<bool> used(edges.size(), false);
    std::vector<bool> found(edges.size(), false);
    for (std::size_t i = 1; i < trail->size(); ++i) {
        for (std::size_t e = 0; e < edges.size(); ++e) {
            const bool matches =
                (edges[e].left == (*trail)[i - 1u] && edges[e].right == (*trail)[i]) ||
                (edges[e].right == (*trail)[i - 1u] && edges[e].left == (*trail)[i]);
            if (matches && !used[e]) { used[e] = true; found[e] = true; break; }
        }
    }
    for (bool edge_found : found) if (!edge_found) return false;
    return true;
}

int main() {
    g::Graph empty(g::Repr::AdjacencyList);
    empty.add_node("isolate");
    const Trail empty_trail = g::eulerian_trail(empty);
    if (!empty_trail || !empty_trail->empty()) return 1;

    for (g::Repr repr : {g::Repr::AdjacencyList, g::Repr::AdjacencyMatrix}) {
        g::Graph path(repr);
        path.add_edge("A", "B", 1.0); path.add_edge("B", "C", 1.0);
        const Trail first = g::eulerian_trail(path);
        if (!consumes(path, first) || first != g::eulerian_trail(path)) return 2;

        g::Graph loop(repr);
        loop.add_edge("L", "L", 1.0);
        if (g::eulerian_trail(loop) != Trail{std::vector<std::string>{"L", "L"}}) return 3;

        g::Graph cycle(repr);
        cycle.add_edge("A", "B", 1.0); cycle.add_edge("B", "C", 1.0);
        cycle.add_edge("C", "A", 1.0);
        const Trail circuit = g::eulerian_trail(cycle);
        if (!consumes(cycle, circuit) || circuit->front() != circuit->back()) return 4;

        g::Graph disconnected(repr);
        disconnected.add_edge("A", "B", 1.0); disconnected.add_edge("X", "Y", 1.0);
        disconnected.add_node("isolated");
        if (g::eulerian_trail(disconnected)) return 5;
    }
    return 0;
}
