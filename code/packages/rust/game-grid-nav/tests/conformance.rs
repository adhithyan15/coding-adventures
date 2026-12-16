//! Conformance and independent Bellman-Ford oracle verification suite for
//! `game-grid-nav` (`GBL-054`).

#![forbid(unsafe_code)]

use game_grid_nav::{
    validate_cell_cost, validate_coord, validate_grid_dims, validate_max_expansions,
    validate_path_buffer, DistanceFieldOutcome, NavAlgorithm, NavCoord, NavError, NavGrid,
    NavOutcome, NavScratch, Topology, CARDINAL_STEP_SCALE, DIAGONAL_STEP_SCALE, MAX_CELL_COST,
    MAX_EXPANSIONS, MAX_GRID_DIM, UNREACHABLE_DISTANCE,
};

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn gen_range(&mut self, upper: usize) -> usize {
        (self.next_u64() as usize) % upper
    }
}

/// Independent, unoptimized Bellman-Ford shortest-path oracle over `NavGrid`.
///
/// Computes exact minimum fixed-point cost from `start` to every reachable
/// cell on the grid using brute-force edge relaxation (`|V| - 1` passes).
fn bellman_ford_oracle(
    grid: &NavGrid,
    start: NavCoord,
    topology: Topology,
    unit_hop_mode: bool,
) -> Vec<u64> {
    let w = grid.width() as usize;
    let h = grid.height() as usize;
    let n = w * h;
    let mut dist = vec![UNREACHABLE_DISTANCE; n];
    if !grid.is_passable(start).unwrap() {
        return dist;
    }
    let start_idx = start.y as usize * w + start.x as usize;
    dist[start_idx] = 0;

    let dirs: &[(i32, i32, u64, bool)] = match topology {
        Topology::Cardinal4 => &[
            (0, -1, CARDINAL_STEP_SCALE, false),
            (1, 0, CARDINAL_STEP_SCALE, false),
            (0, 1, CARDINAL_STEP_SCALE, false),
            (-1, 0, CARDINAL_STEP_SCALE, false),
        ],
        Topology::Octile8NoCornerCut | Topology::Octile8AllowCornerCut => &[
            (0, -1, CARDINAL_STEP_SCALE, false),
            (1, 0, CARDINAL_STEP_SCALE, false),
            (0, 1, CARDINAL_STEP_SCALE, false),
            (-1, 0, CARDINAL_STEP_SCALE, false),
            (1, -1, DIAGONAL_STEP_SCALE, true),
            (1, 1, DIAGONAL_STEP_SCALE, true),
            (-1, 1, DIAGONAL_STEP_SCALE, true),
            (-1, -1, DIAGONAL_STEP_SCALE, true),
        ],
    };

    for _ in 0..n.saturating_sub(1) {
        let mut changed = false;
        for y in 0..h {
            for x in 0..w {
                let u_idx = y * w + x;
                let du = dist[u_idx];
                if du == UNREACHABLE_DISTANCE {
                    continue;
                }
                for &(dx, dy, scale, is_diag) in dirs {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let nxu = nx as u16;
                    let nyu = ny as u16;
                    let v_cost = grid.get_cost(NavCoord::new(nxu, nyu)).unwrap();
                    if v_cost == 0 {
                        continue;
                    }
                    if matches!(topology, Topology::Octile8NoCornerCut) && is_diag {
                        let fx = grid.get_cost(NavCoord::new(nxu, y as u16)).unwrap();
                        let fy = grid.get_cost(NavCoord::new(x as u16, nyu)).unwrap();
                        if fx == 0 || fy == 0 {
                            continue;
                        }
                    }
                    let edge = if unit_hop_mode {
                        1
                    } else {
                        u64::from(v_cost) * scale
                    };
                    let cand = du + edge;
                    let v_idx = nyu as usize * w + nxu as usize;
                    if cand < dist[v_idx] {
                        dist[v_idx] = cand;
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
    dist
}

fn verify_contiguous_path(
    grid: &NavGrid,
    start: NavCoord,
    goal: NavCoord,
    topology: Topology,
    path: &[NavCoord],
    reported_cost: u64,
) {
    assert!(!path.is_empty(), "path must include start and goal");
    assert_eq!(path[0], start);
    assert_eq!(path[path.len() - 1], goal);
    let mut sum = 0_u64;
    for pair in path.windows(2) {
        let a = pair[0];
        let b = pair[1];
        assert!(grid.is_passable(a).unwrap());
        assert!(grid.is_passable(b).unwrap());
        let dx = a.x.abs_diff(b.x);
        let dy = a.y.abs_diff(b.y);
        assert!(
            dx <= 1 && dy <= 1 && (dx + dy) > 0,
            "non-adjacent step {a:?} -> {b:?}"
        );
        let is_diag = dx == 1 && dy == 1;
        if matches!(topology, Topology::Cardinal4) {
            assert!(!is_diag, "diagonal step in Cardinal4");
        }
        if matches!(topology, Topology::Octile8NoCornerCut) && is_diag {
            assert!(grid.is_passable(NavCoord::new(b.x, a.y)).unwrap());
            assert!(grid.is_passable(NavCoord::new(a.x, b.y)).unwrap());
        }
        let scale = if is_diag {
            DIAGONAL_STEP_SCALE
        } else {
            CARDINAL_STEP_SCALE
        };
        sum += u64::from(grid.get_cost(b).unwrap()) * scale;
    }
    assert_eq!(sum, reported_cost, "path edge-cost sum mismatch");
}

#[test]
fn warrant_scalar_validators_match_domain_boundaries() {
    assert_eq!(validate_grid_dims(1, 1), Ok(true));
    assert_eq!(validate_grid_dims(MAX_GRID_DIM, MAX_GRID_DIM), Ok(true));
    assert_eq!(validate_grid_dims(0, 8), Err(NavError::InvalidDimensions));
    assert_eq!(validate_grid_dims(8, 0), Err(NavError::InvalidDimensions));
    assert_eq!(
        validate_grid_dims(MAX_GRID_DIM + 1, 1),
        Err(NavError::InvalidDimensions)
    );

    assert_eq!(validate_cell_cost(0), Ok(true));
    assert_eq!(validate_cell_cost(MAX_CELL_COST), Ok(true));
    assert_eq!(
        validate_cell_cost(MAX_CELL_COST + 1),
        Err(NavError::InvalidCellCost)
    );

    assert_eq!(validate_max_expansions(1), Ok(true));
    assert_eq!(validate_max_expansions(MAX_EXPANSIONS), Ok(true));
    assert_eq!(
        validate_max_expansions(0),
        Err(NavError::InvalidExpansionLimit)
    );
    assert_eq!(
        validate_max_expansions(MAX_EXPANSIONS + 1),
        Err(NavError::InvalidExpansionLimit)
    );

    assert_eq!(validate_coord(0, 0, 1, 1), Ok(true));
    assert_eq!(validate_coord(7, 7, 8, 8), Ok(true));
    assert_eq!(validate_coord(8, 7, 8, 8), Err(NavError::OutOfBounds));
    assert_eq!(validate_coord(7, 8, 8, 8), Err(NavError::OutOfBounds));
    assert_eq!(validate_coord(0, 0, 0, 8), Err(NavError::InvalidDimensions));

    assert_eq!(validate_path_buffer(1, 1), Ok(true));
    assert_eq!(validate_path_buffer(65_536, 65_536), Ok(true));
    assert_eq!(validate_path_buffer(4, 5), Err(NavError::BufferTooSmall));
    assert_eq!(validate_path_buffer(4, 0), Err(NavError::BufferTooSmall));
}

#[test]
fn bellman_ford_oracle_equivalence_240_random_weighted_grids() {
    let mut rng = SplitMix64(0x5EED_0054_CAFE_BABE);
    let topologies = [
        Topology::Cardinal4,
        Topology::Octile8NoCornerCut,
        Topology::Octile8AllowCornerCut,
    ];
    let mut scratch = NavScratch::new(64 * 64).unwrap();
    let mut path_buf = vec![NavCoord::new(0, 0); 64 * 64];

    for case in 0..240_usize {
        let w = (rng.gen_range(20) + 3) as u16;
        let h = (rng.gen_range(20) + 3) as u16;
        let topology = topologies[case % topologies.len()];
        let mut grid = NavGrid::new(w, h, 1).unwrap();

        for y in 0..h {
            for x in 0..w {
                let roll = rng.gen_range(100);
                let cost = if roll < 28 {
                    0 // wall
                } else if roll < 60 {
                    1
                } else {
                    (rng.gen_range(MAX_CELL_COST as usize) + 1) as u16
                };
                grid.set_cost(NavCoord::new(x, y), cost).unwrap();
            }
        }

        let start = NavCoord::new(
            rng.gen_range(w as usize) as u16,
            rng.gen_range(h as usize) as u16,
        );
        let goal = if case % 17 == 0 {
            start
        } else {
            NavCoord::new(
                rng.gen_range(w as usize) as u16,
                rng.gen_range(h as usize) as u16,
            )
        };
        grid.set_cost(start, (rng.gen_range(500) + 1) as u16)
            .unwrap();
        grid.set_cost(goal, (rng.gen_range(500) + 1) as u16)
            .unwrap();

        let oracle_dist = bellman_ford_oracle(&grid, start, topology, false);
        let oracle_hops = bellman_ford_oracle(&grid, start, topology, true);
        let goal_idx = goal.y as usize * w as usize + goal.x as usize;
        let expected_cost = oracle_dist[goal_idx];
        let expected_hops = oracle_hops[goal_idx];

        let out_dijk = grid
            .find_path_into(
                start,
                goal,
                NavAlgorithm::Dijkstra,
                topology,
                MAX_EXPANSIONS,
                &mut scratch,
                &mut path_buf,
            )
            .unwrap();
        let path_dijk = match out_dijk {
            NavOutcome::Found {
                path_len,
                total_cost,
                ..
            } => {
                assert_ne!(
                    expected_cost, UNREACHABLE_DISTANCE,
                    "case {case} oracle unreachable"
                );
                assert_eq!(
                    total_cost, expected_cost,
                    "case {case} dijkstra cost mismatch"
                );
                verify_contiguous_path(
                    &grid,
                    start,
                    goal,
                    topology,
                    &path_buf[..path_len],
                    total_cost,
                );
                path_buf[..path_len].to_vec()
            }
            NavOutcome::Unreachable { .. } => {
                assert_eq!(
                    expected_cost, UNREACHABLE_DISTANCE,
                    "case {case} oracle reachable"
                );
                Vec::new()
            }
            NavOutcome::ExpansionLimitReached { .. } => unreachable!(),
        };

        let out_astar = grid
            .find_path_into(
                start,
                goal,
                NavAlgorithm::AStar,
                topology,
                MAX_EXPANSIONS,
                &mut scratch,
                &mut path_buf,
            )
            .unwrap();
        match out_astar {
            NavOutcome::Found {
                path_len,
                total_cost,
                ..
            } => {
                assert_ne!(
                    expected_cost, UNREACHABLE_DISTANCE,
                    "case {case} astar vs oracle"
                );
                assert_eq!(total_cost, expected_cost, "case {case} astar cost mismatch");
                verify_contiguous_path(
                    &grid,
                    start,
                    goal,
                    topology,
                    &path_buf[..path_len],
                    total_cost,
                );
            }
            NavOutcome::Unreachable { .. } => {
                assert_eq!(
                    expected_cost, UNREACHABLE_DISTANCE,
                    "case {case} astar unreachable"
                );
                assert!(path_dijk.is_empty());
            }
            NavOutcome::ExpansionLimitReached { .. } => unreachable!(),
        }

        let out_bfs = grid
            .find_path_into(
                start,
                goal,
                NavAlgorithm::Bfs,
                topology,
                MAX_EXPANSIONS,
                &mut scratch,
                &mut path_buf,
            )
            .unwrap();
        match out_bfs {
            NavOutcome::Found {
                path_len,
                total_cost,
                ..
            } => {
                assert_ne!(expected_hops, UNREACHABLE_DISTANCE);
                assert_eq!(
                    (path_len - 1) as u64,
                    expected_hops,
                    "case {case} bfs hops mismatch"
                );
                verify_contiguous_path(
                    &grid,
                    start,
                    goal,
                    topology,
                    &path_buf[..path_len],
                    total_cost,
                );
            }
            NavOutcome::Unreachable { .. } => {
                assert_eq!(expected_hops, UNREACHABLE_DISTANCE);
            }
            NavOutcome::ExpansionLimitReached { .. } => unreachable!(),
        }
    }
}

#[test]
fn corner_cutting_disabled_vs_enabled_corridor_semantics() {
    // 3x3 grid with diagonal wall blocking corner cut:
    // . # .
    // # . .
    // . . .
    let mut grid = NavGrid::new(3, 3, 1).unwrap();
    grid.set_cost(NavCoord::new(1, 0), 0).unwrap();
    grid.set_cost(NavCoord::new(0, 1), 0).unwrap();

    let mut scratch = NavScratch::for_grid(3, 3).unwrap();
    let mut path = [NavCoord::new(0, 0); 9];

    let no_cut = grid
        .find_path_into(
            NavCoord::new(0, 0),
            NavCoord::new(1, 1),
            NavAlgorithm::AStar,
            Topology::Octile8NoCornerCut,
            64,
            &mut scratch,
            &mut path,
        )
        .unwrap();
    assert!(matches!(no_cut, NavOutcome::Unreachable { .. }));

    let allow_cut = grid
        .find_path_into(
            NavCoord::new(0, 0),
            NavCoord::new(1, 1),
            NavAlgorithm::AStar,
            Topology::Octile8AllowCornerCut,
            64,
            &mut scratch,
            &mut path,
        )
        .unwrap();
    assert_eq!(
        allow_cut,
        NavOutcome::Found {
            path_len: 2,
            total_cost: 14,
            expansions: 2,
        }
    );
    assert_eq!(path[..2], [NavCoord::new(0, 0), NavCoord::new(1, 1)]);
}

#[test]
fn deterministic_canonical_tie_breaking_and_repeatability() {
    // Open 5x5 uniform grid: multiple shortest paths from (0,0) to (2,2).
    // Verify canonical neighbor order (N, E, S, W) + heap order (f, h, g, y, x)
    // yields bit-identical paths across repeated queries and fresh scratches.
    let grid = NavGrid::new(5, 5, 1).unwrap();
    let mut scratch_a = NavScratch::for_grid(5, 5).unwrap();
    let mut scratch_b = NavScratch::for_grid(5, 5).unwrap();
    let mut buf_a = [NavCoord::new(0, 0); 25];
    let mut buf_b = [NavCoord::new(0, 0); 25];

    for algo in [
        NavAlgorithm::Bfs,
        NavAlgorithm::Dijkstra,
        NavAlgorithm::AStar,
    ] {
        for topology in [
            Topology::Cardinal4,
            Topology::Octile8NoCornerCut,
            Topology::Octile8AllowCornerCut,
        ] {
            let r1 = grid
                .find_path_into(
                    NavCoord::new(0, 0),
                    NavCoord::new(4, 4),
                    algo,
                    topology,
                    MAX_EXPANSIONS,
                    &mut scratch_a,
                    &mut buf_a,
                )
                .unwrap();
            let r2 = grid
                .find_path_into(
                    NavCoord::new(0, 0),
                    NavCoord::new(4, 4),
                    algo,
                    topology,
                    MAX_EXPANSIONS,
                    &mut scratch_a,
                    &mut buf_a,
                )
                .unwrap();
            let r3 = grid
                .find_path_into(
                    NavCoord::new(0, 0),
                    NavCoord::new(4, 4),
                    algo,
                    topology,
                    MAX_EXPANSIONS,
                    &mut scratch_b,
                    &mut buf_b,
                )
                .unwrap();
            assert_eq!(r1, r2);
            assert_eq!(r1, r3);
            if let NavOutcome::Found { path_len, .. } = r1 {
                assert_eq!(buf_a[..path_len], buf_b[..path_len]);
            }
        }
    }

    // Specific canonical tie-break check for Dijkstra Cardinal4 from (0,0) to (1,1):
    // N/W OOB; E=(1,0) and S=(0,1) both have (f=10,h=0,g=10), so (y=0,x=1) pops
    // before (y=1,x=0), reaching (1,1) via (0,0) -> (1,0) -> (1,1).
    let out = grid
        .find_path_into(
            NavCoord::new(0, 0),
            NavCoord::new(1, 1),
            NavAlgorithm::Dijkstra,
            Topology::Cardinal4,
            64,
            &mut scratch_a,
            &mut buf_a,
        )
        .unwrap();
    assert_eq!(
        out,
        NavOutcome::Found {
            path_len: 3,
            total_cost: 20,
            expansions: 5,
        }
    );
    assert_eq!(
        buf_a[..3],
        [
            NavCoord::new(0, 0),
            NavCoord::new(1, 0),
            NavCoord::new(1, 1)
        ]
    );
}

#[test]
fn multi_goal_distance_field_matches_oracle_and_next_step_reaches_goal() {
    let mut grid = NavGrid::new(7, 6, 3).unwrap();
    grid.set_cost(NavCoord::new(1, 1), 50).unwrap();
    grid.set_cost(NavCoord::new(2, 1), 0).unwrap();
    grid.set_cost(NavCoord::new(2, 2), 0).unwrap();
    grid.set_cost(NavCoord::new(2, 3), 0).unwrap();
    // Completely sealed pocket at (6, 5)
    grid.set_cost(NavCoord::new(5, 5), 0).unwrap();
    grid.set_cost(NavCoord::new(6, 4), 0).unwrap();
    grid.set_cost(NavCoord::new(5, 4), 0).unwrap();

    let goals = [
        NavCoord::new(0, 0),
        NavCoord::new(5, 1),
        NavCoord::new(5, 1),
    ];
    let mut scratch = NavScratch::for_grid(7, 6).unwrap();
    let mut distances = vec![0_u64; grid.cell_count()];

    let outcome = grid
        .compute_distance_field_into(
            &goals,
            Topology::Octile8NoCornerCut,
            MAX_EXPANSIONS,
            &mut scratch,
            &mut distances,
        )
        .unwrap();
    assert!(matches!(outcome, DistanceFieldOutcome::Complete { .. }));
    assert_eq!(distances[0], 0);
    assert_eq!(distances[7 + 5], 0);
    assert_eq!(distances[5 * 7 + 6], UNREACHABLE_DISTANCE);

    // Compare every cell's distance against forward Dijkstra path cost to nearest goal.
    let mut path_buf = vec![NavCoord::new(0, 0); grid.cell_count()];
    for y in 0..grid.height() {
        for x in 0..grid.width() {
            let c = NavCoord::new(x, y);
            let idx = y as usize * 7 + x as usize;
            if !grid.is_passable(c).unwrap() {
                assert_eq!(distances[idx], UNREACHABLE_DISTANCE);
                continue;
            }
            let mut best = UNREACHABLE_DISTANCE;
            for &g in &goals {
                if let NavOutcome::Found { total_cost, .. } = grid
                    .find_path_into(
                        c,
                        g,
                        NavAlgorithm::Dijkstra,
                        Topology::Octile8NoCornerCut,
                        MAX_EXPANSIONS,
                        &mut scratch,
                        &mut path_buf,
                    )
                    .unwrap()
                {
                    best = best.min(total_cost);
                }
            }
            assert_eq!(distances[idx], best, "distance field mismatch at {c:?}");
        }
    }

    // Walk along flow field from (3, 4) until reaching a goal, verifying exact cost.
    let mut cur = NavCoord::new(3, 4);
    let expected = distances[4 * 7 + 3];
    let mut walked_cost = 0_u64;
    for _ in 0..42 {
        let Some(next) = grid
            .next_step_from_distance_field(&distances, cur, Topology::Octile8NoCornerCut)
            .unwrap()
        else {
            break;
        };
        let is_diag = cur.x != next.x && cur.y != next.y;
        let scale = if is_diag {
            DIAGONAL_STEP_SCALE
        } else {
            CARDINAL_STEP_SCALE
        };
        walked_cost += u64::from(grid.get_cost(next).unwrap()) * scale;
        cur = next;
    }
    assert!(goals.contains(&cur));
    assert_eq!(walked_cost, expected);
}

#[test]
fn u32_max_scratch_generation_wrap_never_aliases_stale_visits() {
    let mut grid = NavGrid::new(6, 6, 1).unwrap();
    let mut scratch = NavScratch::with_initial_generation(36, u32::MAX - 1).unwrap();
    let mut path = [NavCoord::new(0, 0); 36];

    // Query 1: gen = u32::MAX (open path through (2,0))
    let r1 = grid
        .find_path_into(
            NavCoord::new(0, 0),
            NavCoord::new(5, 0),
            NavAlgorithm::AStar,
            Topology::Cardinal4,
            MAX_EXPANSIONS,
            &mut scratch,
            &mut path,
        )
        .unwrap();
    assert_eq!(scratch.generation(), u32::MAX);
    assert!(matches!(
        r1,
        NavOutcome::Found {
            path_len: 6,
            total_cost: 50,
            ..
        }
    ));

    // Mutate grid: block row 0 at x = 2 so the old path is now a wall.
    grid.set_cost(NavCoord::new(2, 0), 0).unwrap();

    // Query 2: wraps u32::MAX -> 1 via in-place zero clear.
    let r2 = grid
        .find_path_into(
            NavCoord::new(0, 0),
            NavCoord::new(5, 0),
            NavAlgorithm::AStar,
            Topology::Cardinal4,
            MAX_EXPANSIONS,
            &mut scratch,
            &mut path,
        )
        .unwrap();
    assert_eq!(scratch.generation(), 1);
    match r2 {
        NavOutcome::Found {
            path_len,
            total_cost,
            ..
        } => {
            assert_eq!(total_cost, 70);
            verify_contiguous_path(
                &grid,
                NavCoord::new(0, 0),
                NavCoord::new(5, 0),
                Topology::Cardinal4,
                &path[..path_len],
                total_cost,
            );
        }
        other => panic!("unexpected outcome after wrap: {other:?}"),
    }

    // Query 3: verify post-wrap Dijkstra matches fresh scratch.
    let mut fresh = NavScratch::for_grid(6, 6).unwrap();
    let mut fresh_path = [NavCoord::new(0, 0); 36];
    let r3 = grid
        .find_path_into(
            NavCoord::new(0, 0),
            NavCoord::new(5, 0),
            NavAlgorithm::Dijkstra,
            Topology::Cardinal4,
            MAX_EXPANSIONS,
            &mut scratch,
            &mut path,
        )
        .unwrap();
    let rf = grid
        .find_path_into(
            NavCoord::new(0, 0),
            NavCoord::new(5, 0),
            NavAlgorithm::Dijkstra,
            Topology::Cardinal4,
            MAX_EXPANSIONS,
            &mut fresh,
            &mut fresh_path,
        )
        .unwrap();
    assert_eq!(r3, rf);
}
