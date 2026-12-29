// graph_iterators.hpp — lazy C++17 breadth-first and depth-first graph ranges.
// ===========================================================================
//
// These ranges copy the complete Graph value when the factory is called
// (including property maps), then keep only traversal frontier state instead
// of materializing the full vector returned by graph.hpp's eager bfs/dfs
// helpers. Capture cost and storage are proportional to the Graph value; the
// adjacency-matrix representation contributes O(V^2) space and copy work for
// the matrix itself, in addition to property data. The traversal result is
// produced lazily. Concurrent mutation during capture is unsupported. Each
// begin() starts a fresh traversal over the captured graph; the source graph
// need not outlive the range.

#ifndef GRAPH_ITERATORS_HPP
#define GRAPH_ITERATORS_HPP

#include <algorithm>
#include <cstddef>
#include <deque>
#include <iterator>
#include <memory>
#include <set>
#include <string>
#include <utility>
#include <vector>

#include "graph.hpp"

namespace ca {
namespace graph {

class GraphTraversalRange;
inline GraphTraversalRange bfs_range(const Graph& graph,
                                     const std::string& start);
inline GraphTraversalRange dfs_range(const Graph& graph,
                                     const std::string& start);

// A range-for-compatible immutable topology snapshot. Copies of a range share
// the snapshot and identity, but each begin() creates independent iterator
// state.
class GraphTraversalRange {
  private:
    enum class Order { BreadthFirst, DepthFirst };
    struct Identity {};

  public:
    class iterator {
      public:
        using iterator_category = std::forward_iterator_tag;
        using value_type = std::string;
        using difference_type = std::ptrdiff_t;
        using pointer = const std::string*;
        using reference = const std::string&;

        iterator() = default;

        reference operator*() const noexcept { return current_; }
        pointer operator->() const noexcept { return &current_; }

        iterator& operator++() {
            advance();
            return *this;
        }

        iterator operator++(int) {
            iterator previous = *this;
            advance();
            return previous;
        }

        bool operator==(const iterator& other) const {
            if (done_ || other.done_) {
                return done_ == other.done_;
            }
            if (identity_ != other.identity_) {
                return false;
            }
            return graph_ == other.graph_ && order_ == other.order_ &&
                   start_ == other.start_ && current_ == other.current_ &&
                   queue_ == other.queue_ && stack_ == other.stack_ &&
                   visited_ == other.visited_;
        }

        bool operator!=(const iterator& other) const {
            return !(*this == other);
        }

      private:
        friend class GraphTraversalRange;

        iterator(std::shared_ptr<const Graph> graph, const std::string& start,
                 Order order,
                 const std::shared_ptr<const Identity>& identity)
            : graph_(std::move(graph)), order_(order), start_(start),
              current_(start), visited_{start}, identity_(identity),
              done_(false) {}

        void advance() {
            if (done_) {
                return;
            }

            if (order_ == Order::BreadthFirst) {
                advance_breadth_first();
            } else {
                advance_depth_first();
            }
        }

        void advance_breadth_first() {
            for (const std::string& neighbor : graph_->neighbors(current_)) {
                if (visited_.insert(neighbor).second) {
                    queue_.push_back(neighbor);
                }
            }
            if (queue_.empty()) {
                done_ = true;
                return;
            }
            current_ = queue_.front();
            queue_.pop_front();
        }

        void advance_depth_first() {
            std::vector<std::string> neighbors = graph_->neighbors(current_);
            std::reverse(neighbors.begin(), neighbors.end());
            for (const std::string& neighbor : neighbors) {
                if (visited_.find(neighbor) == visited_.end()) {
                    stack_.push_back(neighbor);
                }
            }

            while (!stack_.empty()) {
                std::string candidate = std::move(stack_.back());
                stack_.pop_back();
                if (visited_.insert(candidate).second) {
                    current_ = std::move(candidate);
                    return;
                }
            }
            done_ = true;
        }

        std::shared_ptr<const Graph> graph_;
        Order order_ = Order::BreadthFirst;
        std::string start_;
        std::string current_;
        std::deque<std::string> queue_;
        std::vector<std::string> stack_;
        std::set<std::string> visited_;
        std::shared_ptr<const Identity> identity_;
        bool done_ = true;
    };

    iterator begin() const {
        return iterator(graph_, start_, order_, identity_);
    }

    iterator end() const { return iterator{}; }

  private:
    friend GraphTraversalRange bfs_range(const Graph& graph,
                                         const std::string& start);
    friend GraphTraversalRange dfs_range(const Graph& graph,
                                         const std::string& start);

    GraphTraversalRange(const Graph& graph, std::string start, Order order)
        : start_(std::move(start)), order_(order),
          identity_(std::make_shared<const Identity>()) {
        // Keep the eager APIs' missing-start error and capture all topology at
        // factory time so later edits and source lifetime do not affect ranges.
        (void)graph.neighbors(start_);
        graph_ = std::make_shared<const Graph>(graph);
    }

    std::shared_ptr<const Graph> graph_;
    std::string start_;
    Order order_;
    std::shared_ptr<const Identity> identity_;
};

inline GraphTraversalRange bfs_range(const Graph& graph,
                                     const std::string& start) {
    return GraphTraversalRange(graph, start,
                               GraphTraversalRange::Order::BreadthFirst);
}

inline GraphTraversalRange dfs_range(const Graph& graph,
                                     const std::string& start) {
    return GraphTraversalRange(graph, start,
                               GraphTraversalRange::Order::DepthFirst);
}

}  // namespace graph
}  // namespace ca

#endif  // GRAPH_ITERATORS_HPP
