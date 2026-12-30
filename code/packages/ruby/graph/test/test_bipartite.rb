# frozen_string_literal: true

require_relative "test_helper"

module CodingAdventures
  module Graph
    class TestBipartite < Minitest::Test
      # Deliberately unrelated to the production traversal: try every coloring
      # assignment against the model's own undirected edge list.
      def assignment_oracle(labels, edges)
        index = labels.each_with_index.to_h
        (0...(1 << labels.length)).any? do |mask|
          edges.all? do |left, right|
            ((mask >> index.fetch(left)) & 1) != ((mask >> index.fetch(right)) & 1)
          end
        end
      end

      def assert_matches_model(graph, labels, edges, context:, observed: CodingAdventures::Graph.is_bipartite(graph))
        assert_equal assignment_oracle(labels, edges), observed, context
      end

      def each_repr
        GraphRepr::ALL.each { |repr| yield repr }
      end

      def test_empty_isolates_disconnected_zero_weight_and_odd_cycle
        each_repr do |repr|
          graph = Graph.new(repr: repr)
          assert CodingAdventures::Graph.is_bipartite(graph)
          graph.add_node("isolate")
          graph.add_edge("a", "b", 0)
          graph.add_edge("b", "c", 2)
          assert CodingAdventures::Graph.is_bipartite(graph)
          assert_equal 0, graph.edge_weight("a", "b")
          graph.add_edge("c", "a", 1)
          refute CodingAdventures::Graph.is_bipartite(graph)
          graph.remove_edge("c", "a")
          assert CodingAdventures::Graph.is_bipartite(graph)
          graph.add_edge("isolate", "isolate", 0)
          refute CodingAdventures::Graph.is_bipartite(graph)
        end
      end

      def test_finite_all_edge_sets_with_self_loops
        each_repr do |repr|
          (0..4).each do |count|
            labels = (0...count).to_a
            possible = labels.product(labels).select { |left, right| left <= right }
            (0...(1 << possible.length)).each do |mask|
              graph = Graph.new(repr: repr)
              labels.each { |label| graph.add_node(label) }
              edges = possible.each_with_index.filter_map do |pair, index|
                next unless (mask & (1 << index)).positive?

                graph.add_edge(*pair, index.even? ? 0 : 1)
                pair
              end
              assert_matches_model(graph, labels, edges, context: "repr=#{repr} n=#{count} mask=#{mask}")
            end
          end
        end
      end

      class EqualInspectLabel
        attr_reader :id

        def initialize(id)
          @id = id
        end

        def hash
          @id.hash
        end

        def eql?(other)
          other.is_a?(EqualInspectLabel) && @id.eql?(other.id)
        end

        def inspect
          "<same-display>"
        end
      end

      def test_hash_identity_not_inspect_order
        each_repr do |repr|
          first, second, third = (1..3).map { |id| EqualInspectLabel.new(id) }
          graph = Graph.new(repr: repr)
          graph.add_edge(first, second, 0)
          graph.add_edge(second, third, 0)
          assert_equal 3, graph.size
          assert CodingAdventures::Graph.is_bipartite(graph)
          graph.add_edge(third, first, 0)
          refute CodingAdventures::Graph.is_bipartite(graph)
          assert_equal 3, graph.size
        end
      end

      def test_seeded_replay_and_fabricated_wrong_result
        seed = 0xB1A7
        each_repr do |repr|
          random = Random.new(seed)
          64.times do |history|
            graph = Graph.new(repr: repr)
            labels = []
            edges = []
            32.times do |step|
              left = random.rand(5)
              right = random.rand(5)
              pair = [left, right].minmax
              case random.rand(4)
              when 0
                graph.add_node(left)
                labels |= [left]
              when 1
                graph.add_edge(left, right, step.even? ? 0 : 1)
                labels |= [left, right]
                edges |= [pair]
              when 2
                if labels.include?(left)
                  graph.remove_node(left)
                  labels.delete(left)
                  edges.reject! { |a, b| a == left || b == left }
                end
              when 3
                if edges.include?(pair)
                  graph.remove_edge(left, right)
                  edges.delete(pair)
                end
              end
              before = [graph.nodes, graph.edges]
              assert_matches_model(graph, labels, edges,
                                   context: "seed=#{seed} repr=#{repr} history=#{history} step=#{step}")
              assert_equal before, [graph.nodes, graph.edges], "query mutated graph"
            end
          end
        end

        triangle = Graph.new
        triangle.add_edge(0, 1)
        triangle.add_edge(1, 2)
        triangle.add_edge(2, 0)
        assert_raises(Minitest::Assertion) do
          assert_matches_model(triangle, [0, 1, 2], [[0, 1], [1, 2], [0, 2]],
                               context: "fabricated always-true result", observed: true)
        end
      end

      def test_deep_path_and_odd_cycle_without_recursion
        graph = Graph.new(repr: GraphRepr::ADJACENCY_LIST)
        8_000.times { |node| graph.add_edge(node, node + 1, 0) }
        assert CodingAdventures::Graph.is_bipartite(graph)
        graph.add_edge(0, 7_998, 0)
        refute CodingAdventures::Graph.is_bipartite(graph)
      end
    end
  end
end
