use graph::{
    shortest_path, try_shortest_path, try_shortest_path_with_overflow, DistanceOverflow, Graph,
    GraphRepr, InvalidPathWeight, ShortestPathError,
};

const NODES: [&str; 4] = ["A", "B", "C", "D"];
const BELOW_OVERFLOW_TIE: f64 = f64::from_bits(0x7c80_0000_0000_0000); // 2^969
const OVERFLOW_TIE: f64 = f64::from_bits(0x7c90_0000_0000_0000); // 2^970

fn representations() -> [GraphRepr; 2] {
    [GraphRepr::AdjacencyList, GraphRepr::AdjacencyMatrix]
}

fn graph_with_edges(repr: GraphRepr, edges: &[(usize, usize, f64)]) -> Graph {
    let mut graph = Graph::new(repr);
    for node in NODES {
        graph.add_node(node);
    }
    for &(left, right, weight) in edges {
        graph.add_edge(NODES[left], NODES[right], weight);
    }
    graph
}

fn assert_overflow(result: Result<Vec<String>, ShortestPathError>, start: &str, end: &str) {
    assert_eq!(
        result,
        Err(ShortestPathError::DistanceOverflow(DistanceOverflow {
            start: start.to_string(),
            end: end.to_string(),
        }))
    );
}

#[test]
fn overflow_is_distinct_from_disconnection_and_legacy_shape_stays_empty() {
    for repr in representations() {
        let overflow = graph_with_edges(repr, &[(0, 1, f64::MAX), (1, 2, f64::MAX)]);
        assert_overflow(
            try_shortest_path_with_overflow(&overflow, "A", "C"),
            "A",
            "C",
        );
        assert!(shortest_path(&overflow, "A", "C").is_empty());
        assert_eq!(
            try_shortest_path_with_overflow(&overflow, "A", "A").unwrap(),
            ["A"]
        );

        let disconnected = graph_with_edges(repr, &[(0, 1, f64::MAX)]);
        assert_eq!(
            try_shortest_path_with_overflow(&disconnected, "A", "D").unwrap(),
            Vec::<String>::new()
        );
        assert!(shortest_path(&disconnected, "A", "D").is_empty());
    }
}

#[test]
fn existing_checked_api_keeps_its_error_type_and_overflow_fallback() {
    for repr in representations() {
        let overflow = graph_with_edges(repr, &[(0, 1, f64::MAX), (1, 2, f64::MAX)]);
        let legacy: Result<Vec<String>, InvalidPathWeight> = try_shortest_path(&overflow, "A", "C");
        assert_eq!(legacy, Ok(Vec::new()));
        assert!(shortest_path(&overflow, "A", "C").is_empty());

        let invalid = graph_with_edges(repr, &[(0, 1, -1.0)]);
        let legacy_invalid: Result<Vec<String>, InvalidPathWeight> =
            try_shortest_path(&invalid, "A", "B");
        assert_eq!(
            legacy_invalid,
            Err(InvalidPathWeight {
                left: "A".to_string(),
                right: "B".to_string(),
            })
        );
    }
}

#[test]
fn finite_alternate_route_wins_over_overflowing_route() {
    for repr in representations() {
        let graph = graph_with_edges(repr, &[(0, 1, f64::MAX), (1, 2, f64::MAX), (0, 2, 7.0)]);
        assert_eq!(
            try_shortest_path_with_overflow(&graph, "A", "C").unwrap(),
            ["A", "C"]
        );
    }
}

#[test]
fn maximum_finite_additions_follow_binary64_rounding() {
    for repr in representations() {
        for small in [0.0, 1.0, BELOW_OVERFLOW_TIE] {
            let graph = graph_with_edges(repr, &[(0, 1, f64::MAX), (1, 2, small)]);
            assert_eq!(
                try_shortest_path_with_overflow(&graph, "A", "C").unwrap(),
                ["A", "B", "C"]
            );
        }

        let tie = graph_with_edges(repr, &[(0, 1, f64::MAX), (1, 2, OVERFLOW_TIE)]);
        assert_overflow(try_shortest_path_with_overflow(&tie, "A", "C"), "A", "C");
    }
}

// Enumerate simple routes from the input edge list. The oracle does not ask the
// production graph for connectivity or costs, and tracks topology independently
// from the finite f64 labels.
fn oracle(edges: &[(usize, usize, f64)], start: usize, end: usize) -> (bool, Option<f64>) {
    fn walk(
        edges: &[(usize, usize, f64)],
        node: usize,
        end: usize,
        visited: u8,
        sum: f64,
        connected: &mut bool,
        least_finite: &mut Option<f64>,
    ) {
        if node == end {
            *connected = true;
            if sum.is_finite() && least_finite.is_none_or(|least| sum < least) {
                *least_finite = Some(sum);
            }
            return;
        }
        for &(left, right, weight) in edges {
            let neighbor = if left == node {
                Some(right)
            } else if right == node {
                Some(left)
            } else {
                None
            };
            if let Some(neighbor) = neighbor {
                let bit = 1u8 << neighbor;
                if visited & bit == 0 {
                    walk(
                        edges,
                        neighbor,
                        end,
                        visited | bit,
                        sum + weight,
                        connected,
                        least_finite,
                    );
                }
            }
        }
    }

    let mut connected = false;
    let mut least_finite = None;
    walk(
        edges,
        start,
        end,
        1u8 << start,
        0.0,
        &mut connected,
        &mut least_finite,
    );
    (connected, least_finite)
}

fn verify_returned_path(edges: &[(usize, usize, f64)], path: &[String]) -> f64 {
    let mut cost = 0.0;
    for pair in path.windows(2) {
        let left = NODES.iter().position(|name| *name == pair[0]).unwrap();
        let right = NODES.iter().position(|name| *name == pair[1]).unwrap();
        let weight = edges
            .iter()
            .find(|&&(a, b, _)| (a == left && b == right) || (a == right && b == left))
            .unwrap()
            .2;
        cost += weight;
    }
    cost
}

#[test]
fn bounded_topologies_match_independent_finite_route_and_connectivity_oracle() {
    const PAIRS: [(usize, usize); 6] = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];
    // Each edge is absent, finite small, or f64::MAX: all 3^6 undirected
    // topologies/weight assignments are checked for every ordered pair.
    for mut code in 0usize..3usize.pow(PAIRS.len() as u32) {
        let mut edges = Vec::new();
        for &(left, right) in &PAIRS {
            match code % 3 {
                1 => edges.push((left, right, 1.0)),
                2 => edges.push((left, right, f64::MAX)),
                _ => {}
            }
            code /= 3;
        }
        for (start, &start_name) in NODES.iter().enumerate() {
            for (end, &end_name) in NODES.iter().enumerate() {
                let (connected, least_finite) = oracle(&edges, start, end);
                for repr in representations() {
                    let graph = graph_with_edges(repr, &edges);
                    let actual = try_shortest_path_with_overflow(&graph, start_name, end_name);
                    match (connected, least_finite, actual) {
                        (false, None, Ok(path)) => assert!(path.is_empty()),
                        (true, Some(expected), Ok(path)) => {
                            assert!(!path.is_empty());
                            assert_eq!(verify_returned_path(&edges, &path), expected);
                        }
                        (true, None, Err(ShortestPathError::DistanceOverflow(_))) => {}
                        (true, None, Err(error)) => panic!("unexpected error: {error}"),
                        (false, None, Err(error)) => panic!("unexpected error: {error}"),
                        (true, Some(_), Err(error)) => panic!("unexpected error: {error}"),
                        (true, None, Ok(path)) => panic!("overflow mutant returned {path:?}"),
                        (false, Some(_), _) => unreachable!("a route cannot exist if disconnected"),
                    }
                }
            }
        }
    }
}

#[test]
fn oracle_rejects_unreachable_and_finite_route_mutant_classifications() {
    let overflow = [(0, 1, f64::MAX), (1, 2, f64::MAX)];
    assert_eq!(oracle(&overflow, 0, 2), (true, None));
    // Negative control: treating connected-without-finite-cost as unreachable fails.
    assert_ne!(oracle(&overflow, 0, 2), (false, None));

    let alternate = [(0, 1, f64::MAX), (1, 2, f64::MAX), (0, 2, 7.0)];
    assert_eq!(oracle(&alternate, 0, 2), (true, Some(7.0)));
    // Negative control: a blanket overflow classification rejects this witness.
    assert_ne!(oracle(&alternate, 0, 2), (true, None));
}

#[test]
fn public_error_enum_can_be_handled_exhaustively_by_consumers() {
    let graph = graph_with_edges(
        GraphRepr::AdjacencyList,
        &[(0, 1, f64::MAX), (1, 2, f64::MAX)],
    );
    let outcome = match try_shortest_path_with_overflow(&graph, "A", "C") {
        Ok(path) if path.is_empty() => "unreachable",
        Ok(_) => "path",
        Err(ShortestPathError::InvalidPathWeight(_)) => "invalid-weight",
        Err(ShortestPathError::DistanceOverflow(_)) => "distance-overflow",
    };
    assert_eq!(outcome, "distance-overflow");
}
