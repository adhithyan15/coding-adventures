namespace CodingAdventures.Graph.Tests

open System
open System.Collections.Generic
open Xunit
open CodingAdventures.Graph

// The oracle checks edge pairs against every Boolean assignment. It has no
// dependency on traversal order, the production color map, or Graph.Neighbors.
module private BipartiteModel =
    let labels = [| "a"; "b"; "c"; "d"; "e"; "f" |]
    let representations = [ GraphRepr.AdjacencyList; GraphRepr.AdjacencyMatrix ]

    let pairs count =
        [ for left in 0 .. count - 1 do
              for right in left .. count - 1 do
                  yield left, right ]

    let colorAssignmentExists count (edges: (int * int) list) =
        seq { 0 .. (1 <<< count) - 1 }
        |> Seq.exists (fun assignment ->
            edges
            |> List.forall (fun (left, right) ->
                ((assignment >>> left) &&& 1) <> ((assignment >>> right) &&& 1)))

    let agrees expected actual context =
        Assert.True((expected = actual), context)

type BipartiteTests() =
    [<Fact>]
    member _.``Finite edge subsets agree with independent color assignments``() =
        // There are 1 + 2 + 8 + 64 + 1024 = 1099 undirected subsets with
        // loops through four nodes. Both storage representations get all of
        // them, including the empty graph and every self-loop.
        for repr in BipartiteModel.representations do
            let mutable checkedCases = 0
            for count in 0 .. 4 do
                let pairs = BipartiteModel.pairs count
                for mask in 0 .. (1 <<< pairs.Length) - 1 do
                    let graph = Graph<string>(repr)
                    for index in 0 .. count - 1 do
                        graph.AddNode(BipartiteModel.labels.[index])

                    let selected =
                        pairs
                        |> List.mapi (fun bit edge -> bit, edge)
                        |> List.choose (fun (bit, (left, right)) ->
                            if (mask &&& (1 <<< bit)) <> 0 then
                                graph.AddEdge(BipartiteModel.labels.[left], BipartiteModel.labels.[right], 0.0)
                                Some(left, right)
                            else
                                None)

                    let expected = BipartiteModel.colorAssignmentExists count selected
                    BipartiteModel.agrees expected (GraphAlgorithms.isBipartite graph)
                        (sprintf "repr=%A n=%d mask=%d" repr count mask)
                    checkedCases <- checkedCases + 1
            Assert.Equal(1099, checkedCases)

    [<Fact>]
    member _.``Seeded add and remove replay agrees with the edge model``() =
        let pairs = BipartiteModel.pairs 6 |> List.toArray
        for repr in BipartiteModel.representations do
            let seed = 0x5eedd00dUL
            let mutable state = seed
            let nextRandom () =
                state <- (1664525UL * state + 1013904223UL) &&& 0xffffffffUL
                state

            let graph = Graph<string>(repr)
            for label in BipartiteModel.labels do
                graph.AddNode(label)
            let live = Array.create pairs.Length false
            let history = ResizeArray<string>()
            for step in 1 .. 500 do
                let id = int (nextRandom () % uint64 pairs.Length)
                let left, right = pairs.[id]
                if live.[id] then
                    graph.RemoveEdge(BipartiteModel.labels.[left], BipartiteModel.labels.[right])
                    live.[id] <- false
                    history.Add(sprintf "-%d" id)
                else
                    graph.AddEdge(BipartiteModel.labels.[left], BipartiteModel.labels.[right], 0.0)
                    live.[id] <- true
                    history.Add(sprintf "+%d" id)

                let selected =
                    pairs
                    |> Array.mapi (fun id edge -> id, edge)
                    |> Array.choose (fun (id, edge) -> if live.[id] then Some edge else None)
                    |> Array.toList
                let expected = BipartiteModel.colorAssignmentExists 6 selected
                BipartiteModel.agrees expected (GraphAlgorithms.isBipartite graph)
                    (sprintf "seed=%d repr=%A step=%d ops=%s" seed repr step (String.Join(",", history)))

    [<Fact>]
    member _.``The same acceptance predicate rejects a fabricated wrong answer``() =
        let graph = Graph<string>()
        let expected = BipartiteModel.colorAssignmentExists 0 []
        let accepts actual = expected = actual
        Assert.True(accepts (GraphAlgorithms.isBipartite graph))
        Assert.False(accepts false)

    [<Fact>]
    member _.``Object labels zero edges and disconnected odd cycles keep their identities``() =
        for repr in BipartiteModel.representations do
            let graph = Graph<obj>(repr)
            let left, middle, right = box false, box 0, box ""
            graph.AddEdge(left, middle, 0.0)
            graph.AddEdge(middle, right, 3.0)
            graph.AddNode(box "isolated")
            Assert.True(GraphAlgorithms.isBipartite graph)
            graph.AddEdge(right, left, 0.0)
            Assert.False(GraphAlgorithms.isBipartite graph)
            graph.RemoveEdge(right, left)
            Assert.True(GraphAlgorithms.isBipartite graph)
            graph.AddEdge(box "x", box "x", 0.0)
            Assert.False(GraphAlgorithms.isBipartite graph)

    [<Fact>]
    member _.``Separate equal string instances share one graph label``() =
        // EqualityComparer<string>.Default, not reference identity, decides
        // whether these two separately allocated labels denote one vertex.
        let first = String([| 'a' |])
        let equal = String([| 'a' |])
        Assert.False(obj.ReferenceEquals(first, equal))
        Assert.True((first = equal))
        for repr in BipartiteModel.representations do
            let graph = Graph<string>(repr)
            graph.AddEdge(first, "b", 0.0)
            graph.AddEdge(equal, "c", 0.0)
            Assert.Equal(3, graph.Size)
            Assert.True(graph.HasNode(equal))
            Assert.True(GraphAlgorithms.isBipartite graph)
            graph.AddEdge("b", "c", 0.0)
            Assert.False(GraphAlgorithms.isBipartite graph)

    [<Fact>]
    member _.``Query leaves graph and metadata observably unchanged``() =
        for repr in BipartiteModel.representations do
            let graph = Graph<string>(repr)
            let properties = Dictionary<string, obj>()
            properties.["kind"] <- box "zero"
            graph.AddEdge("A", "B", 0.0, properties)
            graph.AddEdge("B", "C", 2.0)
            graph.SetGraphProperty("owner", box "test")
            graph.SetNodeProperty("A", "role", box "source")

            let nodesBefore, edgesBefore = graph.Nodes(), graph.Edges()
            let edgeBefore = graph.EdgeProperties("A", "B")
            Assert.True(GraphAlgorithms.isBipartite graph)
            Assert.True((nodesBefore = graph.Nodes()))
            Assert.True((edgesBefore = graph.Edges()))
            Assert.Equal(edgeBefore.["kind"], graph.EdgeProperties("A", "B").["kind"])
            Assert.Equal(edgeBefore.["weight"], graph.EdgeProperties("A", "B").["weight"])
            Assert.Equal(box "test", graph.GraphProperties().["owner"])
            Assert.Equal(box "source", graph.NodeProperties("A").["role"])

    [<Fact>]
    member _.``Deep paths use an iterative traversal``() =
        for repr in BipartiteModel.representations do
            // Matrix construction/neighbor scans are quadratic, so keep its
            // bound far below the 10,001-vertex sparse list case.
            let count = if repr = GraphRepr.AdjacencyList then 10001 else 255
            let graph = Graph<int>(repr)
            for node in 1 .. count - 1 do
                graph.AddEdge(node, node + 1, 0.0)
            Assert.True(GraphAlgorithms.isBipartite graph)
            graph.AddEdge(1, count, 0.0)
            Assert.Equal(count % 2 = 0, GraphAlgorithms.isBipartite graph)
