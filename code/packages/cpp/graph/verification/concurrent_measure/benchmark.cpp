// Opt-in correctness-checked ConcurrentGraph measurements (not a BUILD gate).
#include <algorithm>
#include <chrono>
#include <cstdint>
#include <iomanip>
#include <iostream>
#include <map>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>
#include "concurrent_graph.hpp"

namespace {
using ca::graph::ConcurrentGraph;
using ca::graph::Graph;
using ca::graph::Repr;
using Pair = std::pair<std::size_t, std::size_t>;
using Model = std::map<Pair, int>;
constexpr std::uint32_t seed = 0x00c0de42U;
constexpr int ops = 100, warmups = 3, samples = 11;
volatile std::uint64_t consumed = 0;
enum class Density { sparse, medium, dense };
enum class Work { write, snapshot, mix90, mix50 };
struct Fixture { std::size_t n; Density density; std::vector<std::string> nodes; std::vector<Pair> edges; };

const char* name(Density x) {
    switch (x) { case Density::sparse: return "sparse"; case Density::medium: return "medium"; case Density::dense: return "dense"; }
    throw std::logic_error("density");
}
const char* name(Work x) {
    switch (x) { case Work::write: return "write"; case Work::snapshot: return "snapshot"; case Work::mix90: return "mix90"; case Work::mix50: return "mix50"; }
    throw std::logic_error("workload");
}
const char* name(Repr x) { return x == Repr::AdjacencyList ? "list" : "matrix"; }
std::uint32_t next(std::uint32_t& s) { s ^= s << 13U; s ^= s >> 17U; s ^= s << 5U; return s; }
std::string node(std::size_t i) {
    const auto digits = std::to_string(i);
    return "v" + std::string(3 - digits.size(), '0') + digits;
}
Fixture fixture(std::size_t n, Density density) {
    Fixture f{n, density, {}, {}};
    for (std::size_t i = 0; i < n; ++i) f.nodes.push_back(node(i));
    for (std::size_t i = 1; i < n; ++i) f.edges.emplace_back(i - 1, i);
    const std::size_t target = density == Density::sparse ? n - 1 :
        density == Density::medium ? 4*n : n*(n-1)/4;
    std::vector<Pair> extra;
    for (std::size_t i = 0; i < n; ++i)
        for (std::size_t j = i + 2; j < n; ++j) extra.emplace_back(i, j);
    std::uint32_t s = seed;
    for (std::size_t i = extra.size(); i > 1; --i) std::swap(extra[i-1], extra[next(s) % i]);
    f.edges.insert(f.edges.end(), extra.begin(), extra.begin() + static_cast<std::ptrdiff_t>(target-(n-1)));
    if (f.edges.size() != target) throw std::logic_error("fixture edge count");
    return f;
}
Model original(const Fixture& f) {
    Model m;
    for (const auto& edge : f.edges) if (!m.emplace(edge, 1).second) throw std::logic_error("duplicate fixture edge");
    return m;
}
std::uint64_t byte(std::uint64_t h, unsigned char b) { return (h ^ b) * 1099511628211ULL; }
std::uint64_t text(std::uint64_t h, const std::string& v) {
    for (unsigned char b : v) h = byte(h, b);
    return byte(h, 0);
}
std::uint64_t digest(const Fixture& f, const Model& m) {
    std::uint64_t h = 14695981039346656037ULL;
    for (const auto& n : f.nodes) h = text(h, n);
    h = byte(h, 255);
    for (const auto& e : m) {
        h = text(h, f.nodes[e.first.first]); h = text(h, f.nodes[e.first.second]);
        h = byte(h, static_cast<unsigned char>(e.second));
    }
    return h;
}
std::uint64_t digest(const Fixture& f, const Graph& g) {
    if (g.nodes() != f.nodes) throw std::runtime_error("node set mismatch");
    std::map<std::pair<std::string, std::string>, int> edges;
    for (const auto& e : g.edges()) {
        if (e.weight != 1.0 && e.weight != 2.0) throw std::runtime_error("unexpected weight");
        auto p = std::minmax(e.left, e.right);
        if (!edges.emplace(std::make_pair(p.first, p.second), static_cast<int>(e.weight)).second)
            throw std::runtime_error("duplicate observed edge");
    }
    std::uint64_t h = 14695981039346656037ULL;
    for (const auto& n : f.nodes) h = text(h, n);
    h = byte(h, 255);
    for (const auto& e : edges) {
        h = text(h, e.first.first); h = text(h, e.first.second);
        h = byte(h, static_cast<unsigned char>(e.second));
    }
    return h;
}
void check(const Fixture& f, const ConcurrentGraph& owner, const Model& m,
           const std::string& context, bool properties) {
    Graph g = owner.snapshot();
    if (g.size() != f.n || g.edges().size() != m.size() || digest(f, g) != digest(f, m))
        throw std::runtime_error(context + ": canonical checksum mismatch");
    const auto& p = f.edges.front();
    const auto& a = f.nodes[p.first]; const auto& b = f.nodes[p.second];
    if (g.edge_weight(a,b) != m.at(p) || owner.edge_weight(a,b) != m.at(p))
        throw std::runtime_error(context + ": target weight mismatch");
    if (properties) for (const auto& e : m) {
        const auto bag = g.edge_properties(f.nodes[e.first.first], f.nodes[e.first.second]);
        const auto& prop = bag.at("weight");
        if (prop.kind() != ca::graph::PropertyValue::Kind::Number || prop.as_number() != e.second)
            throw std::runtime_error(context + ": property mismatch");
    }
}
ConcurrentGraph owner(const Fixture& f, Repr repr) {
    ConcurrentGraph g(repr);
    for (const auto& n : f.nodes) g.add_node(n);
    for (const auto& p : f.edges) g.add_edge(f.nodes[p.first], f.nodes[p.second], 1.0);
    return g;
}
bool is_write(Work w, int i) {
    switch (w) {
        case Work::write: return true;
        case Work::snapshot: return false;
        case Work::mix90: return i % 10 == 9;
        case Work::mix50: return i % 2 == 1;
    }
    throw std::logic_error("workload");
}
void operations(const Fixture& f, ConcurrentGraph& g, Work w) {
    const auto& p = f.edges.front();
    const auto& a = f.nodes[p.first]; const auto& b = f.nodes[p.second];
    int writes = 0;
    for (int i = 0; i < ops; ++i) {
        if (is_write(w,i)) g.add_edge(a,b, (writes++ % 2) == 0 ? 1.0 : 2.0);
        else if (w == Work::snapshot) {
            Graph detached = g.snapshot();
            consumed += detached.size() + static_cast<std::uint64_t>(detached.edge_weight(a,b));
        } else consumed += static_cast<std::uint64_t>(g.has_edge(a,b));
    }
}
Model expected(const Fixture& f, Work w) {
    auto m = original(f);
    int writes = 0;
    for (int i = 0; i < ops; ++i)
        if (is_write(w,i)) m.at(f.edges.front()) = (writes++ % 2) == 0 ? 1 : 2;
    return m;
}
std::string case_id(const Fixture& f, Repr r, Work w) {
    return std::to_string(f.n) + ":" + name(f.density) + ":" + name(w) + ":" + name(r);
}
void self_check(const std::vector<Fixture>& all) {
    for (const auto& f : all) {
        const auto m = original(f);
        const std::size_t target = f.density == Density::sparse ? f.n-1 :
            f.density == Density::medium ? 4*f.n : f.n*(f.n-1)/4;
        if (f.nodes.size() != f.n || m.size() != target || f.edges.size() != target)
            throw std::runtime_error("fixture shape mismatch");
        (void)digest(f,m);
    }
    const auto& f = all.front();
    auto m = original(f);
    for (Repr r : {Repr::AdjacencyList, Repr::AdjacencyMatrix}) {
        auto g = owner(f,r);
        check(f,g,m,case_id(f,r,Work::write),true);
        const auto& p = f.edges.front();
        g.add_edge(f.nodes[p.first], f.nodes[p.second], 2.0);
        m.at(p) = 2;
        check(f,g,m,"self-check updated",true);
        m.at(p) = 1;
    }
    std::cerr << "self-check passed: six fixture shapes, small graph in two representations\n";
}
void negative_control(const Fixture& f) {
    auto g = owner(f, Repr::AdjacencyList);
    auto wrong = original(f);
    wrong.at(f.edges.front()) = 2;
    try { check(f,g,wrong,"checksum mutant",false); }
    catch (const std::runtime_error& e) {
        if (std::string(e.what()).find("canonical checksum mismatch") == std::string::npos) throw;
        std::cerr << "negative control passed: checksum mutant rejected\n";
        return;
    }
    throw std::runtime_error("checksum mutant unexpectedly accepted");
}
void header() {
    std::cout << "nodes,density,repr,workload,edges,fixture_seed,fixture_digest,final_digest,"
                 "setup_ns,ops,warmups,samples";
    for (int i = 0; i < samples; ++i) std::cout << ",sample" << i << "_ns_per_op";
    std::cout << ",median_ns_per_op,q1_ns_per_op,q3_ns_per_op,iqr_ns_per_op,"
                 "min_ns_per_op,max_ns_per_op\n";
}
void measure_case(const Fixture& f, Repr r, Work w, ConcurrentGraph& g, std::int64_t setup_ns) {
    const auto initial = original(f), final = expected(f,w);
    const auto context = case_id(f,r,w);
    std::vector<double> raw;
    for (int batch = 0; batch < warmups + samples; ++batch) {
        // Reset from the prior batch is outside the clock.
        check(f,g,initial,context + " initial",batch == 0);
        const auto consumed_before = consumed;
        const auto begin = std::chrono::steady_clock::now();
        operations(f,g,w);
        const auto end = std::chrono::steady_clock::now();
        const std::uint64_t expected_reads = w == Work::snapshot ?
            static_cast<std::uint64_t>(ops) * (f.n + 1) :
            w == Work::mix90 ? 90U : w == Work::mix50 ? 50U : 0U;
        if (consumed - consumed_before != expected_reads)
            throw std::runtime_error(context + ": read/snapshot contribution mismatch");
        check(f,g,final,context + " batch " + std::to_string(batch),false);
        if (final != initial) {
            const auto& p = f.edges.front();
            g.add_edge(f.nodes[p.first], f.nodes[p.second], 1.0);
            check(f,g,initial,context + " reset " + std::to_string(batch),false);
        }
        if (batch >= warmups) {
            const auto ns = std::chrono::duration_cast<std::chrono::nanoseconds>(end-begin).count();
            if (ns <= 0) throw std::runtime_error(context + ": nonpositive duration");
            raw.push_back(static_cast<double>(ns)/ops);
        }
    }
    auto sorted = raw;
    std::sort(sorted.begin(), sorted.end());
    // Tukey hinges: Q1 and Q3 are medians of lower and upper five samples.
    const double q1 = sorted[2], median = sorted[5], q3 = sorted[8];
    std::cout << std::fixed << std::setprecision(2);
    std::cout << f.n << ',' << name(f.density) << ',' << name(r) << ',' << name(w)
              << ',' << f.edges.size() << ',' << seed << ',' << digest(f,initial)
              << ',' << digest(f,final) << ',' << setup_ns << ',' << ops << ',' << warmups << ',' << samples;
    for (double value : raw) std::cout << ',' << value;
    std::cout << ',' << median << ',' << q1 << ',' << q3 << ',' << q3-q1
              << ',' << sorted.front() << ',' << sorted.back() << '\n';
}
std::vector<Fixture> fixtures() {
    std::vector<Fixture> all;
    for (std::size_t n : {64U,192U})
        for (Density d : {Density::sparse,Density::medium,Density::dense})
            all.push_back(fixture(n,d));
    return all;
}
void measure(const std::vector<Fixture>& all, const std::string& requested) {
    bool found = requested.empty();
    header();
    for (const auto& f : all) {
        for (Repr r : {Repr::AdjacencyList,Repr::AdjacencyMatrix}) {
            bool needed = requested.empty();
            for (Work w : {Work::write,Work::snapshot,Work::mix90,Work::mix50})
                if (requested == case_id(f,r,w)) needed = true;
            if (!needed) continue;
            // One transactional fixture construction per representation, outside
            // all operation samples. A write batch ends at weight 2; its
            // state is checked and then reset to 1 outside the clock.
            const auto setup_begin = std::chrono::steady_clock::now();
            auto g = owner(f,r);
            const auto setup_end = std::chrono::steady_clock::now();
            const auto setup_ns = std::chrono::duration_cast<std::chrono::nanoseconds>(
                setup_end-setup_begin).count();
            for (Work w : {Work::write,Work::snapshot,Work::mix90,Work::mix50}) {
                if (!requested.empty() && requested != case_id(f,r,w)) continue;
                found = true;
                measure_case(f,r,w,g,setup_ns);
                std::cout.flush();
            }
        }
    }
    if (!found) throw std::invalid_argument("unknown replay case: " + requested);
}
}  // namespace
int main(int argc, char** argv) {
    try {
        const auto all = fixtures();
        const std::string mode = argc == 1 ? "--measure" : argv[1];
        if (mode == "--self-check" && argc == 2) self_check(all);
        else if (mode == "--negative-control" && argc == 2) negative_control(all.front());
        else if (mode == "--measure" && argc <= 2) measure(all,"");
        else if (mode == "--case" && argc == 3) measure(all,argv[2]);
        else throw std::invalid_argument("usage: benchmark [--self-check | --negative-control | --measure | --case N:density:workload:repr]");
    } catch (const std::exception& e) {
        std::cerr << "benchmark failed: " << e.what() << '\n';
        return 1;
    }
    return 0;
}
