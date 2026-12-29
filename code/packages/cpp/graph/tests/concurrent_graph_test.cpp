// Bounded actual-thread histories for the opt-in synchronized graph owner.
#include "iso_test.h"

#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstdio>
#include <cstdint>
#include <cstdlib>
#include <future>
#include <map>
#include <mutex>
#include <set>
#include <stdexcept>
#include <string>
#include <thread>
#include <type_traits>
#include <utility>
#include <vector>

#include "concurrent_graph.hpp"

namespace g = ca::graph;
using EdgeKey = std::pair<std::string, std::string>;

namespace ca {
namespace graph {
namespace detail {
// The only transaction fault injection is private to this test executable.
struct ConcurrentGraphTestProbe {
    static void throw_after_candidate_mutation(ConcurrentGraph& owner) {
        owner.mutate([](Graph& candidate) {
            candidate.add_node("never-committed");
            throw std::runtime_error("controlled failure after temp mutation");
        });
    }
};
}  // namespace detail
}  // namespace graph
}  // namespace ca

enum class Kind { AddNode, RemoveNode, AddEdge, RemoveEdge, HasNode, HasEdge };
struct Op {
    Kind kind;
    std::string left;
    std::string right;
};
struct Outcome {
    bool error = false;
    bool value = false;
    bool operator==(const Outcome& other) const {
        return error == other.error && value == other.value;
    }
};
struct Record {
    Op op;
    Outcome observed;
    std::uint64_t invocation = 0;
    std::uint64_t response = 0;
};

static EdgeKey canonical(std::string left, std::string right) {
    if (right < left) std::swap(left, right);
    return {left, right};
}

struct Model {
    std::set<std::string> nodes{"a", "b", "c"};
    std::map<EdgeKey, double> edges{{canonical("a", "b"), 1.0}};

    Outcome apply(const Op& op) {
        const EdgeKey edge = canonical(op.left, op.right);
        switch (op.kind) {
            case Kind::AddNode:
                nodes.insert(op.left);
                return {};
            case Kind::RemoveNode:
                if (nodes.erase(op.left) == 0) return {true, false};
                for (auto it = edges.begin(); it != edges.end();) {
                    if (it->first.first == op.left || it->first.second == op.left) {
                        it = edges.erase(it);
                    } else {
                        ++it;
                    }
                }
                return {};
            case Kind::AddEdge:
                nodes.insert(op.left);
                nodes.insert(op.right);
                edges[edge] = 1.0;
                return {};
            case Kind::RemoveEdge:
                if (edges.erase(edge) == 0) return {true, false};
                return {};
            case Kind::HasNode:
                return {false, nodes.count(op.left) != 0};
            case Kind::HasEdge:
                return {false, edges.count(edge) != 0};
        }
        return {true, false};
    }
};

static Outcome perform(g::ConcurrentGraph& owner, const Op& op) {
    try {
        switch (op.kind) {
            case Kind::AddNode: owner.add_node(op.left); return {};
            case Kind::RemoveNode: owner.remove_node(op.left); return {};
            case Kind::AddEdge: owner.add_edge(op.left, op.right, 1.0); return {};
            case Kind::RemoveEdge: owner.remove_edge(op.left, op.right); return {};
            case Kind::HasNode: return {false, owner.has_node(op.left)};
            case Kind::HasEdge: return {false, owner.has_edge(op.left, op.right)};
        }
    } catch (const g::Error&) {
        return {true, false};
    }
    return {true, false};
}

static bool same_state(const Model& expected, const g::Graph& actual) {
    if (std::vector<std::string>(expected.nodes.begin(), expected.nodes.end()) !=
        actual.nodes()) return false;
    std::map<EdgeKey, double> found;
    for (const g::WeightedEdge& edge : actual.edges()) {
        found[canonical(edge.left, edge.right)] = edge.weight;
    }
    return found == expected.edges;
}

// Enumerate all <= 4! serial orders and enforce real-time precedence.
static bool linearizable(const std::vector<Record>& records,
                         const g::Graph& final_graph) {
    std::vector<std::size_t> order;
    for (std::size_t i = 0; i < records.size(); ++i) order.push_back(i);
    do {
        Model model;
        bool valid = true;
        for (std::size_t earlier = 0; earlier < records.size(); ++earlier) {
            for (std::size_t later = 0; later < records.size(); ++later) {
                if (records[earlier].response < records[later].invocation &&
                    std::find(order.begin(), order.end(), earlier) >
                        std::find(order.begin(), order.end(), later)) {
                    valid = false;
                }
            }
        }
        if (!valid) continue;
        for (std::size_t index : order) {
            if (!(model.apply(records[index].op) == records[index].observed)) {
                valid = false;
                break;
            }
        }
        if (valid && same_state(model, final_graph)) return true;
    } while (std::next_permutation(order.begin(), order.end()));
    return false;
}

static std::uint32_t next_random(std::uint32_t& state) {
    state ^= state << 13;
    state ^= state >> 17;
    state ^= state << 5;
    return state;
}

static std::vector<Op> operations_for_byte(std::uint8_t seed) {
    std::uint32_t state = 0x9e3779b9u ^ static_cast<std::uint32_t>(seed + 1u);
    const std::array<std::string, 4> names{{"a", "b", "c", "d"}};
    std::vector<Op> result;
    for (int i = 0; i < 4; ++i) {
        const Kind kind = static_cast<Kind>(next_random(state) % 6u);
        const std::string left = names[next_random(state) % names.size()];
        const std::string right = names[next_random(state) % names.size()];
        result.push_back({kind, left, right});
    }
    return result;
}

static void check_one_history(g::Repr repr, std::uint8_t seed) {
    g::ConcurrentGraph owner(repr);
    owner.add_edge("a", "b", 1.0);
    owner.add_node("c");
    const std::vector<Op> operations = operations_for_byte(seed);
    std::vector<Record> records;
    for (const Op& op : operations) records.push_back({op, {}, 0, 0});
    std::atomic<std::uint64_t> clock{0};
    std::mutex gate_mutex;
    std::condition_variable gate;
    unsigned ready = 0;
    bool start = false;
    std::array<std::thread, 4> workers;
    for (std::size_t i = 0; i < workers.size(); ++i) {
        workers[i] = std::thread([&, i] {
            {
                std::unique_lock<std::mutex> lock(gate_mutex);
                ++ready;
                gate.notify_all();
                if (!gate.wait_for(lock, std::chrono::seconds(2),
                                   [&] { return start; })) return;
            }
            records[i].invocation = ++clock;
            records[i].observed = perform(owner, records[i].op);
            records[i].response = ++clock;
        });
    }
    bool all_ready = false;
    {
        std::unique_lock<std::mutex> lock(gate_mutex);
        all_ready = gate.wait_for(lock, std::chrono::seconds(2),
                                  [&] { return ready == workers.size(); });
        start = true;
    }
    gate.notify_all();
    for (std::thread& worker : workers) worker.join();
    ISO_CHECK(all_ready);
    for (const Record& record : records) {
        ISO_CHECK(record.invocation != 0 && record.response > record.invocation);
    }
    const bool accepted = linearizable(records, owner.snapshot());
    if (!accepted) {
        std::fprintf(stderr, "replay concurrent history: repr=%d byte=%u\n",
                     static_cast<int>(repr), static_cast<unsigned>(seed));
    }
    ISO_CHECK(accepted);
}

static void check_staggered_history(g::Repr repr) {
    g::ConcurrentGraph owner(repr);
    owner.add_edge("a", "b", 1.0);
    owner.add_node("c");
    std::atomic<std::uint64_t> clock{0};
    std::promise<void> first_done;
    const std::shared_future<void> signal = first_done.get_future().share();
    std::vector<Record> records{{{Kind::AddNode, "x", ""}, {}, 0, 0},
                                {{Kind::HasNode, "x", ""}, {}, 0, 0}};
    std::thread first([&] {
        records[0].invocation = ++clock;
        records[0].observed = perform(owner, records[0].op);
        records[0].response = ++clock;
        first_done.set_value();
    });
    std::thread second([&] {
        if (signal.wait_for(std::chrono::seconds(2)) != std::future_status::ready)
            return;
        records[1].invocation = ++clock;
        records[1].observed = perform(owner, records[1].op);
        records[1].response = ++clock;
    });
    first.join();
    second.join();
    ISO_CHECK(records[0].response < records[1].invocation);
    ISO_CHECK(records[1].observed.value);
    const g::Graph final_graph = owner.snapshot();
    ISO_CHECK(linearizable(records, final_graph));
    records[1].observed.value = false;
    ISO_CHECK(!linearizable(records, final_graph));
}

static std::vector<std::string> collect(const g::GraphTraversalRange& range) {
    std::vector<std::string> result;
    for (const std::string& node : range) result.push_back(node);
    return result;
}

struct ReenteringName {
    g::ConcurrentGraph& owner;
    operator std::string() const {
        (void)owner.size();
        return "reentered";
    }
};

static void check_primitives(g::Repr repr) {
    static_assert(std::is_copy_constructible<g::ConcurrentGraph>::value,
                  "copied handles must share state");
    g::ConcurrentGraph owner(repr);
    g::ConcurrentGraph copy = owner;
    owner.add_edge("a", "b", 1.0);
    copy.add_edge("b", "c", 2.0);
    ISO_CHECK(owner.has_edge("b", "c"));
    ISO_CHECK(owner.nodes() == std::vector<std::string>({"a", "b", "c"}));
    ISO_CHECK(owner.neighbors("b") == std::vector<std::string>({"a", "c"}));
    ISO_CHECK(owner.degree("b") == 2u);
    ISO_CHECK(owner.edge_weight("a", "b") == 1.0);
    ISO_CHECK(owner.repr() == repr);
    g::Graph before = owner.snapshot();
    const g::GraphTraversalRange bfs = owner.bfs_range("a");
    const g::GraphTraversalRange dfs = owner.dfs_range("a");
    owner.remove_node("b");
    ISO_CHECK(before.has_node("b"));
    ISO_CHECK(collect(bfs) == g::bfs(before, "a"));
    ISO_CHECK(collect(dfs) == g::dfs(before, "a"));
    ISO_CHECK(!owner.has_node("b"));
    owner.add_node(ReenteringName{owner});
    ISO_CHECK(owner.has_node("reentered"));

    bool failed = false;
    try {
        owner.remove_edge("a", "b");
    } catch (const g::Error& error) {
        failed = error.kind() == g::ErrorKind::EdgeNotFound;
    }
    ISO_CHECK(failed);
    const std::vector<std::string> unchanged = owner.nodes();
    failed = false;
    try {
        g::detail::ConcurrentGraphTestProbe::throw_after_candidate_mutation(owner);
    } catch (const std::runtime_error&) {
        failed = true;
    }
    ISO_CHECK(failed);
    ISO_CHECK(owner.nodes() == unchanged);
    ISO_CHECK(!copy.has_node("never-committed"));
}

static void check_properties_and_loops(g::Repr repr) {
    g::ConcurrentGraph owner(repr);
    owner.set_graph_property("label", g::PropertyValue::String("graph"));
    owner.add_node_with_properties("n", {{"x", g::PropertyValue::Number(2.0)}});
    owner.set_node_property("n", "flag", g::PropertyValue::Bool(true));
    owner.add_edge_with_properties("n", "n", 0.0,
                                   {{"label", g::PropertyValue::String("loop")}});
    owner.set_edge_property("n", "n", "flag", g::PropertyValue::Bool(true));
    ISO_CHECK(owner.has_edge("n", "n"));
    ISO_CHECK(owner.edge_weight("n", "n") == 0.0);
    ISO_CHECK(owner.graph_properties().count("label") == 1u);
    ISO_CHECK(owner.node_properties("n").count("flag") == 1u);
    ISO_CHECK(owner.edge_properties("n", "n").count("label") == 1u);
    g::Graph detached = owner.snapshot();
    owner.remove_graph_property("label");
    owner.remove_node_property("n", "flag");
    owner.remove_edge_property("n", "n", "flag");
    ISO_CHECK(owner.graph_properties().count("label") == 0u);
    ISO_CHECK(owner.node_properties("n").count("flag") == 0u);
    ISO_CHECK(owner.edge_properties("n", "n").count("flag") == 0u);
    ISO_CHECK(detached.graph_properties().count("label") == 1u);
    ISO_CHECK(detached.node_properties("n").count("flag") == 1u);
    ISO_CHECK(detached.edge_properties("n", "n").count("flag") == 1u);
    owner.remove_edge("n", "n");
    ISO_CHECK(!owner.has_edge("n", "n"));
    ISO_CHECK(detached.has_edge("n", "n"));
}

int main(int argc, char** argv) {
    bool replay_one = false;
    unsigned long replay_byte = 0;
    if (argc == 2) {
        char* end = nullptr;
        replay_byte = std::strtoul(argv[1], &end, 10);
        ISO_CHECK(end != argv[1] && *end == '\0' && replay_byte <= 255ul);
        replay_one = true;
    } else {
        ISO_CHECK(argc == 1);
    }
    const std::array<g::Repr, 2> reprs{{g::Repr::AdjacencyList,
                                         g::Repr::AdjacencyMatrix}};
    for (g::Repr repr : reprs) {
        check_primitives(repr);
        check_properties_and_loops(repr);
        check_staggered_history(repr);
        if (replay_one) {
            check_one_history(repr, static_cast<std::uint8_t>(replay_byte));
        } else {
            for (unsigned seed = 0; seed <= 255u; ++seed) {
                check_one_history(repr, static_cast<std::uint8_t>(seed));
            }
        }
    }
    return ISO_TEST_RESULT();
}
