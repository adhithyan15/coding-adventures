//! Runtime capability conformance gate (`VER08b`) for `lighting2d-visibility`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Pre-allocates a compact 32x32 `VisibilityGrid` (`< 100 KiB`, strictly `< 1 MiB`)
//! during Phase A setup prior to arming `Rings::ALL` seccomp + Landlock sandboxing
//! so glibc never issues `mremap` or dynamic allocations during the sandboxed
//! Phase B exercise.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use lighting2d_visibility::{
    validate_coord, validate_fov_radius, validate_grid_dims, validate_light_count,
    validate_light_radius, CellOpacity, LightCombineMode, LightSource, VisibilityError,
    VisibilityGrid, VisibilityState, MAX_FOV_RADIUS, MAX_LIGHT_RADIUS, MAX_LIGHT_SOURCES,
    MAX_WIDTH,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    std::panic::set_hook(Box::new(|_| {}));

    // Pre-allocate compact 32x32 grid + scratch (< 100 KiB) during Phase A before sandboxing.
    let mut grid = VisibilityGrid::new(32, 32).expect("grid");
    let _ = grid.set_opacity(10, 10, CellOpacity::Opaque);
    let _ = grid.set_opacity(10, 11, CellOpacity::Opaque);
    let _ = grid.set_opacity(11, 10, CellOpacity::Opaque);

    let lights = [
        LightSource::new(6, 6, 8, 220, 20),
        LightSource::new(20, 20, 6, 180, 25),
    ];

    Box::new(move || {
        let mut checks = Vec::with_capacity(4);

        let validators_ok = validate_grid_dims(256, 256).is_ok()
            && validate_grid_dims(0, 1) == Err(VisibilityError::InvalidDimensions)
            && validate_grid_dims(MAX_WIDTH + 1, 1) == Err(VisibilityError::InvalidDimensions)
            && validate_fov_radius(MAX_FOV_RADIUS).is_ok()
            && validate_fov_radius(MAX_FOV_RADIUS + 1) == Err(VisibilityError::FovRadiusTooLarge)
            && validate_light_radius(MAX_LIGHT_RADIUS).is_ok()
            && validate_light_radius(MAX_LIGHT_RADIUS + 1)
                == Err(VisibilityError::LightRadiusTooLarge)
            && validate_light_count(MAX_LIGHT_SOURCES).is_ok()
            && validate_light_count(MAX_LIGHT_SOURCES + 1)
                == Err(VisibilityError::TooManyLightSources)
            && validate_coord(31, 31, 32, 32).is_ok()
            && validate_coord(32, 0, 32, 32) == Err(VisibilityError::OutOfBounds);
        checks.push(check("warrant contract validators", validators_ok));

        grid.reset_fog();
        let fov_ok = grid.compute_fov(9, 9, 10).is_ok()
            && grid.visibility(9, 9) == Ok(VisibilityState::Visible)
            && grid.visibility(11, 11) == Ok(VisibilityState::Unexplored);
        checks.push(check("symmetric shadowcasting FOV zero-alloc", fov_ok));

        let light_ok = grid
            .compute_lighting(&lights, LightCombineMode::SaturatingAdd)
            .is_ok()
            && grid.light_level(6, 6) == Ok(220)
            && grid.state_digest() != [0_u8; 32];
        checks.push(check("multi-source BFS lighting and digest", light_ok));

        let hostile_ok = grid.compute_fov(-1, 0, 4) == Err(VisibilityError::OutOfBounds)
            && grid.compute_fov(0, 0, MAX_FOV_RADIUS + 1)
                == Err(VisibilityError::FovRadiusTooLarge)
            && grid.compute_lighting(
                &[LightSource::new(0, 0, MAX_LIGHT_RADIUS + 1, 100, 10)],
                LightCombineMode::Max,
            ) == Err(VisibilityError::LightRadiusTooLarge);
        checks.push(check("hostile input bounds enforced", hostile_ok));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/lighting2d-visibility",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
