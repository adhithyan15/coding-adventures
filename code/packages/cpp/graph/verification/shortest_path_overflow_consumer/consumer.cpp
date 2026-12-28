#include "graph.hpp"
#include <cstdlib>
#include <limits>
#include <vector>
int main() {
    using namespace ca::graph;
    const double m=std::numeric_limits<double>::max();
    for(auto repr:{Repr::AdjacencyList,Repr::AdjacencyMatrix}) {
        Graph overflow(repr);overflow.add_edge("a","b",m);overflow.add_edge("b","c",m);
        try { (void)shortest_path_with_overflow(overflow,"a","c");return EXIT_FAILURE; }
        catch(const Error& e) { if(e.kind()!=ErrorKind::WeightOverflow)return EXIT_FAILURE; }
        if(!shortest_path(overflow,"a","c").empty())return EXIT_FAILURE;
        Graph alternate(repr);alternate.add_edge("a","b",m);alternate.add_edge("b","c",m);alternate.add_edge("a","d",3);alternate.add_edge("d","c",4);
        if(shortest_path_with_overflow(alternate,"a","c")!=std::vector<std::string>({"a","d","c"}))return EXIT_FAILURE;
        if(!shortest_path_with_overflow(alternate,"a","missing").empty())return EXIT_FAILURE;
    }
    return EXIT_SUCCESS;
}
