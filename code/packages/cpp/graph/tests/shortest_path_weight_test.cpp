#include "iso_test.h"
#include <algorithm>
#include <cmath>
#include <cstddef>
#include <limits>
#include <string>
#include <utility>
#include <vector>
#include "graph.hpp"
namespace g=ca::graph;
using E=std::pair<std::size_t,std::size_t>;
struct WEdge { std::size_t a,b; double w; };
static void enumerate(const std::vector<std::string>& nodes,const std::vector<WEdge>& edges,
                      std::size_t u,std::size_t dst,std::vector<bool>& used,double cost,double& best) {
    if(u==dst){best=std::min(best,cost);return;}
    for(const auto&e:edges){std::size_t v=nodes.size(); if(e.a==u)v=e.b;else if(e.b==u)v=e.a;
        if(v<nodes.size()&&!used[v]){used[v]=true;enumerate(nodes,edges,v,dst,used,cost+e.w,best);used[v]=false;}}
}
static void valid_case(const std::vector<WEdge>& edges) {
    std::vector<std::string> nodes={"a","b","c","d"};
    for(g::Repr repr:{g::Repr::AdjacencyList,g::Repr::AdjacencyMatrix}){
        g::Graph graph(repr);for(const auto&n:nodes)graph.add_node(n);
        for(const auto&e:edges)graph.add_edge(nodes[e.a],nodes[e.b],e.w);
        for(std::size_t s=0;s<nodes.size();++s)for(std::size_t t=0;t<nodes.size();++t){
            std::vector<bool> used(nodes.size(),false);used[s]=true;double best=std::numeric_limits<double>::infinity();
            enumerate(nodes,edges,s,t,used,0.0,best);auto path=g::shortest_path(graph,nodes[s],nodes[t]);
            if(!std::isfinite(best)){ISO_CHECK(path.empty());continue;}
            ISO_CHECK(!path.empty());ISO_CHECK(path.front()==nodes[s]);ISO_CHECK(path.back()==nodes[t]);
            double cost=0.0;for(std::size_t i=1;i<path.size();++i)cost+=graph.edge_weight(path[i-1],path[i]);
            ISO_CHECK(std::abs(cost-best)<1e-9);
        }
    }
}
static void overflow_cases() {
    const double m=std::numeric_limits<double>::max();
    for(auto repr:{g::Repr::AdjacencyList,g::Repr::AdjacencyMatrix}) {
        g::Graph only_overflow(repr); only_overflow.add_edge("a","b",m); only_overflow.add_edge("b","c",m);
        bool threw=false; try { (void)g::shortest_path_with_overflow(only_overflow,"a","c"); }
        catch(const g::Error& e) { threw=true; ISO_CHECK(e.kind()==g::ErrorKind::WeightOverflow); }
        ISO_CHECK(threw);
        // Legacy API intentionally retains its empty-vector result on overflow.
        ISO_CHECK(g::shortest_path(only_overflow,"a","c").empty());

        g::Graph alternate(repr); alternate.add_edge("a","b",m); alternate.add_edge("b","c",m);
        alternate.add_edge("a","d",3.0); alternate.add_edge("d","c",4.0);
        ISO_CHECK(g::shortest_path_with_overflow(alternate,"a","c")==std::vector<std::string>({"a","d","c"}));

        // Binary64 left-to-right accumulation rounds 2^53 + 1 back to 2^53;
        // the checked API follows the same finite-cost route ordering.
        g::Graph midpoint(repr); midpoint.add_edge("a","b",9007199254740992.0);
        midpoint.add_edge("b","c",1.0); midpoint.add_edge("a","c",9007199254740994.0);
        ISO_CHECK(g::shortest_path_with_overflow(midpoint,"a","c")==std::vector<std::string>({"a","b","c"}));

        g::Graph separated(repr); separated.add_edge("a","b",1.0); separated.add_edge("x","y",m);
        ISO_CHECK(g::shortest_path_with_overflow(separated,"a","x").empty());
        ISO_CHECK(g::shortest_path_with_overflow(separated,"a","missing").empty());
        ISO_CHECK(g::shortest_path_with_overflow(separated,"a","a")==std::vector<std::string>({"a"}));
    }
}
static void invalid_precedence() {
    const double bad[]={-1.0,std::numeric_limits<double>::infinity(),-std::numeric_limits<double>::infinity(),std::numeric_limits<double>::quiet_NaN()};
    for(g::Repr repr:{g::Repr::AdjacencyList,g::Repr::AdjacencyMatrix})for(double w:bad){
        g::Graph graph(repr);graph.add_edge("a","b",1.0);graph.add_edge("x","y",w);
        graph.add_edge("loop","loop",w);
        for(const auto& query:std::vector<std::pair<std::string,std::string>>{{"a","a"},{"a","missing"},{"a","x"}}){
            bool threw=false;try{(void)g::shortest_path(graph,query.first,query.second);}catch(const g::Error&e){threw=true;ISO_CHECK(e.kind()==g::ErrorKind::InvalidWeight);}ISO_CHECK(threw);
            threw=false;try{(void)g::shortest_path_with_overflow(graph,query.first,query.second);}catch(const g::Error&e){threw=true;ISO_CHECK(e.kind()==g::ErrorKind::InvalidWeight);}ISO_CHECK(threw);
        }
    }
}
struct Expected { bool connected=false; bool finite=false; double cost=0.0; };
static void route_oracle(const std::vector<std::string>& nodes,const std::vector<WEdge>& edges,
                         std::size_t u,std::size_t dst,std::vector<bool>& used,
                         double cost,Expected& expected) {
    if(u==dst) { expected.connected=true; if(std::isfinite(cost)&&(!expected.finite||cost<expected.cost)){expected.finite=true;expected.cost=cost;} return; }
    for(const auto& e:edges) { std::size_t v=nodes.size(); if(e.a==u)v=e.b;else if(e.b==u)v=e.a;
        if(v<nodes.size()&&!used[v]) { used[v]=true; route_oracle(nodes,edges,v,dst,used,cost+e.w,expected); used[v]=false; }
    }
}
static void overflow_model() {
    const std::vector<std::string> nodes={"a","b","c"};
    const double weights[]={0.0,1.0,std::numeric_limits<double>::max()};
    std::vector<E> slots; for(std::size_t i=0;i<nodes.size();++i) for(std::size_t j=i;j<nodes.size();++j) slots.emplace_back(i,j);
    // 4^6 = 4,096 loop-inclusive weighted topologies. Each edge slot is absent,
    // zero, one, or DBL_MAX using a deterministic mixed-radix assignment.
    for(std::size_t code=0;code<4096;++code) {
        std::size_t x=code; std::vector<WEdge> edges;
        for(const auto& slot:slots) { const std::size_t digit=x%4; x/=4; if(digit) edges.push_back({slot.first,slot.second,weights[digit-1]}); }
        for(auto repr:{g::Repr::AdjacencyList,g::Repr::AdjacencyMatrix}) {
            g::Graph graph(repr); for(const auto& n:nodes) graph.add_node(n); for(const auto& e:edges) graph.add_edge(nodes[e.a],nodes[e.b],e.w);
            for(std::size_t s=0;s<nodes.size();++s) for(std::size_t t=0;t<nodes.size();++t) {
                Expected expected; std::vector<bool> used(nodes.size(),false); used[s]=true;
                route_oracle(nodes,edges,s,t,used,0.0,expected);
                bool overflow=false; std::vector<std::string> path;
                try { path=g::shortest_path_with_overflow(graph,nodes[s],nodes[t]); }
                catch(const g::Error& e) { overflow=e.kind()==g::ErrorKind::WeightOverflow; if(!overflow) throw; }
                if(!expected.connected) ISO_CHECK(path.empty()&&!overflow);
                else if(!expected.finite) ISO_CHECK(path.empty()&&overflow);
                else {
                    ISO_CHECK(!overflow&&!path.empty());
                    double got=0.0; for(std::size_t i=1;i<path.size();++i) got+=graph.edge_weight(path[i-1],path[i]);
                    ISO_CHECK(got==expected.cost);
                }
            }
        }
    }
}
static void exhaustive() {
    const double ws[]={0.0,1.0,3.0};std::vector<E> slots;
    for(std::size_t i=0;i<4;++i)for(std::size_t j=i+1;j<4;++j)slots.emplace_back(i,j);
    for(std::size_t code=0;code<4096;++code){std::size_t x=code;std::vector<WEdge> edges;
        for(const auto&e:slots){const auto digit=x%4;x/=4;if(digit)edges.push_back({e.first,e.second,ws[digit-1]});}valid_case(edges);}
}
int main(){invalid_precedence();overflow_cases();exhaustive();overflow_model();return ISO_TEST_RESULT();}
