// Opt-in synchronized owner for ca::graph::Graph (C++17).
// A copied handle shares state; a snapshot owns an independent Graph.
#ifndef CA_GRAPH_CONCURRENT_GRAPH_HPP
#define CA_GRAPH_CONCURRENT_GRAPH_HPP

#include <cstddef>
#include <map>
#include <memory>
#include <mutex>
#include <shared_mutex>
#include <string>
#include <utility>
#include <vector>

#include "graph.hpp"
#include "graph_iterators.hpp"

namespace ca {
namespace graph {

namespace detail {
struct ConcurrentGraphTestProbe;
}  // namespace detail

class ConcurrentGraph {
public:
    explicit ConcurrentGraph(Repr repr)
        : state_(std::make_shared<State>(repr)) {}

    // The default copy deliberately shares one owner and one lock.
    ConcurrentGraph(const ConcurrentGraph&) = default;
    ConcurrentGraph& operator=(const ConcurrentGraph&) = default;

    Repr repr() const { return read([](const Graph& g) { return g.repr(); }); }

    Graph snapshot() const { return read([](const Graph& g) { return g; }); }

    void add_node(std::string node) {
        mutate([&](Graph& g) { g.add_node(node); });
    }
    void add_node_with_properties(std::string node, PropertyBag properties) {
        mutate([&](Graph& g) { g.add_node_with_properties(node, properties); });
    }
    void remove_node(std::string node) {
        mutate([&](Graph& g) { g.remove_node(node); });
    }
    bool has_node(std::string node) const {
        return read([&](const Graph& g) { return g.has_node(node); });
    }
    std::vector<std::string> nodes() const {
        return read([](const Graph& g) { return g.nodes(); });
    }

    void add_edge(std::string left, std::string right, double weight) {
        mutate([&](Graph& g) { g.add_edge(left, right, weight); });
    }
    void add_edge_with_properties(std::string left, std::string right,
                                  double weight, PropertyBag properties) {
        mutate([&](Graph& g) {
            g.add_edge_with_properties(left, right, weight, properties);
        });
    }
    void remove_edge(std::string left, std::string right) {
        mutate([&](Graph& g) { g.remove_edge(left, right); });
    }
    bool has_edge(std::string left, std::string right) const {
        return read([&](const Graph& g) { return g.has_edge(left, right); });
    }
    double edge_weight(std::string left, std::string right) const {
        return read([&](const Graph& g) { return g.edge_weight(left, right); });
    }
    std::vector<WeightedEdge> edges() const {
        return read([](const Graph& g) { return g.edges(); });
    }
    std::vector<std::string> neighbors(std::string node) const {
        return read([&](const Graph& g) { return g.neighbors(node); });
    }
    std::map<std::string, double> neighbors_weighted(std::string node) const {
        return read([&](const Graph& g) { return g.neighbors_weighted(node); });
    }
    std::size_t degree(std::string node) const {
        return read([&](const Graph& g) { return g.degree(node); });
    }
    std::size_t size() const {
        return read([](const Graph& g) { return g.size(); });
    }

    PropertyBag graph_properties() const {
        return read([](const Graph& g) { return g.graph_properties(); });
    }
    void set_graph_property(std::string key, PropertyValue value) {
        mutate([&](Graph& g) { g.set_graph_property(key, value); });
    }
    void remove_graph_property(std::string key) {
        mutate([&](Graph& g) { g.remove_graph_property(key); });
    }
    PropertyBag node_properties(std::string node) const {
        return read([&](const Graph& g) { return g.node_properties(node); });
    }
    void set_node_property(std::string node, std::string key,
                           PropertyValue value) {
        mutate([&](Graph& g) { g.set_node_property(node, key, value); });
    }
    void remove_node_property(std::string node, std::string key) {
        mutate([&](Graph& g) { g.remove_node_property(node, key); });
    }
    PropertyBag edge_properties(std::string left, std::string right) const {
        return read([&](const Graph& g) { return g.edge_properties(left, right); });
    }
    void set_edge_property(std::string left, std::string right, std::string key,
                           PropertyValue value) {
        mutate([&](Graph& g) { g.set_edge_property(left, right, key, value); });
    }
    void remove_edge_property(std::string left, std::string right,
                              std::string key) {
        mutate([&](Graph& g) { g.remove_edge_property(left, right, key); });
    }

    GraphTraversalRange bfs_range(std::string start) const {
        return ca::graph::bfs_range(snapshot(), start);
    }
    GraphTraversalRange dfs_range(std::string start) const {
        return ca::graph::dfs_range(snapshot(), start);
    }

private:
    struct State {
        explicit State(Repr repr) : graph(std::make_unique<Graph>(repr)) {}
        mutable std::shared_mutex mutex;
        std::unique_ptr<Graph> graph;
    };
    std::shared_ptr<State> state_;

    template <typename Operation>
    auto read(Operation&& operation) const
        -> decltype(operation(std::declval<const Graph&>())) {
        std::shared_lock<std::shared_mutex> guard(state_->mutex);
        return operation(*state_->graph);
    }

    // Nothing from a public caller runs here: all inputs were copied into
    // by-value parameters before lock acquisition. A failed copy or operation
    // cannot change the committed graph; unique_ptr::swap is noexcept.
    template <typename Operation>
    void mutate(Operation&& operation) {
        std::unique_lock<std::shared_mutex> guard(state_->mutex);
        auto candidate = std::make_unique<Graph>(*state_->graph);
        operation(*candidate);
        state_->graph.swap(candidate);
    }

    friend struct detail::ConcurrentGraphTestProbe;
};

}  // namespace graph
}  // namespace ca

#endif  // CA_GRAPH_CONCURRENT_GRAPH_HPP
