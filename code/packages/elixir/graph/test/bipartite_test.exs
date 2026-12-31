defmodule CodingAdventures.Graph.BipartiteTest do
  use ExUnit.Case, async: true
  import Bitwise

  alias CodingAdventures.Graph

  @labels ["a", "b", "c", "d"]
  @reprs [:adjacency_list, :adjacency_matrix]

  # Search independent color assignments of the model's edge set.
  defp colorable?(labels, edges) do
    positions = labels |> Enum.with_index() |> Map.new()

    Enum.any?(0..((1 <<< length(labels)) - 1), fn assignment ->
      Enum.all?(edges, fn {left, right} ->
        left_color = band(assignment, 1 <<< Map.fetch!(positions, left))
        right_color = band(assignment, 1 <<< Map.fetch!(positions, right))
        left_color == 0 != (right_color == 0)
      end)
    end)
  end

  defp pairs(labels) do
    labels
    |> Enum.with_index()
    |> Enum.flat_map(fn {left, index} ->
      labels |> Enum.drop(index) |> Enum.map(&{left, &1})
    end)
  end

  defp graph_for(repr, labels, edges) do
    graph =
      Enum.reduce(labels, Graph.new(repr: repr), fn label, graph ->
        {:ok, graph} = Graph.add_node(graph, label)
        graph
      end)

    Enum.reduce(Enum.sort(edges), graph, fn {left, right}, graph ->
      weight = if left == right, do: 0.0, else: 1.0
      {:ok, graph} = Graph.add_edge(graph, left, right, weight)
      graph
    end)
  end

  defp accepts?(expected, actual), do: expected == actual
  defp next_random(value), do: rem(value * 1_664_525 + 1_013_904_223, 2_147_483_647)

  test "all undirected edge subsets through four vertices match finite assignments" do
    for count <- 0..4, repr <- @reprs do
      labels = Enum.take(@labels, count)
      choices = pairs(labels)

      for mask <- 0..((1 <<< length(choices)) - 1) do
        edges =
          choices
          |> Enum.with_index()
          |> Enum.reduce(MapSet.new(), fn {edge, index}, acc ->
            if band(mask, 1 <<< index) == 0, do: acc, else: MapSet.put(acc, edge)
          end)

        graph = graph_for(repr, labels, edges)
        expected = colorable?(labels, edges)
        actual = Graph.is_bipartite?(graph)

        assert accepts?(expected, actual),
               "repr=#{repr} vertices=#{count} edge_mask=#{mask} expected=#{expected} actual=#{actual}"
      end
    end
  end

  test "seeded add-remove replay uses a separate edge model and rejects a wrong answer" do
    labels = @labels
    choices = pairs(labels)
    triangle = MapSet.new([{"a", "b"}, {"a", "c"}, {"b", "c"}])

    for repr <- @reprs do
      expected = colorable?(labels, triangle)
      actual = repr |> graph_for(labels, triangle) |> Graph.is_bipartite?()
      assert accepts?(expected, actual)
      refute accepts?(expected, true)
    end

    for repr <- @reprs, seed <- 1..32 do
      initial = graph_for(repr, labels, MapSet.new())

      Enum.reduce(0..31, {initial, MapSet.new(), seed, []}, fn step,
                                                               {graph, edges, random, history} ->
        random = next_random(random)
        edge = Enum.at(choices, rem(random, length(choices)))
        random = next_random(random)
        action = if rem(random, 2) == 0, do: :add, else: :remove

        {graph, edges} =
          case {action, MapSet.member?(edges, edge)} do
            {:add, _} ->
              {left, right} = edge
              {:ok, updated} = Graph.add_edge(graph, left, right, 0.0)
              {updated, MapSet.put(edges, edge)}

            {:remove, true} ->
              {left, right} = edge
              {:ok, updated} = Graph.remove_edge(graph, left, right)
              {updated, MapSet.delete(edges, edge)}

            {:remove, false} ->
              {graph, edges}
          end

        history = [{action, edge} | history]
        snapshot = {Graph.nodes(graph), Graph.edges(graph), Graph.graph_properties(graph)}
        expected = colorable?(labels, edges)
        actual = Graph.is_bipartite?(graph)

        assert accepts?(expected, actual),
               "repr=#{repr} seed=#{seed} step=#{step} history=#{inspect(Enum.reverse(history))} expected=#{expected} actual=#{actual}"

        assert Graph.is_bipartite?(graph) == actual
        assert {Graph.nodes(graph), Graph.edges(graph), Graph.graph_properties(graph)} == snapshot
        {graph, edges, random, history}
      end)
    end
  end

  test "facade handles components, zero weights, loops, and distinct binary labels" do
    for repr <- @reprs do
      empty = Graph.new(repr: repr)
      assert Graph.is_bipartite?(empty)
      {:ok, graph} = Graph.add_node(empty, "isolated")
      {:ok, graph} = Graph.add_edge(graph, "a", "b", 0.0)
      {:ok, graph} = Graph.add_edge(graph, "b", "c", 0.0)
      assert Graph.is_bipartite?(graph)
      {:ok, odd} = Graph.add_edge(graph, "a", "c", 0.0)
      refute Graph.is_bipartite?(odd)
      assert Graph.is_bipartite?(graph)

      {:ok, loop} = Graph.add_edge(graph, "isolated", "isolated", 0.0)
      refute Graph.is_bipartite?(loop)

      {:ok, distinct} = Graph.add_edge(empty, "é", "e\u0301", 0.0)
      assert Graph.size(distinct) == 2
      assert Graph.is_bipartite?(distinct)

      square =
        graph_for(
          repr,
          ["a", "b", "c", "d"],
          MapSet.new([{"a", "b"}, {"b", "c"}, {"c", "d"}, {"a", "d"}])
        )

      assert Graph.is_bipartite?(square)
    end
  end

  test "an 8192-edge list path remains depth safe and detects an added odd edge" do
    graph =
      Enum.reduce(0..8191, Graph.new(repr: :adjacency_list), fn index, graph ->
        {:ok, updated} =
          Graph.add_edge(graph, Integer.to_string(index), Integer.to_string(index + 1), 0.0)

        updated
      end)

    assert Graph.size(graph) == 8193
    snapshot = {Graph.nodes(graph), Graph.edges(graph), Graph.graph_properties(graph)}
    assert Graph.is_bipartite?(graph)
    assert Graph.is_bipartite?(graph)
    assert {Graph.nodes(graph), Graph.edges(graph), Graph.graph_properties(graph)} == snapshot
    {:ok, odd} = Graph.add_edge(graph, "0", "8192", 0.0)
    refute Graph.is_bipartite?(odd)
    assert Graph.is_bipartite?(graph)
  end
end
