module Graph = Coding_adventures_graph.Make (Int)

let get = function
  | Ok value -> value
  | Error _ -> Alcotest.fail "unexpected graph error"

(* The oracle enumerates assignments over model edges, without graph paths. *)
let model_is_bipartite edges =
  let count = Array.length edges in
  let answer = ref false in
  for assignment = 0 to (1 lsl count) - 1 do
    let valid = ref true in
    for left = 0 to count - 1 do
      for right = left to count - 1 do
        if
          edges.(left).(right)
          && (assignment lsr left) land 1 = (assignment lsr right) land 1
        then valid := false
      done
    done;
    if !valid then answer := true
  done;
  !answer

let accepts edges actual = Bool.equal actual (model_is_bipartite edges)
let representations = [ Graph.Adjacency_list; Graph.Adjacency_matrix ]

let test_components () =
  List.iter
    (fun representation ->
      let graph = Graph.create ~representation () in
      Alcotest.(check bool) "empty" true (Graph.is_bipartite graph);
      Graph.add_node graph 9;
      Alcotest.(check bool) "isolated" true (Graph.is_bipartite graph);
      Graph.add_edge ~weight:0. graph 0 1 |> get;
      Graph.add_edge graph 1 2 |> get;
      Alcotest.(check bool) "zero-weight path" true (Graph.is_bipartite graph);
      Graph.add_edge graph 2 3 |> get;
      Graph.add_edge graph 3 0 |> get;
      Alcotest.(check bool) "even cycle" true (Graph.is_bipartite graph);
      Graph.add_edge graph 2 0 |> get;
      Alcotest.(check bool) "odd cycle" false (Graph.is_bipartite graph);
      Graph.remove_edge graph 2 0 |> get;
      Graph.add_edge ~weight:0. graph 8 8 |> get;
      Alcotest.(check bool)
        "disconnected self-loop" false (Graph.is_bipartite graph))
    representations

let test_seeded_replay () =
  let seed = 0xB1A4 in
  List.iter
    (fun representation ->
      let random = Random.State.make [| seed |] in
      for history = 0 to 63 do
        let graph = Graph.create ~representation () in
        let edges = Array.make_matrix 4 4 false in
        for node = 0 to 3 do
          Graph.add_node graph node
        done;
        for step = 0 to 31 do
          let left = Random.State.int random 4 in
          let right = Random.State.int random 4 in
          let first = min left right in
          let second = max left right in
          if edges.(first).(second) then (
            edges.(first).(second) <- false;
            Graph.remove_edge graph left right |> get)
          else (
            edges.(first).(second) <- true;
            Graph.add_edge
              ~weight:(if step mod 2 = 0 then 0. else 1.)
              graph left right
            |> get);
          if not (accepts edges (Graph.is_bipartite graph)) then
            Alcotest.failf "seed=%d history=%d step=%d" seed history step
        done
      done)
    representations

let test_fabricated_wrong_result () =
  List.iter
    (fun representation ->
      let graph = Graph.create ~representation () in
      let edges = Array.make_matrix 3 3 false in
      List.iter
        (fun (left, right) ->
          edges.(left).(right) <- true;
          Graph.add_edge graph left right |> get)
        [ (0, 1); (1, 2); (0, 2) ];
      let actual = Graph.is_bipartite graph in
      Alcotest.(check bool) "real result accepted" true (accepts edges actual);
      Alcotest.(check bool)
        "fabricated result rejected" false
        (accepts edges (not actual)))
    representations

module Compare_id = struct
  type t = { id : int; label : string }

  let compare left right = Int.compare left.id right.id
end

module Identity_graph = Coding_adventures_graph.Make (Compare_id)

let test_node_compare_identity () =
  List.iter
    (fun representation ->
      let graph = Identity_graph.create ~representation () in
      let node id label = Compare_id.{ id; label } in
      let first = node 1 "first" in
      let clone = node 1 "clone" in
      Alcotest.(check bool)
        "different labels compare equal" true
        (first.label <> clone.label && Compare_id.compare first clone = 0);
      Identity_graph.add_edge graph first (node 2 "same") |> get;
      Identity_graph.add_edge graph (node 2 "other") (node 3 "same") |> get;
      Alcotest.(check bool)
        "compare-equivalent path" true
        (Identity_graph.is_bipartite graph);
      Identity_graph.add_edge graph (node 3 "other") clone |> get;
      Alcotest.(check bool)
        "compare-equivalent triangle" false
        (Identity_graph.is_bipartite graph))
    [ Identity_graph.Adjacency_list; Identity_graph.Adjacency_matrix ]

let test_deep_path_read_only () =
  let graph = Graph.create () in
  for node = 0 to 9999 do
    Graph.add_edge ~weight:0. graph node (node + 1) |> get
  done;
  let before_nodes = Graph.nodes graph in
  let before_edges = Graph.edges graph in
  Alcotest.(check bool) "deep path" true (Graph.is_bipartite graph);
  Alcotest.(check bool) "nodes unchanged" true (Graph.nodes graph = before_nodes);
  Alcotest.(check bool) "edges unchanged" true (Graph.edges graph = before_edges);
  Graph.add_edge graph 10000 0 |> get;
  Alcotest.(check bool) "deep odd cycle" false (Graph.is_bipartite graph)

let test_finite_assignment_oracle () =
  List.iter
    (fun representation ->
      for count = 0 to 4 do
        let pairs =
          List.concat
            (List.init count (fun left ->
                 List.init (count - left) (fun offset -> (left, left + offset))))
          |> Array.of_list
        in
        for mask = 0 to (1 lsl Array.length pairs) - 1 do
          let graph = Graph.create ~representation () in
          let edges = Array.make_matrix count count false in
          for node = 0 to count - 1 do
            Graph.add_node graph node
          done;
          Array.iteri
            (fun bit (left, right) ->
              if mask land (1 lsl bit) <> 0 then (
                edges.(left).(right) <- true;
                Graph.add_edge
                  ~weight:(if bit mod 2 = 0 then 0. else 1.)
                  graph left right
                |> get))
            pairs;
          if not (accepts edges (Graph.is_bipartite graph)) then
            Alcotest.failf "count=%d mask=%d" count mask
        done
      done)
    representations

let () =
  Alcotest.run "coding-adventures-graph-bipartite"
    [
      ( "bipartite",
        [
          Alcotest.test_case "components" `Quick test_components;
          Alcotest.test_case "finite coloring oracle" `Quick
            test_finite_assignment_oracle;
          Alcotest.test_case "seeded replay" `Quick test_seeded_replay;
          Alcotest.test_case "wrong result rejected" `Quick
            test_fabricated_wrong_result;
          Alcotest.test_case "Node.compare identity" `Quick
            test_node_compare_identity;
          Alcotest.test_case "deep path read-only" `Quick
            test_deep_path_read_only;
        ] );
    ]
