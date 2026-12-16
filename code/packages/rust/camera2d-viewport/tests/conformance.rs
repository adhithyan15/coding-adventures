//! Conformance test suite for `camera2d-viewport` (`ITEM-29a`).

#![forbid(unsafe_code)]

use camera2d_viewport::{
    px_to_subpx, subpx_to_px_floor, validate_nonneg_subpx, validate_parallax_den,
    validate_smooth_fraction, validate_tile_size, validate_viewport_dim,
    validate_world_bounds_axis, Camera2D, CameraConfig, CameraError, ParallaxLayer, TileRange,
    ViewportRect, WorldBounds, MAX_CAMERA_BYTES, MAX_SMOOTH_DEN, MAX_TRAUMA, MAX_VIEWPORT_DIM,
    SUBPX_PER_PX,
};

fn base_config() -> CameraConfig {
    let vp = ViewportRect::new(320, 240).unwrap();
    let bounds = WorldBounds::from_pixels(0, 0, 2000, 1000).unwrap();
    CameraConfig::new(vp, bounds, 0, 0, 0, 0, 1, 1, 0, 0).unwrap()
}

#[test]
fn struct_footprint_and_copy_semantics() {
    assert!(core::mem::size_of::<Camera2D>() <= MAX_CAMERA_BYTES);
    let cfg = base_config();
    let cam = Camera2D::new(cfg, 42).unwrap();
    let copy = cam;
    assert_eq!(cam, copy);
}

#[test]
fn warrant_scalar_validators_match_domain_boundaries() {
    assert_eq!(validate_viewport_dim(1), Ok(true));
    assert_eq!(validate_viewport_dim(MAX_VIEWPORT_DIM), Ok(true));
    assert_eq!(validate_viewport_dim(0), Err(CameraError::InvalidViewport));
    assert_eq!(
        validate_viewport_dim(MAX_VIEWPORT_DIM + 1),
        Err(CameraError::InvalidViewport)
    );

    assert_eq!(validate_world_bounds_axis(i32::MIN, i32::MAX), Ok(true));
    assert_eq!(validate_world_bounds_axis(-10, -9), Ok(true));
    assert_eq!(
        validate_world_bounds_axis(0, 0),
        Err(CameraError::InvalidWorldBounds)
    );
    assert_eq!(
        validate_world_bounds_axis(10, 9),
        Err(CameraError::InvalidWorldBounds)
    );

    assert_eq!(validate_smooth_fraction(1, 1), Ok(true));
    assert_eq!(validate_smooth_fraction(1, MAX_SMOOTH_DEN), Ok(true));
    assert_eq!(
        validate_smooth_fraction(MAX_SMOOTH_DEN, MAX_SMOOTH_DEN),
        Ok(true)
    );
    assert_eq!(
        validate_smooth_fraction(1, 0),
        Err(CameraError::InvalidSmoothing)
    );
    assert_eq!(
        validate_smooth_fraction(0, 4),
        Err(CameraError::InvalidSmoothing)
    );
    assert_eq!(
        validate_smooth_fraction(5, 4),
        Err(CameraError::InvalidSmoothing)
    );
    assert_eq!(
        validate_smooth_fraction(1, MAX_SMOOTH_DEN + 1),
        Err(CameraError::InvalidSmoothing)
    );

    assert_eq!(validate_nonneg_subpx(0), Ok(true));
    assert_eq!(validate_nonneg_subpx(i32::MAX), Ok(true));
    assert_eq!(validate_nonneg_subpx(-1), Err(CameraError::InvalidDeadzone));

    assert_eq!(validate_tile_size(1), Ok(true));
    assert_eq!(validate_tile_size(u16::MAX), Ok(true));
    assert_eq!(validate_tile_size(0), Err(CameraError::InvalidTileSize));

    assert_eq!(validate_parallax_den(1), Ok(true));
    assert_eq!(validate_parallax_den(u16::MAX), Ok(true));
    assert_eq!(
        validate_parallax_den(0),
        Err(CameraError::InvalidParallaxDenominator)
    );
}

#[test]
fn deadzone_stillness_and_edge_push() {
    let vp = ViewportRect::new(320, 240).unwrap();
    let bounds = WorldBounds::from_pixels(0, 0, 2000, 1000).unwrap();
    // Deadzone: 64px wide (16_384 subpx) x 32px tall (8_192 subpx).
    let cfg = CameraConfig::new(
        vp,
        bounds,
        px_to_subpx(64).unwrap(),
        px_to_subpx(32).unwrap(),
        0,
        0,
        1,
        1,
        0,
        0,
    )
    .unwrap();
    let mut cam = Camera2D::new(cfg, 1).unwrap();
    let start = (px_to_subpx(500).unwrap(), px_to_subpx(400).unwrap());
    cam.snap_to_target(start.0, start.1);
    let initial_center = cam.center_subpx();
    let initial_origin = cam.pixel_origin();

    // Target wanders inside [-32px, +32px] x [-16px, +16px]: camera must stay completely still.
    for (dx_px, dy_px) in [
        (0, 0),
        (32, 16),
        (-32, -16),
        (15, -10),
        (-31, 15),
        (32, -16),
    ] {
        cam.step(
            start.0 + px_to_subpx(dx_px).unwrap(),
            start.1 + px_to_subpx(dy_px).unwrap(),
            0,
            0,
        );
        assert_eq!(cam.center_subpx(), initial_center);
        assert_eq!(cam.pixel_origin(), initial_origin);
    }

    // Target crosses right deadzone boundary by 10 pixels -> camera shifts by +10 pixels.
    cam.step(start.0 + px_to_subpx(42).unwrap(), start.1, 0, 0);
    assert_eq!(
        cam.center_subpx(),
        (start.0 + px_to_subpx(10).unwrap(), start.1)
    );
    assert_eq!(
        cam.pixel_origin(),
        (initial_origin.0 + 10, initial_origin.1)
    );
}

#[test]
fn smooth_follow_convergence_monotonic_without_overshoot() {
    let vp = ViewportRect::new(320, 240).unwrap();
    let bounds = WorldBounds::from_pixels(0, 0, 4000, 4000).unwrap();
    let cfg = CameraConfig::new(vp, bounds, 0, 0, 0, 0, 1, 4, 0, 0).unwrap();
    let mut cam = Camera2D::new(cfg, 7).unwrap();
    cam.snap_to_target(px_to_subpx(400).unwrap(), px_to_subpx(400).unwrap());

    let goal = (
        px_to_subpx(900).unwrap() + 137,
        px_to_subpx(600).unwrap() - 91,
    );
    let mut prev_dist = i64::MAX;
    for _ in 0..200 {
        cam.step(goal.0, goal.1, 0, 0);
        let (cx, cy) = cam.center_subpx();
        assert!(cx <= goal.0, "must never overshoot X");
        assert!(cy <= goal.1, "must never overshoot Y");
        let dist = i64::from(goal.0 - cx).abs() + i64::from(goal.1 - cy).abs();
        if dist == 0 {
            break;
        }
        assert!(dist < prev_dist, "distance must strictly decrease");
        prev_dist = dist;
    }
    assert_eq!(cam.center_subpx(), goal);
}

#[test]
fn lookahead_lead_and_flip() {
    let vp = ViewportRect::new(320, 240).unwrap();
    let bounds = WorldBounds::from_pixels(0, 0, 2000, 1000).unwrap();
    let look_x = px_to_subpx(48).unwrap();
    let look_y = px_to_subpx(24).unwrap();
    let cfg = CameraConfig::new(vp, bounds, 0, 0, look_x, look_y, 1, 1, 0, 0).unwrap();
    let mut cam = Camera2D::new(cfg, 99).unwrap();

    let player = (px_to_subpx(800).unwrap(), px_to_subpx(500).unwrap());
    // Facing right (+1, 0) leads ahead by +48px.
    cam.step(player.0, player.1, 1, 0);
    assert_eq!(cam.center_subpx(), (player.0 + look_x, player.1));

    // Flipping facing to left (-1, -1) flips lookahead cleanly.
    cam.step(player.0, player.1, -1, -1);
    assert_eq!(cam.center_subpx(), (player.0 - look_x, player.1 - look_y));

    // Neutral facing (0, 0) centers on player.
    cam.step(player.0, player.1, 0, 0);
    assert_eq!(cam.center_subpx(), player);
}

#[test]
fn world_bounds_clamp_including_smaller_than_viewport() {
    // 1. World larger than viewport clamps top-left and bottom-right.
    let vp = ViewportRect::new(320, 240).unwrap();
    let bounds = WorldBounds::from_pixels(0, 0, 640, 480).unwrap();
    let cfg = CameraConfig::new(vp, bounds, 0, 0, 0, 0, 1, 1, 0, 0).unwrap();
    let mut cam = Camera2D::new(cfg, 0).unwrap();

    cam.snap_to_target(px_to_subpx(-500).unwrap(), px_to_subpx(-500).unwrap());
    assert_eq!(cam.pixel_origin(), (0, 0));

    cam.snap_to_target(px_to_subpx(5000).unwrap(), px_to_subpx(5000).unwrap());
    assert_eq!(cam.pixel_origin(), (320, 240));

    // 2. World smaller than viewport centers cleanly without oscillation or overflow.
    let small_bounds = WorldBounds::from_pixels(100, 50, 260, 150).unwrap(); // 160x100 world inside 320x240 vp
    let small_cfg = CameraConfig::new(vp, small_bounds, 0, 0, 0, 0, 1, 4, 0, 0).unwrap();
    let mut small_cam = Camera2D::new(small_cfg, 0).unwrap();
    // Midpoint is (180 px, 100 px) -> origin is (180 - 160, 100 - 120) = (20, -20).
    assert_eq!(
        small_cam.center_subpx(),
        (px_to_subpx(180).unwrap(), px_to_subpx(100).unwrap())
    );
    assert_eq!(small_cam.pixel_origin(), (20, -20));

    for t in [-10_000, 0, 10_000] {
        small_cam.step(px_to_subpx(t).unwrap(), px_to_subpx(t).unwrap(), 1, -1);
        assert_eq!(
            small_cam.center_subpx(),
            (px_to_subpx(180).unwrap(), px_to_subpx(100).unwrap())
        );
        assert_eq!(small_cam.pixel_origin(), (20, -20));
    }
}

#[test]
fn deterministic_trauma_shake_decay_and_seed_bit_identity() {
    let vp = ViewportRect::new(320, 240).unwrap();
    let bounds = WorldBounds::from_pixels(0, 0, 2000, 1000).unwrap();
    let cfg = CameraConfig::new(vp, bounds, 0, 0, 0, 0, 1, 1, 16, 16_384).unwrap();

    let mut cam_a = Camera2D::new(cfg, 0xCAFE_BABE_1234_5678).unwrap();
    let mut cam_b = Camera2D::new(cfg, 0xCAFE_BABE_1234_5678).unwrap();
    let mut cam_c = Camera2D::new(cfg, 0xDEAD_BEEF_0000_0001).unwrap();

    let target = (px_to_subpx(600).unwrap(), px_to_subpx(400).unwrap());
    cam_a.snap_to_target(target.0, target.1);
    cam_b.snap_to_target(target.0, target.1);
    cam_c.snap_to_target(target.0, target.1);

    cam_a.add_trauma(MAX_TRAUMA);
    cam_b.add_trauma(MAX_TRAUMA);
    cam_c.add_trauma(MAX_TRAUMA);

    let mut saw_nonzero_shake = false;
    let mut diff_seed_diverged = false;
    for _ in 0..8 {
        cam_a.step(target.0, target.1, 0, 0);
        cam_b.step(target.0, target.1, 0, 0);
        cam_c.step(target.0, target.1, 0, 0);

        // Identical seeds produce bit-exact results on every tick.
        assert_eq!(cam_a.shake_offset_subpx(), cam_b.shake_offset_subpx());
        assert_eq!(cam_a.pixel_origin(), cam_b.pixel_origin());
        assert_eq!(cam_a.trauma(), cam_b.trauma());

        // Shake offset stays within ±shake_max_px of unshaken_pixel_origin.
        let (ox, oy) = cam_a.pixel_origin();
        let (ux, uy) = cam_a.unshaken_pixel_origin();
        assert!((ox - ux).abs() <= 16);
        assert!((oy - uy).abs() <= 16);

        if cam_a.shake_offset_subpx() != (0, 0) {
            saw_nonzero_shake = true;
        }
        if cam_a.shake_offset_subpx() != cam_c.shake_offset_subpx() {
            diff_seed_diverged = true;
        }
    }

    assert!(saw_nonzero_shake);
    assert!(diff_seed_diverged);
    // After 4 ticks of 16_384 decay from 65_535, trauma hits 0 and shake stops.
    assert_eq!(cam_a.trauma(), 0);
    assert_eq!(cam_a.shake_offset_subpx(), (0, 0));
    assert_eq!(cam_a.pixel_origin(), cam_a.unshaken_pixel_origin());
}

#[test]
fn pixel_snapping_prevents_subpixel_shimmer() {
    let cfg = base_config();
    let mut cam = Camera2D::new(cfg, 0).unwrap();
    // Place camera origin at pixel 100 + 128 subpx (100.5 px): floors to 100 px.
    let cx = px_to_subpx(100 + 160).unwrap() + 128;
    let cy = px_to_subpx(100 + 120).unwrap() + 200;
    cam.snap_to_target(cx, cy);
    assert_eq!(cam.pixel_origin(), (100, 100));

    // A stationary sprite at world pixel 150 + 200 subpx also snaps to 150 px -> screen x = 50.
    assert_eq!(
        cam.world_to_screen_px(px_to_subpx(150).unwrap() + 200, px_to_subpx(120).unwrap()),
        (50, 20)
    );

    // Negative subpixel flooring via div_euclid.
    assert_eq!(subpx_to_px_floor(-1), -1);
    assert_eq!(subpx_to_px_floor(-SUBPX_PER_PX), -1);
    assert_eq!(subpx_to_px_floor(-SUBPX_PER_PX - 1), -2);
}

#[test]
fn parallax_layer_ratios_and_negative_coord_wrapping() {
    let half_wrapped = ParallaxLayer::new(1, 2, 1, 4, 256, 128).unwrap();
    assert_eq!(half_wrapped.scroll_from_origin_px(100, 80), Ok((50, 20)));
    assert_eq!(half_wrapped.scroll_from_origin_px(600, 600), Ok((44, 22)));
    // Negative camera coordinates wrap cleanly into [0, wrap_px).
    assert_eq!(
        half_wrapped.scroll_from_origin_px(-2, -4),
        Ok(((-1_i64).rem_euclid(256), (-1_i64).rem_euclid(128)))
    );

    // Unwrapped layer with camera at negative pixel origin (via smaller-than-viewport world).
    let vp = ViewportRect::new(320, 240).unwrap();
    let small_bounds = WorldBounds::from_pixels(0, 0, 100, 100).unwrap();
    let cfg = CameraConfig::new(vp, small_bounds, 0, 0, 0, 0, 1, 1, 0, 0).unwrap();
    let cam = Camera2D::new(cfg, 0).unwrap();
    assert_eq!(cam.pixel_origin(), (-110, -70));
    let layer = ParallaxLayer::new(1, 2, -1, 2, 0, 0).unwrap();
    assert_eq!(cam.parallax_scroll_px(&layer), Ok((-55, 35)));
}

#[test]
fn visible_tile_range_aabb_and_screen_roundtrip() {
    let vp = ViewportRect::new(320, 240).unwrap();
    let bounds = WorldBounds::from_pixels(-64, -64, 2048, 2048).unwrap();
    let cfg = CameraConfig::new(vp, bounds, 0, 0, 0, 0, 1, 1, 0, 0).unwrap();
    let mut cam = Camera2D::new(cfg, 0).unwrap();

    cam.snap_to_target(px_to_subpx(160).unwrap(), px_to_subpx(120).unwrap());
    assert_eq!(cam.pixel_origin(), (0, 0));

    // Exact 20x15 16px tiles without padding.
    assert_eq!(
        cam.visible_tile_range(16, 16, 64, 64, 0),
        Ok(TileRange {
            min_tx: 0,
            max_tx: 20,
            min_ty: 0,
            max_ty: 15,
        })
    );

    // With 2-tile padding clamped to [0..64, 0..64].
    assert_eq!(
        cam.visible_tile_range(16, 16, 64, 64, 2),
        Ok(TileRange {
            min_tx: 0,
            max_tx: 22,
            min_ty: 0,
            max_ty: 17,
        })
    );

    // Half-open AABB agrees with visible_tile_range boundary (tile 20 starts at 320px -> invisible).
    assert_eq!(
        cam.is_aabb_visible(
            px_to_subpx(319).unwrap(),
            0,
            px_to_subpx(336).unwrap(),
            px_to_subpx(16).unwrap()
        ),
        Ok(true)
    );
    assert_eq!(
        cam.is_aabb_visible(
            px_to_subpx(320).unwrap(),
            0,
            px_to_subpx(336).unwrap(),
            px_to_subpx(16).unwrap()
        ),
        Ok(false)
    );

    // world_to_screen_px <-> screen_to_world_subpx exact round-trip for pixel-aligned coords.
    cam.snap_to_target(px_to_subpx(500).unwrap(), px_to_subpx(400).unwrap());
    let wx = px_to_subpx(420).unwrap();
    let wy = px_to_subpx(315).unwrap();
    let (sx, sy) = cam.world_to_screen_px(wx, wy);
    assert_eq!(cam.screen_to_world_subpx(sx, sy), Ok((wx, wy)));
}
