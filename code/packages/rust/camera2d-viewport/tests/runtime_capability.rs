//! Runtime capability conformance gate (`VER08b`) for `camera2d-viewport`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! All camera structs are `Copy` and stack-allocated prior to arming `Rings::ALL`
//! seccomp + Landlock sandboxing.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use camera2d_viewport::{
    px_to_subpx, validate_nonneg_subpx, validate_parallax_den, validate_smooth_fraction,
    validate_tile_size, validate_viewport_dim, validate_world_bounds_axis, Camera2D, CameraConfig,
    CameraError, ParallaxLayer, ViewportRect, WorldBounds, MAX_TRAUMA,
};
use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    std::panic::set_hook(Box::new(|_| {}));

    let vp = ViewportRect::new(320, 240).expect("viewport");
    let bounds = WorldBounds::from_pixels(0, 0, 2048, 1024).expect("bounds");
    let cfg = CameraConfig::new(vp, bounds, 4096, 4096, 8192, 0, 1, 4, 8, 8192).expect("cfg");
    let layer = ParallaxLayer::new(1, 2, 1, 4, 256, 128).expect("layer");

    Box::new(move || {
        let mut checks = Vec::with_capacity(5);

        let validators_ok = validate_viewport_dim(320).is_ok()
            && validate_viewport_dim(0) == Err(CameraError::InvalidViewport)
            && validate_world_bounds_axis(-100, 100).is_ok()
            && validate_world_bounds_axis(10, 10) == Err(CameraError::InvalidWorldBounds)
            && validate_smooth_fraction(1, 4).is_ok()
            && validate_smooth_fraction(1, 0) == Err(CameraError::InvalidSmoothing)
            && validate_nonneg_subpx(0).is_ok()
            && validate_tile_size(16).is_ok()
            && validate_parallax_den(2).is_ok();
        checks.push(check("warrant contract validators", validators_ok));

        let mut cam = match Camera2D::new(cfg, 0x5EED) {
            Ok(c) => c,
            Err(_) => {
                checks.push(check("camera init", false));
                return checks;
            }
        };

        let tx = px_to_subpx(500).unwrap_or(0);
        let ty = px_to_subpx(350).unwrap_or(0);
        cam.snap_to_target(tx, ty);
        cam.add_trauma(MAX_TRAUMA);
        cam.step(tx + 2048, ty, 1, 0);

        let (sx, sy) = cam.world_to_screen_px(tx, ty);
        let roundtrip_ok = cam.screen_to_world_subpx(sx, sy) == Ok((tx, ty));
        checks.push(check("camera step and roundtrip", roundtrip_ok));

        let cull_ok = matches!(cam.visible_tile_range(16, 16, 128, 64, 1), Ok(r) if !r.is_empty())
            && matches!(cam.is_aabb_visible(tx, ty, tx + 256, ty + 256), Ok(true));
        checks.push(check("viewport tile and aabb culling", cull_ok));

        let parallax_ok = matches!(cam.parallax_scroll_px(&layer), Ok((x, y)) if (0..256).contains(&x) && (0..128).contains(&y));
        checks.push(check("parallax scroll", parallax_ok));

        let hostile_rejected = ViewportRect::new(0, 10).is_err()
            && cam.visible_tile_range(0, 16, 10, 10, 0).is_err()
            && ParallaxLayer::new(1, 0, 1, 1, 0, 0).is_err();
        checks.push(check("hostile parameters rejected", hostile_rejected));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/camera2d-viewport",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
