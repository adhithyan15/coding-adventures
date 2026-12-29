// Tests for graph, using the header-only iso_test.h harness (pure ISO).
// Vectors mirror the Rust crate's unit tests, run across BOTH representations.
#include "iso_test.h"

#include <cstdint>
#include <array>
#include <limits>
#include <string>
#include <vector>

#include "graph.hpp"

namespace g = ca::graph;
using Names = std::vector<std::string>;

static g::Graph make_graph(g::Repr repr) {
    g::Graph gr(repr);
    gr.add_edge("London", "Paris", 300.0);
    gr.add_edge("London", "Amsterdam", 520.0);
    gr.add_edge("Paris", "Berlin", 878.0);
    gr.add_edge("Amsterdam", "Berlin", 655.0);
    gr.add_edge("Amsterdam", "Brussels", 180.0);
    return gr;
}
static g::Graph make_triangle(g::Repr repr) {
    g::Graph gr(repr);
    gr.add_edge("A", "B", 1.0);
    gr.add_edge("B", "C", 1.0);
    gr.add_edge("C", "A", 1.0);
    return gr;
}
static g::Graph make_path(g::Repr repr) {
    g::Graph gr(repr);
    gr.add_edge("A", "B", 1.0);
    gr.add_edge("B", "C", 1.0);
    return gr;
}

// A separate edge-set/union-find oracle: it never calls Graph traversal or
// reads Graph::edges(), so a cycle walker error cannot teach the oracle.
static bool oracle_cycle(const std::array<bool, 10>& edges) {
    static const unsigned pairs[10][2] = {
        {0, 0}, {0, 1}, {0, 2}, {0, 3}, {1, 1},
        {1, 2}, {1, 3}, {2, 2}, {2, 3}, {3, 3}};
    unsigned parent[4] = {0, 1, 2, 3};
    for (unsigned i = 0; i < 10; ++i) {
        if (!edges[i]) continue;
        unsigned left = pairs[i][0], right = pairs[i][1];
        while (parent[left] != left) left = parent[left];
        while (parent[right] != right) right = parent[right];
        if (left == right) return true;
        parent[right] = left;
    }
    return false;
}

static bool accepts_cycle(const std::array<bool, 10>& edges, bool observed) {
    return oracle_cycle(edges) == observed;
}

static void test_iterative_cycle() {
    static const char* names[4] = {"A", "B", "C", "D"};
    static const unsigned pairs[10][2] = {
        {0, 0}, {0, 1}, {0, 2}, {0, 3}, {1, 1},
        {1, 2}, {1, 3}, {2, 2}, {2, 3}, {3, 3}};
    const g::Repr reprs[2] = {g::Repr::AdjacencyList, g::Repr::AdjacencyMatrix};
    for (g::Repr repr : reprs) {
        ISO_CHECK(!g::has_cycle(g::Graph(repr)));
        g::Graph isolate(repr);
        isolate.add_node("A");
        ISO_CHECK(!g::has_cycle(isolate));
        for (unsigned order = 0; order < 2; ++order) {
            for (unsigned mask = 0; mask < 1024; ++mask) {
                std::array<bool, 10> edges{};
                g::Graph graph(repr);
                for (unsigned i = 0; i < 4; ++i) {
                    graph.add_node(names[order == 0 ? i : 3 - i]);
                }
                for (unsigned i = 0; i < 10; ++i) {
                    edges[i] = (mask & (1u << i)) != 0;
                    if (edges[i]) graph.add_edge(names[pairs[i][0]],
                                                 names[pairs[i][1]], 0.0);
                }
                ISO_CHECK(accepts_cycle(edges, g::has_cycle(graph)));
            }
        }

        // Replayable mutation histories, including removal and re-addition.
        for (std::uint32_t seed = 1; seed <= 64; ++seed) {
            std::array<bool, 10> edges{};
            g::Graph graph(repr);
            for (const char* name : names) graph.add_node(name);
            std::uint32_t state = seed;
            for (unsigned step = 0; step < 32; ++step) {
                state = state * 1664525u + 1013904223u;
                unsigned i = (state >> 8) % 10u;
                unsigned left = pairs[i][0], right = pairs[i][1];
                if (edges[i]) graph.remove_edge(names[left], names[right]);
                else graph.add_edge(names[left], names[right], 0.0);
                edges[i] = !edges[i];
                ISO_CHECK(accepts_cycle(edges, g::has_cycle(graph)));
            }
        }

        // Replayable byte corpus: seed byte selects a fixed 16-action stream.
        for (unsigned byte = 0; byte < 256; ++byte) {
            std::array<bool, 10> edges{};
            g::Graph graph(repr);
            for (const char* name : names) graph.add_node(name);
            std::uint32_t state = byte;
            for (unsigned step = 0; step < 16; ++step) {
                state = state * 1103515245u + 12345u;
                unsigned i = (state >> 16) % 10u;
                unsigned left = pairs[i][0], right = pairs[i][1];
                if (edges[i]) graph.remove_edge(names[left], names[right]);
                else graph.add_edge(names[left], names[right], 0.0);
                edges[i] = !edges[i];
                ISO_CHECK(accepts_cycle(edges, g::has_cycle(graph)));
            }
        }
    }

    std::array<bool, 10> acyclic{};
    ISO_CHECK(!accepts_cycle(acyclic, true));  // fabricated false positive
    acyclic[1] = acyclic[5] = acyclic[8] = true;
    ISO_CHECK(!accepts_cycle(acyclic, true));  // a tree is still acyclic
    acyclic[2] = true;
    ISO_CHECK(!accepts_cycle(acyclic, false)); // skipped cycle / stale read

    for (g::Repr repr : reprs) {
        g::Graph disconnected(repr);
        disconnected.add_node("isolated");
        disconnected.add_edge("A", "B", 1.0);
        disconnected.add_edge("B", "C", 1.0);
        disconnected.add_edge("A", "C", 1.0);
        ISO_CHECK(g::has_cycle(disconnected));
        disconnected.remove_edge("A", "C");
        ISO_CHECK(!g::has_cycle(disconnected));
        disconnected.add_edge("A", "C", 1.0);
        ISO_CHECK(g::has_cycle(disconnected));
    }

    // Matrix growth is quadratic; exercise stack depth on list only.
    g::Graph deep(g::Repr::AdjacencyList);
    constexpr unsigned depth = 12000;
    for (unsigned i = 0; i < depth; ++i) {
        deep.add_edge(std::to_string(i), std::to_string(i + 1), 1.0);
    }
    ISO_CHECK(!g::has_cycle(deep));
    deep.add_edge("0", std::to_string(depth), 1.0);
    ISO_CHECK(g::has_cycle(deep));
}

struct OracleForest {
    std::size_t component_count;
    std::size_t edge_count;
    double weight;
};

// Independent tiny-graph oracle: enumerate every subset of graph edges. A
// subset is a forest spanning the input components when it preserves every
// input connectivity relation and has V-C edges; among those, keep min cost.
static OracleForest exhaustive_forest_oracle(
    const g::Graph& graph, const std::vector<std::string>& nodes) {
    const std::vector<g::WeightedEdge> edges = graph.edges();
    const std::size_t count = nodes.size();
    std::vector<std::vector<bool>> original(
        count, std::vector<bool>(count, false));
    for (std::size_t i = 0; i < count; ++i) original[i][i] = true;
    for (const auto& edge : edges) {
        if (edge.left == edge.right) continue;
        std::size_t left = 0, right = 0;
        while (nodes[left] != edge.left) ++left;
        while (nodes[right] != edge.right) ++right;
        original[left][right] = original[right][left] = true;
    }
    for (std::size_t via = 0; via < count; ++via) {
        for (std::size_t from = 0; from < count; ++from) {
            for (std::size_t to = 0; to < count; ++to) {
                original[from][to] = original[from][to] ||
                    (original[from][via] && original[via][to]);
            }
        }
    }
    std::size_t components = 0;
    for (std::size_t i = 0; i < count; ++i) {
        bool first = true;
        for (std::size_t earlier = 0; earlier < i; ++earlier) {
            if (original[i][earlier]) first = false;
        }
        if (first) ++components;
    }

    bool found = false;
    double best = 0.0;
    std::size_t best_edges = 0;
    const std::uint64_t subsets = std::uint64_t{1} << edges.size();
    for (std::uint64_t mask = 0; mask < subsets; ++mask) {
        std::size_t selected_count = 0;
        double weight = 0.0;
        std::vector<std::vector<bool>> selected(
            count, std::vector<bool>(count, false));
        for (std::size_t i = 0; i < count; ++i) selected[i][i] = true;
        for (std::size_t i = 0; i < edges.size(); ++i) {
            if ((mask & (std::uint64_t{1} << i)) == 0) continue;
            const auto& edge = edges[i];
            if (edge.left == edge.right) {
                selected_count = count;
                break;
            }
            std::size_t left = 0, right = 0;
            while (nodes[left] != edge.left) ++left;
            while (nodes[right] != edge.right) ++right;
            selected[left][right] = selected[right][left] = true;
            ++selected_count;
            weight += edge.weight;
        }
        if (selected_count != count - components) continue;
        for (std::size_t via = 0; via < count; ++via) {
            for (std::size_t from = 0; from < count; ++from) {
                for (std::size_t to = 0; to < count; ++to) {
                    selected[from][to] = selected[from][to] ||
                        (selected[from][via] && selected[via][to]);
                }
            }
        }
        bool spans = true;
        for (std::size_t from = 0; from < count; ++from) {
            for (std::size_t to = 0; to < count; ++to) {
                if (selected[from][to] != original[from][to]) spans = false;
            }
        }
        if (spans && (!found || weight < best)) {
            found = true;
            best = weight;
            best_edges = selected_count;
        }
    }
    return {components, best_edges, found ? best : 0.0};
}

static void check_forest_against_oracle(const g::Graph& graph,
                                       const std::vector<std::string>& nodes) {
    const g::MinimumSpanningForest forest = g::minimum_spanning_forest(graph);
    const OracleForest oracle = exhaustive_forest_oracle(graph, nodes);
    ISO_CHECK_EQ_UINT(forest.components.size(), oracle.component_count);
    ISO_CHECK_EQ_UINT(forest.edges.size(), oracle.edge_count);
    ISO_CHECK_EQ_DBL(forest.total_weight, oracle.weight, 0.0);
    ISO_CHECK_EQ_UINT(forest.edges.size(), nodes.size() - forest.components.size());
    double sum = 0.0;
    for (std::size_t i = 0; i < forest.edges.size(); ++i) {
        const auto& edge = forest.edges[i];
        ISO_CHECK(edge.left < edge.right);
        ISO_CHECK(edge.left != edge.right);
        sum += edge.weight;
        if (i > 0) {
            const auto& previous = forest.edges[i - 1];
            const int weight_order = g::total_cmp(previous.weight, edge.weight);
            ISO_CHECK(weight_order < 0 ||
                      (weight_order == 0 &&
                       (previous.left < edge.left ||
                        (previous.left == edge.left &&
                         previous.right < edge.right))));
        }
    }
    ISO_CHECK_EQ_DBL(sum, forest.total_weight, 0.0);
}

static void test_minimum_spanning_forest() {
    const std::vector<std::string> nodes{"A", "B", "C", "D"};
    const g::Repr reprs[2] = {g::Repr::AdjacencyList,
                              g::Repr::AdjacencyMatrix};

    // Exhaust all 4^6 labelled four-node graphs with edge states absent,
    // negative, zero, or positive. Each graph is checked against an independent
    // exhaustive edge-subset oracle.
    for (g::Repr repr : reprs) {
        for (std::uint32_t graph_code = 0; graph_code < 4096; ++graph_code) {
            g::Graph graph(repr);
            for (const auto& node : nodes) graph.add_node(node);
            std::uint32_t code = graph_code;
            for (std::size_t left = 0; left < nodes.size(); ++left) {
                for (std::size_t right = left + 1; right < nodes.size(); ++right) {
                    const std::uint32_t state = code % 4;
                    code /= 4;
                    if (state != 0) {
                        const double weights[3] = {-2.0, 0.0, 3.0};
                        graph.add_edge(nodes[left], nodes[right],
                                       weights[state - 1]);
                    }
                }
            }
            check_forest_against_oracle(graph, nodes);
        }
    }

    // Seeded property and mutation checks cover larger graph shapes without
    // relying on implementation internals. Adding an edge cannot increase
    // the optimal forest weight; replacing it with a lighter edge cannot do so
    // either.
    std::uint32_t state = 0x5eed1234u;
    for (std::size_t trial = 0; trial < 80; ++trial) {
        g::Graph graph(reprs[trial % 2]);
        const std::size_t node_count = 3 + (trial % 5);
        std::vector<std::string> trial_nodes;
        for (std::size_t i = 0; i < node_count; ++i) {
            trial_nodes.push_back("N" + std::to_string(i));
            graph.add_node(trial_nodes.back());
        }
        for (std::size_t left = 0; left < node_count; ++left) {
            for (std::size_t right = left + 1; right < node_count; ++right) {
                if (left == 0 && right == 1) continue;  // reserved for mutation
                state = state * 1664525u + 1013904223u;
                if ((state >> 29) != 0) {
                    const double weight = static_cast<double>(
                        static_cast<int>((state >> 8) % 21) - 10);
                    graph.add_edge(trial_nodes[left], trial_nodes[right], weight);
                }
            }
        }
        // Keep the reserved mutation edge inside a connected component. A
        // heavy bridge may increase total forest weight by joining components.
        graph.add_edge(trial_nodes[0], trial_nodes[2], 1.0);
        graph.add_edge(trial_nodes[1], trial_nodes[2], 1.0);
        const auto before = g::minimum_spanning_forest(graph);
        graph.add_edge(trial_nodes[0], trial_nodes[1], 100.0);
        const auto after_heavy = g::minimum_spanning_forest(graph);
        ISO_CHECK(after_heavy.total_weight <= before.total_weight);
        graph.add_edge(trial_nodes[0], trial_nodes[1], -100.0);
        const auto after_light = g::minimum_spanning_forest(graph);
        ISO_CHECK(after_light.total_weight <= after_heavy.total_weight);
        if (node_count <= 4) check_forest_against_oracle(graph, trial_nodes);
    }

    // Empty, isolate-only, disconnected, loops, ties, and negative edges.
    for (g::Repr repr : reprs) {
        g::Graph empty(repr);
        const auto empty_forest = g::minimum_spanning_forest(empty);
        ISO_CHECK(empty_forest.edges.empty());
        ISO_CHECK(empty_forest.components.empty());
        ISO_CHECK_EQ_DBL(empty_forest.total_weight, 0.0, 0.0);

        g::Graph special(repr);
        special.add_node("Zulu");
        special.add_edge("B", "A", -4.0);
        special.add_edge("A", "C", -4.0);
        special.add_edge("B", "C", -4.0);
        special.add_edge("D", "D", -100.0);
        special.add_node("E");
        const auto forest = g::minimum_spanning_forest(special);
        ISO_CHECK_EQ_UINT(forest.components.size(), 4u);
        ISO_CHECK_EQ_UINT(forest.edges.size(), 2u);
        ISO_CHECK((forest.edges[0] == g::WeightedEdge{"A", "B", -4.0}));
        ISO_CHECK((forest.edges[1] == g::WeightedEdge{"A", "C", -4.0}));
        ISO_CHECK_EQ_DBL(forest.total_weight, -8.0, 0.0);
        ISO_CHECK((forest.components[0] == Names{"A", "B", "C"}));
        ISO_CHECK((forest.components[1] == Names{"D"}));
        ISO_CHECK((forest.components[2] == Names{"E"}));
        ISO_CHECK((forest.components[3] == Names{"Zulu"}));

        // A deliberately suboptimal spanning forest is strictly heavier.
        g::Graph negative_control(repr);
        negative_control.add_edge("A", "B", 1.0);
        negative_control.add_edge("B", "C", 2.0);
        negative_control.add_edge("A", "C", 10.0);
        const auto optimum = g::minimum_spanning_forest(negative_control);
        const double wrong_claim = 12.0;
        ISO_CHECK(optimum.total_weight < wrong_claim);
        ISO_CHECK_EQ_DBL(optimum.total_weight, 3.0, 0.0);

        // The old API remains connected-only, including an isolated node.
        negative_control.add_node("D");
        bool disconnected_tree_threw = false;
        try {
            g::minimum_spanning_tree(negative_control);
        } catch (const g::Error& error) {
            disconnected_tree_threw = true;
            ISO_CHECK(error.kind() == g::ErrorKind::NotConnected);
        }
        ISO_CHECK(disconnected_tree_threw);
    }

    // Non-finite source weights and finite-edge accumulation overflow are
    // rejected without changing the graph.
    for (g::Repr repr : reprs) {
        const double invalid_weights[3] = {
            std::numeric_limits<double>::infinity(),
            -std::numeric_limits<double>::infinity(),
            std::numeric_limits<double>::quiet_NaN()};
        for (double weight : invalid_weights) {
            g::Graph invalid(repr);
            invalid.add_edge("A", "B", 1.0);
            invalid.add_edge("C", "D", weight);  // disconnected/nonselected
            bool invalid_threw = false;
            try {
                g::minimum_spanning_forest(invalid);
            } catch (const g::Error& error) {
                invalid_threw = true;
                ISO_CHECK(error.kind() == g::ErrorKind::InvalidWeight);
            }
            ISO_CHECK(invalid_threw);
            ISO_CHECK(invalid.has_edge("A", "B"));
        }

        const double max = std::numeric_limits<double>::max();
        g::Graph overflowing(repr);
        overflowing.add_edge("A", "B", max);
        overflowing.add_edge("B", "C", max);
        bool overflow_threw = false;
        try {
            g::minimum_spanning_forest(overflowing);
        } catch (const g::Error& error) {
            overflow_threw = true;
            ISO_CHECK(error.kind() == g::ErrorKind::WeightOverflow);
        }
        ISO_CHECK(overflow_threw);
    }
}

int main() {
    const g::Repr reprs[2] = {g::Repr::AdjacencyList, g::Repr::AdjacencyMatrix};

    for (g::Repr repr : reprs) {
        // ── construction / nodes ────────────────────────────────────────────
        {
            g::Graph gr(repr);
            ISO_CHECK_EQ_UINT(gr.size(), 0u);
            gr.add_node("A");
            gr.add_node("B");
            ISO_CHECK(gr.has_node("A"));
            ISO_CHECK(gr.has_node("B"));
            gr.remove_node("A");
            ISO_CHECK(!gr.has_node("A"));
            ISO_CHECK_EQ_UINT(gr.size(), 1u);
        }

        // ── edge operations / undirected neighbors ──────────────────────────
        {
            g::Graph gr(repr);
            gr.add_edge("A", "B", 2.5);
            ISO_CHECK(gr.has_edge("A", "B"));
            ISO_CHECK(gr.has_edge("B", "A"));
            ISO_CHECK_EQ_DBL(gr.edge_weight("A", "B"), 2.5, 0.0);
            ISO_CHECK((gr.neighbors("A") == Names{"B"}));
        }

        // ── property bags ───────────────────────────────────────────────────
        {
            g::Graph gr(repr);
            gr.set_graph_property("name", g::PropertyValue::String("city-map"));
            gr.set_graph_property("version", g::PropertyValue::Number(1.0));
            ISO_CHECK(gr.graph_properties().at("name") ==
                      g::PropertyValue::String("city-map"));
            gr.remove_graph_property("version");
            ISO_CHECK(gr.graph_properties().count("version") == 0);

            g::PropertyBag node_props;
            node_props["kind"] = g::PropertyValue::String("input");
            gr.add_node_with_properties("A", node_props);
            g::PropertyBag extra;
            extra["trainable"] = g::PropertyValue::Bool(false);
            gr.add_node_with_properties("A", extra);
            gr.set_node_property("A", "slot", g::PropertyValue::Number(0.0));
            ISO_CHECK(gr.node_properties("A").at("kind") ==
                      g::PropertyValue::String("input"));

            g::PropertyBag edge_props;
            edge_props["role"] = g::PropertyValue::String("distance");
            gr.add_edge_with_properties("A", "B", 2.5, edge_props);
            ISO_CHECK(gr.edge_properties("B", "A").at("weight") ==
                      g::PropertyValue::Number(2.5));

            gr.set_edge_property("B", "A", "weight", g::PropertyValue::Number(7.0));
            ISO_CHECK_EQ_DBL(gr.edge_weight("A", "B"), 7.0, 0.0);
            gr.set_edge_property("A", "B", "trainable", g::PropertyValue::Bool(true));
            gr.remove_edge_property("A", "B", "role");
            g::PropertyBag props = gr.edge_properties("A", "B");
            ISO_CHECK(props.at("trainable") == g::PropertyValue::Bool(true));
            ISO_CHECK(props.at("weight") == g::PropertyValue::Number(7.0));

            gr.remove_edge("A", "B");
            bool threw = false;
            try {
                gr.edge_properties("A", "B");
            } catch (const g::Error&) {
                threw = true;
            }
            ISO_CHECK(threw);
        }

        // ── self-loops and zero-weight edges ────────────────────────────────
        {
            g::Graph gr(repr);
            gr.add_edge("A", "A", 0.0);
            ISO_CHECK(gr.has_edge("A", "A"));
            ISO_CHECK_EQ_DBL(gr.edge_weight("A", "A"), 0.0, 0.0);
            ISO_CHECK((gr.neighbors("A") == Names{"A"}));
        }

        // ── traversals / connectivity / cycles ──────────────────────────────
        {
            ISO_CHECK((g::bfs(make_path(repr), "A") == Names{"A", "B", "C"}));
            ISO_CHECK((g::dfs(make_path(repr), "A") == Names{"A", "B", "C"}));
            ISO_CHECK((g::bfs(make_graph(repr), "London") ==
                       Names{"London", "Amsterdam", "Paris", "Berlin",
                             "Brussels"}));
            ISO_CHECK(g::is_connected(make_graph(repr)));
            ISO_CHECK(g::has_cycle(make_triangle(repr)));
            ISO_CHECK(!g::has_cycle(make_path(repr)));
        }

        // ── connected components ────────────────────────────────────────────
        {
            g::Graph gr(repr);
            gr.add_edge("A", "B", 1.0);
            gr.add_edge("B", "C", 1.0);
            gr.add_edge("D", "E", 1.0);
            gr.add_node("F");
            auto components = g::connected_components(gr);
            ISO_CHECK_EQ_UINT(components.size(), 3u);
            bool has_abc = false, has_de = false, has_f = false;
            for (const auto& c : components) {
                if (c == Names{"A", "B", "C"}) has_abc = true;
                if (c == Names{"D", "E"}) has_de = true;
                if (c == Names{"F"}) has_f = true;
            }
            ISO_CHECK(has_abc && has_de && has_f);
        }

        // ── shortest path / MST ─────────────────────────────────────────────
        {
            auto path = g::shortest_path(make_graph(repr), "London", "Berlin");
            ISO_CHECK((path == Names{"London", "Amsterdam", "Berlin"}));
            auto mst = g::minimum_spanning_tree(make_graph(repr));
            ISO_CHECK_EQ_UINT(mst.size(), 4u);
        }

        // ── disconnected graph has no spanning tree ─────────────────────────
        {
            g::Graph gr(repr);
            gr.add_edge("A", "B", 1.0);
            gr.add_node("C");
            bool threw = false;
            try {
                g::minimum_spanning_tree(gr);
            } catch (const g::Error& e) {
                threw = true;
                ISO_CHECK(e.kind() == g::ErrorKind::NotConnected);
            }
            ISO_CHECK(threw);
        }
    }

    test_minimum_spanning_forest();
    test_iterative_cycle();

    return ISO_TEST_RESULT();
}
