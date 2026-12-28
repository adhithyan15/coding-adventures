#include "vertex_connectivity.hpp"
#include <cstdlib>
int main() {
    ca::graph::Graph path(ca::graph::Repr::AdjacencyList);
    path.add_edge("a", "b", 1.0); path.add_edge("b", "c", 1.0);
    if (ca::graph::vertex_connectivity(path) != 1u) return EXIT_FAILURE;
    ca::graph::Graph triangle(ca::graph::Repr::AdjacencyMatrix);
    triangle.add_edge("a", "b", 1.0); triangle.add_edge("b", "c", 1.0);
    triangle.add_edge("a", "c", 1.0); triangle.add_edge("a", "a", -100.0);
    if (ca::graph::vertex_connectivity(triangle) != 2u) return EXIT_FAILURE;
    ca::graph::Graph disconnected(ca::graph::Repr::AdjacencyList);
    disconnected.add_edge("left", "right", 1.0); disconnected.add_node("isolated");
    return ca::graph::vertex_connectivity(disconnected) == 0u ? EXIT_SUCCESS : EXIT_FAILURE;
}
