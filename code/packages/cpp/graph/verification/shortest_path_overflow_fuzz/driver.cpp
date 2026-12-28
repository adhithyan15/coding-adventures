#include "graph.hpp"
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <fstream>
#include <iostream>
#include <iterator>
#include <limits>
#include <stdexcept>
#include <string>
#include <vector>

namespace g = ca::graph;
struct E { unsigned a, b; double w; };
struct Case { unsigned n=0; std::vector<E> edges; };

static Case decode(const std::vector<std::uint8_t>& bytes) {
    Case c; if(bytes.empty()) return c; c.n=bytes[0]%5; std::size_t k=1;
    const double weights[]={0.0,1.0,3.0,std::numeric_limits<double>::max()};
    for(unsigned a=0;a<c.n;++a) for(unsigned b=a;b<c.n;++b) {
        if(k>=bytes.size()) return c;
        const auto value=bytes[k++];
        if(value%5) c.edges.push_back({a,b,weights[value%5-1]});
    }
    return c;
}
struct Expected { bool connected=false, finite=false; double best=0.0; };
static void visit(const Case& c,unsigned u,unsigned dst,std::vector<bool>& seen,double cost,Expected& out) {
    if(u==dst) { out.connected=true; if(std::isfinite(cost)&&(!out.finite||cost<out.best)){out.finite=true;out.best=cost;} return; }
    for(const auto& e:c.edges) { unsigned v=c.n; if(e.a==u)v=e.b;else if(e.b==u)v=e.a;
        if(v<c.n&&!seen[v]) { seen[v]=true;visit(c,v,dst,seen,cost+e.w,out);seen[v]=false; }
    }
}
static bool same_route(g::Graph& graph,const Case& c,unsigned s,unsigned t) {
    Expected expected; std::vector<bool> seen(c.n,false); seen[s]=true; visit(c,s,t,seen,0.0,expected);
    const auto start="v"+std::to_string(s), end="v"+std::to_string(t);
    std::vector<std::string> route; bool overflow=false;
    try { route=g::shortest_path_with_overflow(graph,start,end); }
    catch(const g::Error& e) { if(e.kind()!=g::ErrorKind::WeightOverflow)throw; overflow=true; }
    if(!expected.connected) return !overflow&&route.empty();
    if(!expected.finite) return overflow&&route.empty();
    if(overflow||route.empty()||route.front()!=start||route.back()!=end)return false;
    double cost=0.0; for(std::size_t i=1;i<route.size();++i)cost+=graph.edge_weight(route[i-1],route[i]);
    return cost==expected.best;
}
static void check(const Case& c) {
    for(auto repr:{g::Repr::AdjacencyList,g::Repr::AdjacencyMatrix}) {
        g::Graph graph(repr); for(unsigned i=0;i<c.n;++i)graph.add_node("v"+std::to_string(i));
        auto edges=c.edges; if(repr==g::Repr::AdjacencyMatrix)std::reverse(edges.begin(),edges.end());
        for(const auto& e:edges)graph.add_edge("v"+std::to_string(e.a),"v"+std::to_string(e.b),e.w);
        for(unsigned s=0;s<c.n;++s)for(unsigned t=0;t<c.n;++t)if(!same_route(graph,c,s,t))throw std::runtime_error("route oracle mismatch");
    }
}
static void controls() {
    const double m=std::numeric_limits<double>::max();
    for(auto repr:{g::Repr::AdjacencyList,g::Repr::AdjacencyMatrix}) {
        g::Graph overflow(repr);overflow.add_edge("a","b",m);overflow.add_edge("b","c",m);
        bool caught=false;try{(void)g::shortest_path_with_overflow(overflow,"a","c");}catch(const g::Error&e){caught=e.kind()==g::ErrorKind::WeightOverflow;}
        if(!caught)throw std::runtime_error("overflow boundary control failed");
        g::Graph finite(repr);finite.add_edge("a","b",m);finite.add_edge("b","c",m);finite.add_edge("a","d",3);finite.add_edge("d","c",4);
        if(g::shortest_path_with_overflow(finite,"a","c")!=std::vector<std::string>({"a","d","c"}))throw std::runtime_error("finite alternative control failed");
    }
}
static void run_bytes(const std::vector<std::uint8_t>& bytes) {
    try { check(decode(bytes)); } catch(const std::exception& e) { throw std::runtime_error("input replay mismatch: "+std::string(e.what())); }
}
int main(int argc,char**argv) {
    try {
        controls(); std::uint32_t state=0x0F10A11u; unsigned rounds=20000; int first=1;
        if(argc>1&&argv[1][0]>='0'&&argv[1][0]<='9'){rounds=static_cast<unsigned>(std::stoul(argv[1]));first=2;}
        for(int i=first;i<argc;++i){std::ifstream in(argv[i],std::ios::binary);if(!in)throw std::runtime_error("cannot open replay input");std::vector<std::uint8_t> bytes((std::istreambuf_iterator<char>(in)),{});run_bytes(bytes);}
        for(unsigned i=0;i<rounds;++i){state=state*1664525u+1013904223u;const unsigned length=1u+state%11u;std::vector<std::uint8_t> bytes;for(unsigned j=0;j<length;++j){state=state*1664525u+1013904223u;bytes.push_back(static_cast<std::uint8_t>(state>>24u));}run_bytes(bytes);}
        std::cout<<"OK seeded differential histories="<<rounds<<" seed=0x0F10A11\n";return 0;
    } catch(const std::exception& e) { std::cerr<<"FAIL "<<e.what()<<"\n";return 1; }
}
