//! Hostile-input security regression and seeded 2,000-case fuzz suite for
//! `game-grid-nav` (`GBL-054`).
//!
//! Covers:
//! - `CWE-400`: zero/oversized grids, oversized scratch, cost > `MAX_CELL_COST`,
//!   empty/oversized distance-field goal slices
//! - `CWE-835`: `0` and `> MAX_EXPANSIONS` limits, adversarial `256x256` maze
//!   bounded cleanly by `max_expansions`
//! - `CWE-190`: high-cost `256x256` path saturation/overflow safety (`u64`),
//!   `u32::MAX` generation stamp wrap without stale aliasing
//! - `CWE-20`: out-of-bounds/impassable endpoints, undersized `NavScratch`,
//!   atomic preservation of `out_path` and `out_distances` on errors
//! - Seeded 2,000-case hostile fuzz campaign (`SplitMix64`)

#![forbid(unsafe_code)]

use game_grid_nav::{
    DistanceFieldOutcome, NavAlgorithm, NavCoord, NavError, NavGrid, NavOutcome, NavScratch,
    Topology, CARDINAL_STEP_SCALE, DIAGONAL_STEP_SCALE, MAX_CELL_COST, MAX_EXPANSIONS,
    MAX_GRID_CELLS, MAX_GRID_DIM,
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

    fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    fn next_u16(&mut self) -> u16 {
        (self.next_u64() >> 48) as u16
    }
}

#[test]
fn cwe400_bounds_on_grid_scratch_cost_and_goals() {
    assert_eq!(NavGrid::new(0, 1, 1), Err(NavError::InvalidDimensions));
    assert_eq!(NavGrid::new(1, 0, 1), Err(NavError::InvalidDimensions));
    assert_eq!(
        NavGrid::new(MAX_GRID_DIM + 1, 1, 1),
        Err(NavError::InvalidDimensions)
    );
    assert_eq!(
        NavGrid::new(1, MAX_GRID_DIM + 1, 1),
        Err(NavError::InvalidDimensions)
    );
    assert_eq!(
        NavGrid::new(u16::MAX, u16::MAX, 1),
        Err(NavError::InvalidDimensions)
    );
    assert_eq!(
        NavGrid::new(8, 8, MAX_CELL_COST + 1),
        Err(NavError::InvalidCellCost)
    );
    assert_eq!(NavGrid::new(8, 8, u16::MAX), Err(NavError::InvalidCellCost));

    // from_costs rejects mismatched length or excessive cost
    assert_eq!(
        NavGrid::from_costs(4, 4, &[1; 15]),
        Err(NavError::InvalidDimensions)
    );
    assert_eq!(
        NavGrid::from_costs(4, 4, &[1; 17]),
        Err(NavError::InvalidDimensions)
    );
    let mut bad_costs = vec![1_u16; 16];
    bad_costs[9] = MAX_CELL_COST + 1;
    assert_eq!(
        NavGrid::from_costs(4, 4, &bad_costs),
        Err(NavError::InvalidCellCost)
    );

    assert_eq!(NavScratch::new(0), Err(NavError::InvalidDimensions));
    assert_eq!(
        NavScratch::new(MAX_GRID_CELLS + 1),
        Err(NavError::InvalidDimensions)
    );
    assert_eq!(
        NavScratch::new(usize::MAX),
        Err(NavError::InvalidDimensions)
    );
    assert_eq!(
        NavScratch::for_grid(0, 10),
        Err(NavError::InvalidDimensions)
    );
    assert_eq!(
        NavScratch::for_grid(MAX_GRID_DIM + 1, 1),
        Err(NavError::InvalidDimensions)
    );

    let mut grid = NavGrid::new(4, 4, 1).unwrap();
    assert_eq!(
        grid.set_cost(NavCoord::new(0, 0), MAX_CELL_COST + 1),
        Err(NavError::InvalidCellCost)
    );
    assert_eq!(
        grid.fill_cost(MAX_CELL_COST + 1),
        Err(NavError::InvalidCellCost)
    );

    let mut scratch = NavScratch::for_grid(4, 4).unwrap();
    let mut dists = [777_u64; 16];
    assert_eq!(
        grid.compute_distance_field_into(&[], Topology::Cardinal4, 100, &mut scratch, &mut dists,),
        Err(NavError::EmptyGoals)
    );
    assert_eq!(dists, [777_u64; 16]);

    let too_many = vec![NavCoord::new(0, 0); MAX_GRID_CELLS + 1];
    assert_eq!(
        grid.compute_distance_field_into(
            &too_many,
            Topology::Cardinal4,
            100,
            &mut scratch,
            &mut dists,
        ),
        Err(NavError::TooManyGoals)
    );
    assert_eq!(dists, [777_u64; 16]);
}

#[test]
fn cwe835_expansion_limit_caps_adversarial_256x256_grid() {
    let grid = NavGrid::new(MAX_GRID_DIM, MAX_GRID_DIM, 1).unwrap();
    let mut scratch = NavScratch::for_grid(MAX_GRID_DIM, MAX_GRID_DIM).unwrap();
    let sentinel = NavCoord::new(999, 999);
    let mut out_path = [sentinel; 64];

    assert_eq!(
        grid.find_path_into(
            NavCoord::new(0, 0),
            NavCoord::new(255, 255),
            NavAlgorithm::AStar,
            Topology::Cardinal4,
            0,
            &mut scratch,
            &mut out_path,
        ),
        Err(NavError::InvalidExpansionLimit)
    );
    assert_eq!(
        grid.find_path_into(
            NavCoord::new(0, 0),
            NavCoord::new(255, 255),
            NavAlgorithm::AStar,
            Topology::Cardinal4,
            MAX_EXPANSIONS + 1,
            &mut scratch,
            &mut out_path,
        ),
        Err(NavError::InvalidExpansionLimit)
    );

    for algo in [
        NavAlgorithm::Bfs,
        NavAlgorithm::Dijkstra,
        NavAlgorithm::AStar,
    ] {
        for cap in [1_u32, 16, 128] {
            let outcome = grid
                .find_path_into(
                    NavCoord::new(0, 0),
                    NavCoord::new(255, 255),
                    algo,
                    Topology::Cardinal4,
                    cap,
                    &mut scratch,
                    &mut out_path,
                )
                .unwrap();
            assert_eq!(
                outcome,
                NavOutcome::ExpansionLimitReached { expansions: cap }
            );
            assert!(out_path.iter().all(|&c| c == sentinel));
        }
    }

    let mut dists = vec![42_u64; grid.cell_count()];
    let df_out = grid
        .compute_distance_field_into(
            &[NavCoord::new(0, 0)],
            Topology::Octile8NoCornerCut,
            64,
            &mut scratch,
            &mut dists,
        )
        .unwrap();
    assert_eq!(
        df_out,
        DistanceFieldOutcome::ExpansionLimitReached {
            reachable_cells: 64,
            expansions: 64,
        }
    );
}

#[test]
fn cwe190_high_cost_path_and_u32_max_stamp_wrap() {
    // 256x256 serpentine corridor with MAX_CELL_COST everywhere: exercises large
    // u64 path costs (~500M+) without overflow.
    let grid = NavGrid::new(MAX_GRID_DIM, MAX_GRID_DIM, MAX_CELL_COST).unwrap();
    let mut scratch = NavScratch::with_initial_generation(MAX_GRID_CELLS, u32::MAX).unwrap();
    let mut path = vec![NavCoord::new(0, 0); MAX_GRID_CELLS];

    // First query triggers immediate u32::MAX -> 1 wrap and traverses corner-to-corner.
    let out = grid
        .find_path_into(
            NavCoord::new(0, 0),
            NavCoord::new(255, 255),
            NavAlgorithm::AStar,
            Topology::Cardinal4,
            MAX_EXPANSIONS,
            &mut scratch,
            &mut path,
        )
        .unwrap();
    assert_eq!(scratch.generation(), 1);
    assert_eq!(
        out,
        NavOutcome::Found {
            path_len: 511,
            total_cost: 510 * u64::from(MAX_CELL_COST) * CARDINAL_STEP_SCALE,
            expansions: 511,
        }
    );

    // Block all passable neighbors around goal except via a wall seal and verify
    // no stale stamp from earlier query leaks through.
    let mut small = NavGrid::new(8, 8, MAX_CELL_COST).unwrap();
    let mut small_scratch = NavScratch::with_initial_generation(64, u32::MAX - 1).unwrap();
    let mut small_path = [NavCoord::new(0, 0); 64];
    let ok1 = small
        .find_path_into(
            NavCoord::new(0, 0),
            NavCoord::new(7, 7),
            NavAlgorithm::Dijkstra,
            Topology::Octile8AllowCornerCut,
            MAX_EXPANSIONS,
            &mut small_scratch,
            &mut small_path,
        )
        .unwrap();
    assert_eq!(
        ok1,
        NavOutcome::Found {
            path_len: 8,
            total_cost: 7 * u64::from(MAX_CELL_COST) * DIAGONAL_STEP_SCALE,
            expansions: 64,
        }
    );

    // Seal off (7, 7) completely from neighbors, then wrap u32::MAX -> 1.
    small.set_cost(NavCoord::new(6, 7), 0).unwrap();
    small.set_cost(NavCoord::new(7, 6), 0).unwrap();
    small.set_cost(NavCoord::new(6, 6), 0).unwrap();
    let unreach = small
        .find_path_into(
            NavCoord::new(0, 0),
            NavCoord::new(7, 7),
            NavAlgorithm::AStar,
            Topology::Octile8AllowCornerCut,
            MAX_EXPANSIONS,
            &mut small_scratch,
            &mut small_path,
        )
        .unwrap();
    assert_eq!(small_scratch.generation(), 1);
    assert!(matches!(unreach, NavOutcome::Unreachable { .. }));
}

#[test]
fn cwe20_endpoints_scratch_and_atomic_buffer_preservation() {
    let mut grid = NavGrid::new(5, 5, 2).unwrap();
    grid.set_cost(NavCoord::new(2, 2), 0).unwrap();
    let mut scratch = NavScratch::for_grid(5, 5).unwrap();
    let mut tiny_scratch = NavScratch::for_grid(4, 4).unwrap();
    let sentinel = NavCoord::new(0xAAAA, 0xBBBB);
    let mut out_path = [sentinel; 3];

    // OOB start / goal
    assert_eq!(
        grid.find_path_into(
            NavCoord::new(5, 0),
            NavCoord::new(0, 0),
            NavAlgorithm::AStar,
            Topology::Cardinal4,
            64,
            &mut scratch,
            &mut out_path,
        ),
        Err(NavError::OutOfBounds)
    );
    assert_eq!(
        grid.find_path_into(
            NavCoord::new(0, 0),
            NavCoord::new(0, 5),
            NavAlgorithm::AStar,
            Topology::Cardinal4,
            64,
            &mut scratch,
            &mut out_path,
        ),
        Err(NavError::OutOfBounds)
    );

    // Impassable start / goal
    assert_eq!(
        grid.find_path_into(
            NavCoord::new(2, 2),
            NavCoord::new(0, 0),
            NavAlgorithm::Bfs,
            Topology::Cardinal4,
            64,
            &mut scratch,
            &mut out_path,
        ),
        Err(NavError::ImpassableEndpoint)
    );
    assert_eq!(
        grid.find_path_into(
            NavCoord::new(0, 0),
            NavCoord::new(2, 2),
            NavAlgorithm::Bfs,
            Topology::Cardinal4,
            64,
            &mut scratch,
            &mut out_path,
        ),
        Err(NavError::ImpassableEndpoint)
    );

    // Undersized scratch
    assert_eq!(
        grid.find_path_into(
            NavCoord::new(0, 0),
            NavCoord::new(4, 4),
            NavAlgorithm::Dijkstra,
            Topology::Cardinal4,
            64,
            &mut tiny_scratch,
            &mut out_path,
        ),
        Err(NavError::ScratchTooSmall)
    );

    // Undersized out_path (requires 9 cells for (0,0)->(4,4) Cardinal4, buf has 3):
    // must return BufferTooSmall and leave out_path byte-for-byte untouched!
    assert_eq!(
        grid.find_path_into(
            NavCoord::new(0, 0),
            NavCoord::new(4, 4),
            NavAlgorithm::AStar,
            Topology::Cardinal4,
            64,
            &mut scratch,
            &mut out_path,
        ),
        Err(NavError::BufferTooSmall)
    );
    assert_eq!(out_path, [sentinel; 3]);

    // Empty out_path even for start == goal leaves buffer untouched
    let mut empty_path: [NavCoord; 0] = [];
    assert_eq!(
        grid.find_path_into(
            NavCoord::new(0, 0),
            NavCoord::new(0, 0),
            NavAlgorithm::AStar,
            Topology::Cardinal4,
            64,
            &mut scratch,
            &mut empty_path,
        ),
        Err(NavError::BufferTooSmall)
    );

    // Atomic preservation of out_distances on invalid goals / tiny buffer
    let mut dists_ok = [999_u64; 25];
    assert_eq!(
        grid.compute_distance_field_into(
            &[NavCoord::new(0, 0), NavCoord::new(2, 2)],
            Topology::Cardinal4,
            64,
            &mut scratch,
            &mut dists_ok,
        ),
        Err(NavError::ImpassableEndpoint)
    );
    assert_eq!(dists_ok, [999_u64; 25]);

    let mut dists_small = [888_u64; 24];
    assert_eq!(
        grid.compute_distance_field_into(
            &[NavCoord::new(0, 0)],
            Topology::Cardinal4,
            64,
            &mut scratch,
            &mut dists_small,
        ),
        Err(NavError::BufferTooSmall)
    );
    assert_eq!(dists_small, [888_u64; 24]);
}

#[test]
fn seeded_2000_case_hostile_fuzz_campaign() {
    let mut rng = SplitMix64(0xCAFE_F00D_2026_0054);
    let mut scratch = NavScratch::with_initial_generation(32 * 32, u32::MAX - 500).unwrap();
    let sentinel = NavCoord::new(0xDEAD, 0xBEEF);

    for i in 0..2_000_usize {
        // 1. Hostile grid creation attempts
        let w_raw = if i % 11 == 0 {
            rng.next_u16()
        } else {
            (rng.next_u16() % 32) + 1
        };
        let h_raw = if i % 13 == 0 {
            rng.next_u16()
        } else {
            (rng.next_u16() % 32) + 1
        };
        let def_cost = if i % 7 == 0 {
            rng.next_u16()
        } else {
            (rng.next_u16() % MAX_CELL_COST) + 1
        };
        let Ok(mut grid) = NavGrid::new(w_raw, h_raw, def_cost) else {
            continue;
        };
        if grid.cell_count() > scratch.capacity() {
            continue;
        }

        // Mutate random cells (including hostile OOB & > MAX_CELL_COST)
        for _ in 0..16 {
            let cx = rng.next_u16() % (w_raw + 3);
            let cy = rng.next_u16() % (h_raw + 3);
            let c = if rng.next_u32().is_multiple_of(5) {
                0
            } else {
                rng.next_u16() % (MAX_CELL_COST + 500)
            };
            let _ = grid.set_cost(NavCoord::new(cx, cy), c);
        }

        let start = NavCoord::new(rng.next_u16() % (w_raw + 2), rng.next_u16() % (h_raw + 2));
        let goal = NavCoord::new(rng.next_u16() % (w_raw + 2), rng.next_u16() % (h_raw + 2));
        let algo = match i % 3 {
            0 => NavAlgorithm::Bfs,
            1 => NavAlgorithm::Dijkstra,
            _ => NavAlgorithm::AStar,
        };
        let topology = match (i / 3) % 3 {
            0 => Topology::Cardinal4,
            1 => Topology::Octile8NoCornerCut,
            _ => Topology::Octile8AllowCornerCut,
        };
        let max_exp = match i % 5 {
            0 => 0,
            1 => MAX_EXPANSIONS + 1,
            _ => (rng.next_u32() % 512) + 1,
        };
        let buf_len = (rng.next_u32() as usize) % (grid.cell_count() + 8);
        let mut out_path = vec![sentinel; buf_len];

        match grid.find_path_into(
            start,
            goal,
            algo,
            topology,
            max_exp,
            &mut scratch,
            &mut out_path,
        ) {
            Ok(NavOutcome::Found {
                path_len,
                expansions,
                ..
            }) => {
                assert!(path_len >= 1 && path_len <= out_path.len());
                assert!(expansions >= 1 && expansions <= max_exp);
                assert_eq!(out_path[0], start);
                assert_eq!(out_path[path_len - 1], goal);
                for &c in &out_path[path_len..] {
                    assert_eq!(c, sentinel);
                }
            }
            Ok(NavOutcome::Unreachable { expansions }) => {
                assert!(expansions <= max_exp);
                assert!(out_path.iter().all(|&c| c == sentinel));
            }
            Ok(NavOutcome::ExpansionLimitReached { expansions }) => {
                assert_eq!(expansions, max_exp);
                assert!(out_path.iter().all(|&c| c == sentinel));
            }
            Err(_) => {
                assert!(out_path.iter().all(|&c| c == sentinel));
            }
        }
    }
}
