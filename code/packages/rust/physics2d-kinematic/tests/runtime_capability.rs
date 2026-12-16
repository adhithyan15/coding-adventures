//! Runtime capability conformance gate (`VER08b`) for `physics2d-kinematic`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Pre-allocates a compact `16 x 16` `TileColliderGrid` (`< 4 KiB`, strictly `< 1 MiB`)
//! during Phase A setup prior to arming `Rings::ALL` seccomp + Landlock sandboxing so
//! glibc never issues `mremap` or dynamic allocations during the sandboxed Phase B exercise.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use physics2d_kinematic::{
    step_body, step_topdown_body, validate_body_dims, validate_grid_dims, validate_jump_cut,
    validate_max_substeps, validate_move_dir, validate_tile_size, KinematicBody2D, KinematicConfig,
    KinematicInput, PhysicsError, TileColliderGrid, TileSolidity, DEFAULT_TILE_SUBPX,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    std::panic::set_hook(Box::new(|_| {}));

    // Pre-allocate compact tile collider grid (< 1 MiB) during Phase A before sandboxing.
    let mut grid = TileColliderGrid::new(16, 16, DEFAULT_TILE_SUBPX).expect("grid");
    let _ = grid.fill_rect(0, 14, 16, 2, TileSolidity::Solid);
    let _ = grid.fill_rect(12, 0, 1, 14, TileSolidity::Solid);
    let _ = grid.fill_rect(3, 10, 5, 1, TileSolidity::OneWayPlatform);
    let _ = grid.set_tile(8, 13, TileSolidity::Hazard);

    Box::new(move || {
        let mut checks = Vec::with_capacity(4);

        let validators_ok = validate_grid_dims(16, 16).is_ok()
            && validate_grid_dims(0, 16) == Err(PhysicsError::InvalidGridDimensions)
            && validate_tile_size(DEFAULT_TILE_SUBPX).is_ok()
            && validate_body_dims(2048, 3072).is_ok()
            && validate_max_substeps(8).is_ok()
            && validate_jump_cut(1, 2).is_ok()
            && validate_move_dir(-1, 1).is_ok();
        checks.push(check("warrant contract validators", validators_ok));

        let cfg = KinematicConfig::default();
        let mut body =
            match KinematicBody2D::new(2 * DEFAULT_TILE_SUBPX, 11 * DEFAULT_TILE_SUBPX, 2048, 3072)
            {
                Ok(b) => b,
                Err(_) => {
                    checks.push(check("platformer sweep", false));
                    return checks;
                }
            };
        let mut platformer_ok = true;
        for tick in 0..16 {
            let inp = KinematicInput {
                move_x: 1,
                jump_pressed: tick == 4,
                jump_held: (4..10).contains(&tick),
                ..KinematicInput::default()
            };
            if step_body(&grid, &mut body, &cfg, inp).is_err() {
                platformer_ok = false;
                break;
            }
        }
        platformer_ok = platformer_ok && grid.body_overlaps_solid(&body) == Ok(false);
        checks.push(check("platformer sweep and non-overlap", platformer_ok));

        let mut td_body = match KinematicBody2D::new(
            2 * DEFAULT_TILE_SUBPX,
            2 * DEFAULT_TILE_SUBPX,
            2048,
            2048,
        ) {
            Ok(b) => b,
            Err(_) => {
                checks.push(check("topdown sweep", false));
                return checks;
            }
        };
        let td_ok = step_topdown_body(
            &grid,
            &mut td_body,
            &cfg,
            KinematicInput {
                move_x: 1,
                move_y: 1,
                ..KinematicInput::default()
            },
        )
        .is_ok()
            && grid.body_overlaps_solid(&td_body) == Ok(false);
        checks.push(check("topdown 8-way wall sliding", td_ok));

        let bad_cfg = KinematicConfig {
            jump_cut_den: 0,
            ..cfg
        };
        let snap = body;
        let hostile_ok = step_body(&grid, &mut body, &bad_cfg, KinematicInput::default()).is_err()
            && body == snap;
        checks.push(check("hostile config rejected atomically", hostile_ok));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/physics2d-kinematic",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
