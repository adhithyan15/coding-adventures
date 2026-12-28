#include "graph.hpp"
#include <cstdlib>
#include <limits>
#include <vector>
int main(){
    for(ca::graph::Repr repr:{ca::graph::Repr::AdjacencyList,ca::graph::Repr::AdjacencyMatrix}){
        ca::graph::Graph graph(repr);graph.add_edge("a","b",1.0);graph.add_edge("x","y",-1.0);
        try{(void)ca::graph::shortest_path(graph,"a","a");return EXIT_FAILURE;}
        catch(const ca::graph::Error&e){if(e.kind()!=ca::graph::ErrorKind::InvalidWeight)return EXIT_FAILURE;}
    }
    ca::graph::Graph valid(ca::graph::Repr::AdjacencyList);valid.add_edge("a","b",2.0);
    return ca::graph::shortest_path(valid,"a","b")==std::vector<std::string>{"a","b"}?EXIT_SUCCESS:EXIT_FAILURE;
}
