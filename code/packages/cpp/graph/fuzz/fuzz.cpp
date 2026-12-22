#include "graph.hpp"
#include <cmath>
#include <cstdint>
#include <fstream>
#include <iostream>
#include <iterator>
#include <limits>
#include <set>
#include <sstream>

namespace g = ca::graph;
struct E { unsigned a,b; int w; };
struct Case { unsigned n=0; std::vector<E> es; };
// Byte 0 maps to 0..5 vertices. Subsequent bytes map in lexicographic
// (a,b), a<b order to optional edges: bit 7 enables, low 7 bits map to -4..4.
// Each pair is consumed once; absent/truncated bytes mean absent edges.
static Case decode(const std::vector<uint8_t>& x) {
  Case c; if(x.empty()) return c; c.n=x[0]%6; size_t k=1;
  for(unsigned a=0;a<c.n;++a) for(unsigned b=a+1;b<c.n;++b) {
    if(k>=x.size()) return c;
    uint8_t v=x[k++];
    if(v&128) c.es.push_back({a,b,static_cast<int>(v%9)-4});
  }
  return c;
}
static std::vector<std::vector<unsigned>> parts(unsigned n,const std::vector<E>& es, uint64_t mask=~uint64_t{0}) {
  std::vector<unsigned> p(n); for(unsigned i=0;i<n;++i)p[i]=i;
  auto root=[&](unsigned x){while(p[x]!=x)x=p[x];return x;};
  for(size_t i=0;i<es.size();++i) if((mask>>i)&1) { auto a=root(es[i].a),b=root(es[i].b); if(a!=b)p[a]=b; }
  std::map<unsigned,std::vector<unsigned>> groups;
  for(unsigned i=0;i<n;++i) groups[root(i)].push_back(i);
  std::vector<std::vector<unsigned>> out; for(auto& kv:groups)out.push_back(kv.second); std::sort(out.begin(),out.end()); return out;
}
static bool acyclic(unsigned n,const std::vector<E>& es,uint64_t mask) {
 std::vector<unsigned> p(n);for(unsigned i=0;i<n;++i)p[i]=i;
 for(size_t i=0;i<es.size();++i) if(mask>>i&1) { auto a=es[i].a,b=es[i].b; if(a==b)return false; while(p[a]!=a)a=p[a]; while(p[b]!=b)b=p[b]; if(a==b)return false; p[a]=b; }
 return true;
}
struct Oracle { std::vector<std::vector<unsigned>> partition; unsigned rank; int cost; };
static Oracle oracle(const Case& c) {
 auto target=parts(c.n,c.es); unsigned rank=c.n-static_cast<unsigned>(target.size()); bool have=false; int best=0;
 for(uint64_t m=0;m<(uint64_t{1}<<c.es.size());++m) { unsigned count=__builtin_popcountll(m); if(count!=rank||!acyclic(c.n,c.es,m)||parts(c.n,c.es,m)!=target)continue; int cost=0;for(size_t i=0;i<c.es.size();++i)if(m>>i&1)cost+=c.es[i].w; if(!have||cost<best){have=true;best=cost;} }
 if(!have)throw std::runtime_error("oracle found no spanning forest");
 return {target,rank,best};
}
static bool rejected(const g::Graph& gr,g::ErrorKind kind) {try{(void)g::minimum_spanning_forest(gr);}catch(const g::Error& e){return e.kind()==kind;}return false;}
struct Candidate { std::vector<E> edges; std::vector<std::vector<unsigned>> components; double total; };
static void check_result(const Case& c,const Oracle& expected,const std::vector<std::string>& names,const Candidate& f) {
 if(f.edges.size()!=expected.rank||f.components.size()!=expected.partition.size())throw std::runtime_error("oracle rank/component count mismatch");
 std::vector<E> got; int sum=0; std::set<std::pair<unsigned,unsigned>> unique;
 for(const auto& e:f.edges){if(e.a>=names.size()||e.b>=names.size())throw std::runtime_error("output endpoint index out of range");auto a=std::find(names.begin(),names.end(),names[e.a]),b=std::find(names.begin(),names.end(),names[e.b]);if(a==names.end()||b==names.end())throw std::runtime_error("unknown output endpoint");unsigned ai=static_cast<unsigned>(a-names.begin()),bi=static_cast<unsigned>(b-names.begin());if(ai>bi)std::swap(ai,bi);if(!unique.insert({ai,bi}).second)throw std::runtime_error("duplicate selected edge");bool valid=false;for(auto x:c.es)if(x.a==ai&&x.b==bi&&x.w==e.w)valid=true;if(!valid||ai==bi)throw std::runtime_error("invalid selected edge");got.push_back({ai,bi,e.w});sum+=e.w;}
 if(!acyclic(c.n,got,~uint64_t{0})||sum!=f.total)throw std::runtime_error("forest acyclicity/edge sum mismatch");
 auto fp=f.components;std::sort(fp.begin(),fp.end());if(fp!=expected.partition||parts(c.n,got)!=expected.partition)throw std::runtime_error("component partition mismatch");
 if(f.total!=expected.cost)throw std::runtime_error("minimum cost mismatch");
}
static void check(const Case& c) {
 auto expected=oracle(c); std::vector<std::string> names; for(unsigned i=0;i<c.n;++i)names.push_back("v"+std::to_string(i));
 bool first=true; g::MinimumSpanningForest baseline;
 for(auto repr:{g::Repr::AdjacencyList,g::Repr::AdjacencyMatrix}) { g::Graph gr(repr);for(auto& n:names)gr.add_node(n);for(auto e:c.es)gr.add_edge(names[e.a],names[e.b],e.w);
  auto f=g::minimum_spanning_forest(gr);Candidate candidate;candidate.total=f.total_weight;candidate.components.resize(f.components.size());
  for(size_t i=0;i<f.components.size();++i)for(const auto& s:f.components[i]){auto it=std::find(names.begin(),names.end(),s);if(it==names.end())throw std::runtime_error("unknown component vertex");candidate.components[i].push_back(static_cast<unsigned>(it-names.begin()));}
  for(const auto& e:f.edges){auto a=std::find(names.begin(),names.end(),e.left),b=std::find(names.begin(),names.end(),e.right);if(a==names.end()||b==names.end())throw std::runtime_error("unknown output endpoint");candidate.edges.push_back({static_cast<unsigned>(a-names.begin()),static_cast<unsigned>(b-names.begin()),static_cast<int>(e.weight)});}
  check_result(c,expected,names,candidate);
  if(first){baseline=f;first=false;}else if(baseline.edges!=f.edges||baseline.components!=f.components||baseline.total_weight!=f.total_weight)throw std::runtime_error("representation parity mismatch");
 }
}
static void boundary() {
 for(auto r:{g::Repr::AdjacencyList,g::Repr::AdjacencyMatrix}) {
  const char* repr=r==g::Repr::AdjacencyList?"list":"matrix";
  for(double x:{std::numeric_limits<double>::quiet_NaN(),std::numeric_limits<double>::infinity(),-std::numeric_limits<double>::infinity()}) {g::Graph q(r);q.add_edge("a","b",x);if(!rejected(q,g::ErrorKind::InvalidWeight))throw std::runtime_error(std::string("nonfinite rejection contract repr=")+repr+" value="+(std::isnan(x)?"NaN":(x>0?"+Inf":"-Inf")));}
  g::Graph q(r);q.add_edge("a","b",std::numeric_limits<double>::max());q.add_edge("b","c",std::numeric_limits<double>::max());if(!rejected(q,g::ErrorKind::WeightOverflow))throw std::runtime_error(std::string("overflow rejection contract repr=")+repr+" value=max+max");
 }
}
static void negative_control(){Case c{3,{{0,1,0},{1,2,0},{0,2,3}}};auto o=oracle(c);Candidate bad{{{0,2,3},{1,2,0}},{{0,1,2}},3.0};std::vector<std::string> names{"v0","v1","v2"};try{check_result(c,o,names,bad);}catch(const std::exception& e){if(std::string(e.what())=="minimum cost mismatch")return;throw std::runtime_error(std::string("bad forest rejected for wrong reason: ")+e.what());}throw std::runtime_error("bad forest control unexpectedly accepted");}
static void run(const std::vector<uint8_t>& x){try{check(decode(x));}catch(const std::exception& e){std::ostringstream out;out<<"input=";for(auto b:x)out<<std::hex<<static_cast<unsigned>(b)<<",";throw std::runtime_error(out.str()+" "+e.what());}}
int main(int argc,char**argv){try{boundary();negative_control();check(Case{2,{{0,0,-1}}});uint64_t cases=0;uint32_t state=0x5eed1234u;unsigned rounds=20000;int first_input=1;if(argc>1&&argv[1][0]>='0'&&argv[1][0]<='9'){rounds=static_cast<unsigned>(std::stoul(argv[1]));first_input=2;}
 for(int i=first_input;i<argc;++i){std::ifstream in(argv[i],std::ios::binary);if(!in)throw std::runtime_error(std::string("cannot open replay input: ")+argv[i]);std::vector<uint8_t>x((std::istreambuf_iterator<char>(in)),{});run(x);++cases;}
 for(unsigned t=0;t<rounds;++t){std::vector<uint8_t>x;state=state*1664525u+1013904223u;unsigned len=state%22;for(unsigned j=0;j<len;++j){state=state*1664525u+1013904223u;x.push_back(static_cast<uint8_t>(state>>24));}run(x);++cases;}
 std::cout<<"OK cases="<<cases<<" rounds="<<rounds<<" seed=0x5eed1234\n";return 0;
 }catch(const std::exception&e){std::cerr<<"FAIL: "<<e.what()<<"\n";return 1;}}
