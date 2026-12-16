//! Hostile-input security regression and seeded 2,000-case fuzz suite for `camera2d-viewport`.
//!
//! Covers:
//! - `CWE-190`: `i32::MIN` / `i32::MAX` targets, world bounds, `px_to_subpx`, `screen_to_world_subpx`,
//!   and parallax coordinates with zero integer overflow or panic
//! - `CWE-400` / `CWE-369` / `CWE-20`: `0` / `> 4096` viewports, `smooth_den == 0` / `> 1024`,
//!   `smooth_num == 0` / `> smooth_den`, `min >= max` world bounds, negative deadzones/lookahead,
//!   `tile_size == 0`, `scroll_den == 0`, inverted AABBs
//! - Atomic rollback on `Err` for `Camera2D::set_config`
//! - Seeded 2,000-case hostile fuzz campaign (`SplitMix64`) proving camera center stays strictly
//!   within clamped world bounds and never panics

#![forbid(unsafe_code)]

use camera2d_viewport::{
    px_to_subpx, Camera2D, CameraConfig, CameraError, ParallaxLayer, ViewportRect, WorldBounds,
    MAX_SMOOTH_DEN, MAX_VIEWPORT_DIM, SUBPX_PER_PX,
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

    fn next_i32_hostile(&mut self) -> i32 {
        match self.next_u64() % 10 {
            0 => i32::MIN,
            1 => i32::MAX,
            2 => i32::MIN + 1,
            3 => i32::MAX - 1,
            4 => 0,
            5 => -1,
            6 => 1,
            _ => self.next_u64() as i32,
        }
    }

    fn next_u16(&mut self) -> u16 {
        (self.next_u64() >> 48) as u16
    }

    fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }
}

#[test]
fn cwe190_extreme_i32_bounds_targets_and_parallax_never_overflow() {
    let vp = ViewportRect::new(MAX_VIEWPORT_DIM, MAX_VIEWPORT_DIM).unwrap();
    let max_bounds = WorldBounds::new(i32::MIN, i32::MIN, i32::MAX, i32::MAX).unwrap();
    assert_eq!(
        max_bounds.width_subpx(),
        i64::from(i32::MAX) - i64::from(i32::MIN)
    );
    assert_eq!(
        max_bounds.height_subpx(),
        i64::from(i32::MAX) - i64::from(i32::MIN)
    );

    let cfg = CameraConfig::new(
        vp,
        max_bounds,
        i32::MAX,
        i32::MAX,
        i32::MAX,
        i32::MAX,
        1,
        MAX_SMOOTH_DEN,
        u16::MAX,
        0,
    )
    .unwrap();
    let mut cam = Camera2D::new(cfg, 0).unwrap();
    cam.add_trauma(u16::MAX);

    for (tx, ty, dx, dy) in [
        (i32::MIN, i32::MIN, -128_i8, -128_i8),
        (i32::MAX, i32::MAX, 127, 127),
        (i32::MIN, i32::MAX, -1, 1),
        (i32::MAX, i32::MIN, 1, -1),
    ] {
        cam.step(tx, ty, dx, dy);
        let (cx, cy) = cam.center_subpx();
        let half_vp = i64::from(MAX_VIEWPORT_DIM) * i64::from(SUBPX_PER_PX) / 2;
        assert!(
            (i64::from(i32::MIN) + half_vp..=i64::from(i32::MAX) - half_vp)
                .contains(&i64::from(cx))
        );
        assert!(
            (i64::from(i32::MIN) + half_vp..=i64::from(i32::MAX) - half_vp)
                .contains(&i64::from(cy))
        );
        let _ = cam.pixel_origin();
        let _ = cam.world_to_screen_px(i32::MIN, i32::MAX);
        let _ = cam.visible_tile_range(1, 1, u32::MAX, u32::MAX, u16::MAX);
        let _ = cam.is_aabb_visible(i32::MIN, i32::MIN, i32::MAX, i32::MAX);
    }

    cam.snap_to_target(i32::MIN, i32::MAX);
    cam.snap_to_target(i32::MAX, i32::MIN);

    // px_to_subpx and screen_to_world_subpx catch overflow cleanly.
    assert_eq!(px_to_subpx(i32::MAX), Err(CameraError::ArithmeticOverflow));
    assert_eq!(px_to_subpx(i32::MIN), Err(CameraError::ArithmeticOverflow));
    assert_eq!(
        cam.screen_to_world_subpx(i32::MAX, 0),
        Err(CameraError::ArithmeticOverflow)
    );
    assert_eq!(
        cam.screen_to_world_subpx(0, i32::MIN),
        Err(CameraError::ArithmeticOverflow)
    );

    // Parallax math handles i32::MIN / i32::MAX origins and numerators without overflow.
    let extreme_layer = ParallaxLayer::new(i32::MIN, 1, i32::MAX, 1, 0, 0).unwrap();
    assert_eq!(
        extreme_layer.scroll_from_origin_px(i32::MIN, i32::MAX),
        Ok((
            i64::from(i32::MIN) * i64::from(i32::MIN),
            i64::from(i32::MAX) * i64::from(i32::MAX),
        ))
    );
    let wrapped_extreme = ParallaxLayer::new(i32::MIN, 1, i32::MAX, 1, 512, 512).unwrap();
    let (wx, wy) = wrapped_extreme
        .scroll_from_origin_px(i32::MIN, i32::MAX)
        .unwrap();
    assert!((0..512).contains(&wx));
    assert!((0..512).contains(&wy));
}

#[test]
fn cwe400_cwe369_invalid_configs_and_atomic_rollback() {
    assert_eq!(ViewportRect::new(0, 240), Err(CameraError::InvalidViewport));
    assert_eq!(ViewportRect::new(320, 0), Err(CameraError::InvalidViewport));
    assert_eq!(
        ViewportRect::new(MAX_VIEWPORT_DIM + 1, 240),
        Err(CameraError::InvalidViewport)
    );
    assert_eq!(
        ViewportRect::new(320, u16::MAX),
        Err(CameraError::InvalidViewport)
    );

    assert_eq!(
        WorldBounds::new(100, 0, 100, 200),
        Err(CameraError::InvalidWorldBounds)
    );
    assert_eq!(
        WorldBounds::new(0, 100, 200, 100),
        Err(CameraError::InvalidWorldBounds)
    );
    assert_eq!(
        WorldBounds::new(200, 0, 100, 200),
        Err(CameraError::InvalidWorldBounds)
    );

    let vp = ViewportRect::new(320, 240).unwrap();
    let bounds = WorldBounds::new(0, 0, 10_000, 10_000).unwrap();

    assert_eq!(
        CameraConfig::new(vp, bounds, 0, 0, 0, 0, 1, 0, 0, 0),
        Err(CameraError::InvalidSmoothing)
    );
    assert_eq!(
        CameraConfig::new(vp, bounds, 0, 0, 0, 0, 0, 4, 0, 0),
        Err(CameraError::InvalidSmoothing)
    );
    assert_eq!(
        CameraConfig::new(vp, bounds, 0, 0, 0, 0, 5, 4, 0, 0),
        Err(CameraError::InvalidSmoothing)
    );
    assert_eq!(
        CameraConfig::new(vp, bounds, 0, 0, 0, 0, 1, MAX_SMOOTH_DEN + 1, 0, 0),
        Err(CameraError::InvalidSmoothing)
    );
    assert_eq!(
        CameraConfig::new(vp, bounds, -1, 0, 0, 0, 1, 1, 0, 0),
        Err(CameraError::InvalidDeadzone)
    );
    assert_eq!(
        CameraConfig::new(vp, bounds, 0, 0, 0, -1, 1, 1, 0, 0),
        Err(CameraError::InvalidLookahead)
    );

    assert_eq!(
        ParallaxLayer::new(1, 0, 1, 2, 0, 0),
        Err(CameraError::InvalidParallaxDenominator)
    );
    assert_eq!(
        ParallaxLayer::new(1, 2, 1, 0, 0, 0),
        Err(CameraError::InvalidParallaxDenominator)
    );

    let valid_cfg = CameraConfig::new(vp, bounds, 0, 0, 0, 0, 1, 4, 8, 100).unwrap();
    let mut cam = Camera2D::new(valid_cfg, 123).unwrap();
    cam.snap_to_target(5000, 5000);
    let snap = cam;

    let mut bad_cfg = valid_cfg;
    bad_cfg.smooth_den = 0;
    assert_eq!(cam.set_config(bad_cfg), Err(CameraError::InvalidSmoothing));
    assert_eq!(cam, snap);

    let mut bad_vp_cfg = valid_cfg;
    bad_vp_cfg.viewport.width_px = 0;
    assert_eq!(
        cam.set_config(bad_vp_cfg),
        Err(CameraError::InvalidViewport)
    );
    assert_eq!(cam, snap);

    assert_eq!(
        cam.visible_tile_range(0, 16, 10, 10, 0),
        Err(CameraError::InvalidTileSize)
    );
    assert_eq!(
        cam.visible_tile_range(16, 0, 10, 10, 0),
        Err(CameraError::InvalidTileSize)
    );
    assert_eq!(
        cam.is_aabb_visible(10, 0, 9, 10),
        Err(CameraError::InvalidAabb)
    );
    assert_eq!(
        cam.is_aabb_visible(0, 10, 10, 9),
        Err(CameraError::InvalidAabb)
    );
}

#[test]
fn hostile_fuzz_campaign_2000_cases() {
    let mut rng = SplitMix64(0x4341_4D32_445F_2000);

    let mut active_cam = Camera2D::new(
        CameraConfig::new(
            ViewportRect::new(320, 240).unwrap(),
            WorldBounds::from_pixels(-1000, -1000, 1000, 1000).unwrap(),
            1024,
            1024,
            2048,
            2048,
            1,
            8,
            16,
            2000,
        )
        .unwrap(),
        0x1234_5678_9ABC_DEF0,
    )
    .unwrap();

    for i in 0..2_000_u64 {
        let vw = rng.next_u16();
        let vh = rng.next_u16();
        let min_x = rng.next_i32_hostile();
        let max_x = rng.next_i32_hostile();
        let min_y = rng.next_i32_hostile();
        let max_y = rng.next_i32_hostile();
        let dz_w = rng.next_i32_hostile();
        let dz_h = rng.next_i32_hostile();
        let la_x = rng.next_i32_hostile();
        let la_y = rng.next_i32_hostile();
        let s_num = rng.next_u16();
        let s_den = rng.next_u16();
        let shake = rng.next_u16();
        let decay = rng.next_u16();

        if let (Ok(vp), Ok(wb)) = (
            ViewportRect::new(vw, vh),
            WorldBounds::new(min_x, min_y, max_x, max_y),
        ) {
            if let Ok(cfg) =
                CameraConfig::new(vp, wb, dz_w, dz_h, la_x, la_y, s_num, s_den, shake, decay)
            {
                let snap = active_cam;
                if active_cam.set_config(cfg).is_err() {
                    assert_eq!(active_cam, snap);
                }
            }
        }

        // Occasionally inject a smaller-than-viewport world to fuzz centering too.
        if i % 10 == 0 {
            let small = CameraConfig::new(
                ViewportRect::new(320, 240).unwrap(),
                WorldBounds::new(-5000, -5000, 5000, 5000).unwrap(),
                512,
                512,
                1024,
                1024,
                1,
                4,
                8,
                500,
            )
            .unwrap();
            let _ = active_cam.set_config(small);
        }

        if i % 7 == 0 {
            active_cam.add_trauma(rng.next_u16());
        }

        let tx = rng.next_i32_hostile();
        let ty = rng.next_i32_hostile();
        let dir_x = rng.next_u64() as i8;
        let dir_y = (rng.next_u64() >> 8) as i8;
        if i % 25 == 0 {
            active_cam.snap_to_target(tx, ty);
        } else {
            active_cam.step(tx, ty, dir_x, dir_y);
        }

        // Core invariant: camera center ALWAYS stays within clamped world bounds.
        let cfg = active_cam.config();
        let (cx, cy) = active_cam.center_subpx();
        assert!(cx >= cfg.bounds.min_x && cx <= cfg.bounds.max_x);
        assert!(cy >= cfg.bounds.min_y && cy <= cfg.bounds.max_y);

        let vw_subpx = i64::from(cfg.viewport.width_px) * i64::from(SUBPX_PER_PX);
        let vh_subpx = i64::from(cfg.viewport.height_px) * i64::from(SUBPX_PER_PX);
        if cfg.bounds.width_subpx() > vw_subpx {
            assert!(i64::from(cx) >= i64::from(cfg.bounds.min_x) + vw_subpx / 2);
            assert!(i64::from(cx) <= i64::from(cfg.bounds.max_x) - vw_subpx / 2);
        } else {
            let mid_x = (i64::from(cfg.bounds.min_x) + i64::from(cfg.bounds.max_x)).div_euclid(2);
            assert_eq!(i64::from(cx), mid_x);
        }
        if cfg.bounds.height_subpx() > vh_subpx {
            assert!(i64::from(cy) >= i64::from(cfg.bounds.min_y) + vh_subpx / 2);
            assert!(i64::from(cy) <= i64::from(cfg.bounds.max_y) - vh_subpx / 2);
        } else {
            let mid_y = (i64::from(cfg.bounds.min_y) + i64::from(cfg.bounds.max_y)).div_euclid(2);
            assert_eq!(i64::from(cy), mid_y);
        }

        // Shake offset bound on pixel_origin.
        let (ox, oy) = active_cam.pixel_origin();
        let (ux, uy) = active_cam.unshaken_pixel_origin();
        assert!((i64::from(ox) - i64::from(ux)).abs() <= i64::from(cfg.shake_max_px));
        assert!((i64::from(oy) - i64::from(uy)).abs() <= i64::from(cfg.shake_max_px));

        // Tile range invariant.
        let tw = rng.next_u16();
        let th = rng.next_u16();
        let gw = rng.next_u32();
        let gh = rng.next_u32();
        let pad = rng.next_u16();
        if let Ok(tr) = active_cam.visible_tile_range(tw, th, gw, gh, pad) {
            assert!(tr.min_tx <= tr.max_tx && tr.max_tx <= gw);
            assert!(tr.min_ty <= tr.max_ty && tr.max_ty <= gh);
        }

        // Parallax invariant.
        let wrap_w = rng.next_u32();
        let wrap_h = rng.next_u32();
        if let Ok(layer) = ParallaxLayer::new(
            rng.next_i32_hostile(),
            rng.next_u16(),
            rng.next_i32_hostile(),
            rng.next_u16(),
            wrap_w,
            wrap_h,
        ) {
            let (sx, sy) = active_cam.parallax_scroll_px(&layer).unwrap();
            if wrap_w > 0 {
                assert!(sx >= 0 && sx < i64::from(wrap_w));
            }
            if wrap_h > 0 {
                assert!(sy >= 0 && sy < i64::from(wrap_h));
            }
        }

        let _ = active_cam.world_to_screen_px(rng.next_i32_hostile(), rng.next_i32_hostile());
        let _ = active_cam.screen_to_world_subpx(rng.next_i32_hostile(), rng.next_i32_hostile());
        let _ = active_cam.is_aabb_visible(
            rng.next_i32_hostile(),
            rng.next_i32_hostile(),
            rng.next_i32_hostile(),
            rng.next_i32_hostile(),
        );
    }
}
