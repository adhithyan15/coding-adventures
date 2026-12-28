#include "graph.hpp"
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <iostream>
#include <limits>
#include <string>
#include <vector>
using Edge=ca::graph::WeightedEdge;
static void visit(const std::vector<Edge>&es,std::size_t n,std::size_t u,std::size_t dst,std::vector<bool>&seen,double cost,double&best){
 if(u==dst){best=std::min(best,cost);return;}
 for(const auto&e:es){auto v=n;if(e.left==std::to_string(u))v=static_cast<std::size_t>(e.right[0]-'0');else if(e.right==std::to_string(u))v=static_cast<std::size_t>(e.left[0]-'0');
  if(v<n&&!seen[v]){seen[v]=true;visit(es,n,v,dst,seen,cost+e.weight,best);seen[v]=false;}}
}
static bool one(std::uint32_t seed){const std::size_t n=4;std::vector<Edge>es;std::uint32_t x=seed;
 for(std::size_t i=0;i<n;++i)for(std::size_t j=i+1;j<n;++j){x=x*1664525u+1013904223u;if(x%3u)es.push_back({std::to_string(i),std::to_string(j),static_cast<double>((x>>8u)%5u)});}
 for(auto repr:{ca::graph::Repr::AdjacencyList,ca::graph::Repr::AdjacencyMatrix}){ca::graph::Graph g(repr);for(std::size_t i=0;i<n;++i)g.add_node(std::to_string(i));for(const auto&e:es)g.add_edge(e.left,e.right,e.weight);
  for(std::size_t a=0;a<n;++a)for(std::size_t b=0;b<n;++b){std::vector<bool>seen(n,false);seen[a]=true;double best=std::numeric_limits<double>::infinity();visit(es,n,a,b,seen,0,best);auto p=ca::graph::shortest_path(g,std::to_string(a),std::to_string(b));if(!std::isfinite(best)){if(!p.empty())return false;}else{if(p.empty())return false;double cost=0;for(std::size_t k=1;k<p.size();++k)cost+=g.edge_weight(p[k-1],p[k]);if(std::abs(cost-best)>1e-9)return false;}}}
 return true;}
int main(){std::uint32_t seed=0x5A0F7A11u;for(std::size_t i=0;i<20000;++i){seed=seed*1664525u+1013904223u;if(!one(seed)){std::cerr<<"shortest-path mismatch seed 0x5A0F7A11 action "<<i<<"\n";return 1;}}std::cout<<"20,000 shortest-path histories passed; seed 0x5A0F7A11\n";}
