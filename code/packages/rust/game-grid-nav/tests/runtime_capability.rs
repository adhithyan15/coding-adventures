//! Runtime capability conformance gate (`VER08b`) for `game-grid-nav`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Pre-allocates compact 32x32 navigation buffers (`< 100 KiB`, strictly `< 1 MiB`)
//! during Phase A setup prior to arming `Rings::ALL` seccomp + Landlock sandboxing
//! so glibc never issues `mremap` or dynamic allocations during the sandboxed
//! Phase B exercise.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use game_grid_nav::{
    validate_cell_cost, validate_coord, validate_grid_dims, validate_max_expansions,
    validate_path_buffer, DistanceFieldOutcome, NavAlgorithm, NavCoord, NavError, NavGrid,
    NavOutcome, NavScratch, Topology, MAX_CELL_COST, MAX_EXPANSIONS, MAX_GRID_DIM,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    std::panic::set_hook(Box::new(|_| {}));

    // Pre-allocate compact 32x32 grid + scratch (< 1 MiB) during Phase A before sandboxing.
    let mut grid = NavGrid::new(32, 32, 2).expect("grid");
    let _ = grid.set_cost(NavCoord::new(10, 10), 0);
    let _ = grid.set_cost(NavCoord::new(10, 11), 0);
    let _ = grid.set_cost(NavCoord::new(10, 12), 0);
    let mut scratch = NavScratch::for_grid(32, 32).expect("scratch");
    let mut out_path = vec![NavCoord::new(0, 0); 1024];
    let mut out_distances = vec![0_u64; 1024];

    Box::new(move || {
        let mut checks = Vec::with_capacity(5);

        let validators_ok = validate_grid_dims(256, 256).is_ok()
            && validate_grid_dims(0, 1) == Err(NavError::InvalidDimensions)
            && validate_grid_dims(MAX_GRID_DIM + 1, 1) == Err(NavError::InvalidDimensions)
            && validate_cell_cost(MAX_CELL_COST).is_ok()
            && validate_cell_cost(MAX_CELL_COST + 1) == Err(NavError::InvalidCellCost)
            && validate_max_expansions(MAX_EXPANSIONS).is_ok()
            && validate_max_expansions(0) == Err(NavError::InvalidExpansionLimit)
            && validate_coord(31, 31, 32, 32).is_ok()
            && validate_coord(32, 0, 32, 32) == Err(NavError::OutOfBounds)
            && validate_path_buffer(16, 16).is_ok()
            && validate_path_buffer(15, 16) == Err(NavError::BufferTooSmall);
        checks.push(check("warrant contract validators", validators_ok));

        let start = NavCoord::new(2, 11);
        let goal = NavCoord::new(20, 11);
        let bfs_ok = matches!(
            grid.find_path_into(
                start,
                goal,
                NavAlgorithm::Bfs,
                Topology::Cardinal4,
                MAX_EXPANSIONS,
                &mut scratch,
                &mut out_path,
            ),
            Ok(NavOutcome::Found { .. })
        );
        let dijk = grid.find_path_into(
            start,
            goal,
            NavAlgorithm::Dijkstra,
            Topology::Octile8NoCornerCut,
            MAX_EXPANSIONS,
            &mut scratch,
            &mut out_path,
        );
        let astar = grid.find_path_into(
            start,
            goal,
            NavAlgorithm::AStar,
            Topology::Octile8NoCornerCut,
            MAX_EXPANSIONS,
            &mut scratch,
            &mut out_path,
        );
        let path_match = match (dijk, astar) {
            (
                Ok(NavOutcome::Found { total_cost: c1, .. }),
                Ok(NavOutcome::Found { total_cost: c2, .. }),
            ) => bfs_ok && c1 == c2 && c1 > 0,
            _ => false,
        };
        checks.push(check(
            "bfs, dijkstra, and astar zero-alloc paths",
            path_match,
        ));

        let df_ok = match grid.compute_distance_field_into(
            &[goal],
            Topology::Octile8NoCornerCut,
            MAX_EXPANSIONS,
            &mut scratch,
            &mut out_distances,
        ) {
            Ok(DistanceFieldOutcome::Complete {
                reachable_cells, ..
            }) => {
                reachable_cells > 0
                    && matches!(
                        grid.next_step_from_distance_field(
                            &out_distances,
                            start,
                            Topology::Octile8NoCornerCut
                        ),
                        Ok(Some(_))
                    )
            }
            _ => false,
        };
        checks.push(check("distance field and next step", df_ok));

        let hostile_ok = grid.find_path_into(
            start,
            NavCoord::new(10, 10),
            NavAlgorithm::AStar,
            Topology::Cardinal4,
            64,
            &mut scratch,
            &mut out_path,
        ) == Err(NavError::ImpassableEndpoint)
            && grid.find_path_into(
                start,
                goal,
                NavAlgorithm::AStar,
                Topology::Cardinal4,
                1,
                &mut scratch,
                &mut out_path,
            ) == Ok(NavOutcome::ExpansionLimitReached { expansions: 1 });
        checks.push(check(
            "hostile endpoint and expansion cap enforced",
            hostile_ok,
        ));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/game-grid-nav",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
