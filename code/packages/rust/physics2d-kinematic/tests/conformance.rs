//! Conformance and non-overlap invariant test suite for `physics2d-kinematic` (`ITEM-28`).

#![forbid(unsafe_code)]

use physics2d_kinematic::{
    compute_substep_count, step_body, step_topdown_body, validate_body_dims, validate_grid_dims,
    validate_jump_cut, validate_max_substeps, validate_move_dir, validate_tile_size,
    KinematicBody2D, KinematicConfig, KinematicInput, PhysicsError, TileColliderGrid, TileSolidity,
    DEFAULT_TILE_SUBPX, MAX_GRID_DIM, MAX_SUBSTEPS, MAX_TILE_SUBPX, SUBPX_PER_PX,
};

/// Independent brute-force non-overlap oracle against all `Solid` tiles in `grid`.
fn assert_no_solid_overlap(grid: &TileColliderGrid, body: &KinematicBody2D) {
    let s = i64::from(grid.tile_size_subpx());
    let bx0 = i64::from(body.x);
    let by0 = i64::from(body.y);
    let bx1 = bx0 + i64::from(body.w);
    let by1 = by0 + i64::from(body.h);

    for ty in 0..grid.height() {
        for tx in 0..grid.width() {
            if grid.get_tile(tx, ty).unwrap() == TileSolidity::Solid {
                let tx0 = i64::from(tx) * s;
                let ty0 = i64::from(ty) * s;
                let tx1 = tx0 + s;
                let ty1 = ty0 + s;
                let overlap_x = bx0 < tx1 && bx1 > tx0;
                let overlap_y = by0 < ty1 && by1 > ty0;
                assert!(
                    !(overlap_x && overlap_y),
                    "body [{bx0}, {bx1}) x [{by0}, {by1}) overlaps Solid tile ({tx}, {ty}) [{tx0}, {tx1}) x [{ty0}, {ty1})"
                );
            }
        }
    }
}

#[test]
fn warrant_scalar_validators_match_domain_boundaries() {
    assert_eq!(validate_grid_dims(1, 1), Ok(true));
    assert_eq!(validate_grid_dims(MAX_GRID_DIM, MAX_GRID_DIM), Ok(true));
    assert_eq!(
        validate_grid_dims(0, 8),
        Err(PhysicsError::InvalidGridDimensions)
    );
    assert_eq!(
        validate_grid_dims(8, 0),
        Err(PhysicsError::InvalidGridDimensions)
    );
    assert_eq!(
        validate_grid_dims(MAX_GRID_DIM + 1, 1),
        Err(PhysicsError::InvalidGridDimensions)
    );

    assert_eq!(validate_tile_size(1), Ok(true));
    assert_eq!(validate_tile_size(DEFAULT_TILE_SUBPX), Ok(true));
    assert_eq!(validate_tile_size(MAX_TILE_SUBPX), Ok(true));
    assert_eq!(validate_tile_size(0), Err(PhysicsError::InvalidTileSize));
    assert_eq!(validate_tile_size(-1), Err(PhysicsError::InvalidTileSize));
    assert_eq!(
        validate_tile_size(MAX_TILE_SUBPX + 1),
        Err(PhysicsError::InvalidTileSize)
    );

    assert_eq!(validate_body_dims(1, 1), Ok(true));
    assert_eq!(validate_body_dims(3072, 6144), Ok(true));
    assert_eq!(
        validate_body_dims(0, 10),
        Err(PhysicsError::InvalidBodyDimensions)
    );
    assert_eq!(
        validate_body_dims(10, -5),
        Err(PhysicsError::InvalidBodyDimensions)
    );

    assert_eq!(validate_max_substeps(1), Ok(true));
    assert_eq!(validate_max_substeps(MAX_SUBSTEPS), Ok(true));
    assert_eq!(
        validate_max_substeps(0),
        Err(PhysicsError::InvalidMaxSubsteps)
    );
    assert_eq!(
        validate_max_substeps(MAX_SUBSTEPS + 1),
        Err(PhysicsError::InvalidMaxSubsteps)
    );

    assert_eq!(validate_jump_cut(0, 1), Ok(true));
    assert_eq!(validate_jump_cut(1, 2), Ok(true));
    assert_eq!(validate_jump_cut(2, 2), Ok(true));
    assert_eq!(validate_jump_cut(1, 0), Err(PhysicsError::InvalidConfig));
    assert_eq!(validate_jump_cut(-1, 2), Err(PhysicsError::InvalidConfig));
    assert_eq!(validate_jump_cut(3, 2), Err(PhysicsError::InvalidConfig));

    assert_eq!(validate_move_dir(-1, 1), Ok(true));
    assert_eq!(validate_move_dir(0, 0), Ok(true));
    assert_eq!(validate_move_dir(2, 0), Err(PhysicsError::InvalidInput));
    assert_eq!(validate_move_dir(0, -2), Err(PhysicsError::InvalidInput));

    assert_eq!(compute_substep_count(0, 0, DEFAULT_TILE_SUBPX, 8), Ok(1));
    assert_eq!(
        compute_substep_count(DEFAULT_TILE_SUBPX * 2, 0, DEFAULT_TILE_SUBPX, 8),
        Ok(4)
    );
    assert_eq!(
        compute_substep_count(i32::MAX, i32::MIN, 1, MAX_SUBSTEPS),
        Ok(MAX_SUBSTEPS)
    );
}

#[test]
fn gravity_and_terminal_velocity_converge_and_clamp() {
    let mut grid = TileColliderGrid::new(16, 32, DEFAULT_TILE_SUBPX).unwrap();
    grid.fill_rect(0, 31, 16, 1, TileSolidity::Solid).unwrap();

    let cfg = KinematicConfig {
        gravity_subpx: 100,
        max_fall_speed_subpx: 550,
        clamp_to_world: false,
        ..KinematicConfig::default()
    };
    let mut body = KinematicBody2D::new(4 * DEFAULT_TILE_SUBPX, 0, 2048, 2048).unwrap();

    for _ in 0..10 {
        let _ = step_body(&grid, &mut body, &cfg, KinematicInput::default()).unwrap();
        assert_no_solid_overlap(&grid, &body);
        if body.grounded {
            break;
        }
        assert!(body.vy <= cfg.max_fall_speed_subpx);
    }
    assert_eq!(body.vy, 550);

    // Continue falling until floor impact.
    let mut landed_tick = false;
    for _ in 0..300 {
        let contacts = step_body(&grid, &mut body, &cfg, KinematicInput::default()).unwrap();
        assert_no_solid_overlap(&grid, &body);
        if contacts.landed {
            landed_tick = true;
            assert!(contacts.grounded);
            assert_eq!(body.y + body.h, 31 * DEFAULT_TILE_SUBPX);
            assert_eq!(body.vy, 0);
            break;
        }
    }
    assert!(landed_tick);
}

#[test]
fn ground_acceleration_and_friction_behavior() {
    let mut grid = TileColliderGrid::new(16, 8, DEFAULT_TILE_SUBPX).unwrap();
    grid.fill_rect(0, 6, 16, 1, TileSolidity::Solid).unwrap();

    let cfg = KinematicConfig {
        accel_ground_subpx: 100,
        friction_ground_subpx: 150,
        max_move_speed_subpx: 350,
        ..KinematicConfig::default()
    };
    let mut body = KinematicBody2D::new(
        2 * DEFAULT_TILE_SUBPX,
        6 * DEFAULT_TILE_SUBPX - 3072,
        2048,
        3072,
    )
    .unwrap();
    body.grounded = true;

    let right = KinematicInput {
        move_x: 1,
        ..KinematicInput::default()
    };
    for expected_vx in [100, 200, 300, 350, 350] {
        let c = grid.step_body(&mut body, &cfg, right).unwrap();
        assert_no_solid_overlap(&grid, &body);
        assert!(c.grounded);
        assert_eq!(body.vx, expected_vx);
    }

    // Release input -> ground friction decelerates cleanly to 0 without overshoot.
    for expected_vx in [200, 50, 0, 0] {
        let c = grid
            .step_body(&mut body, &cfg, KinematicInput::default())
            .unwrap();
        assert_no_solid_overlap(&grid, &body);
        assert!(c.grounded);
        assert_eq!(body.vx, expected_vx);
    }
}

#[test]
fn jump_buffering_two_ticks_before_landing() {
    let mut grid = TileColliderGrid::new(12, 10, DEFAULT_TILE_SUBPX).unwrap();
    grid.fill_rect(0, 8, 12, 1, TileSolidity::Solid).unwrap();

    let cfg = KinematicConfig {
        gravity_subpx: 0,
        jump_speed_subpx: 1200,
        jump_buffer_window_ticks: 2,
        ..KinematicConfig::default()
    };

    // Place body 250 subpx above floor (y+h = 8*4096 - 250), falling at vy = 100/tick.
    // Tick 0: moves +100 (150 above floor) with jump_pressed = true.
    // Tick 1: moves +100 (50 above floor).
    // Tick 2: hits floor and immediately executes the buffered jump!
    let floor_y = 8 * DEFAULT_TILE_SUBPX;
    let mut body =
        KinematicBody2D::new(3 * DEFAULT_TILE_SUBPX, floor_y - 2048 - 250, 2048, 2048).unwrap();
    body.vy = 100;

    let c0 = step_body(
        &grid,
        &mut body,
        &cfg,
        KinematicInput {
            jump_pressed: true,
            jump_held: true,
            ..KinematicInput::default()
        },
    )
    .unwrap();
    assert_no_solid_overlap(&grid, &body);
    assert!(!c0.grounded);
    assert!(!c0.jumped);
    assert_eq!(body.jump_buffer_ticks, 2);

    let c1 = step_body(
        &grid,
        &mut body,
        &cfg,
        KinematicInput {
            jump_held: true,
            ..KinematicInput::default()
        },
    )
    .unwrap();
    assert_no_solid_overlap(&grid, &body);
    assert!(!c1.grounded);
    assert!(!c1.jumped);
    assert_eq!(body.jump_buffer_ticks, 1);

    let c2 = step_body(
        &grid,
        &mut body,
        &cfg,
        KinematicInput {
            jump_held: true,
            ..KinematicInput::default()
        },
    )
    .unwrap();
    assert_no_solid_overlap(&grid, &body);
    assert!(c2.landed);
    assert!(c2.jumped);
    assert!(!c2.grounded);
    assert_eq!(body.vy, -1200);
    assert_eq!(body.jump_buffer_ticks, 0);

    // Tick 3: ascends off the floor.
    let c3 = step_body(
        &grid,
        &mut body,
        &cfg,
        KinematicInput {
            jump_held: true,
            ..KinematicInput::default()
        },
    )
    .unwrap();
    assert_no_solid_overlap(&grid, &body);
    assert!(!c3.grounded);
    assert!(body.y + body.h < floor_y);
}

#[test]
fn coyote_time_allows_jump_two_ticks_after_ledge_walkoff() {
    let mut grid = TileColliderGrid::new(12, 10, DEFAULT_TILE_SUBPX).unwrap();
    // Ledge covers tiles x = 0..=2 at row y = 5.
    grid.fill_rect(0, 5, 3, 1, TileSolidity::Solid).unwrap();

    let cfg = KinematicConfig {
        gravity_subpx: 64,
        max_move_speed_subpx: 512,
        accel_ground_subpx: 512,
        accel_air_subpx: 512,
        jump_speed_subpx: 1400,
        coyote_window_ticks: 2,
        ..KinematicConfig::default()
    };

    // Body stands right at the ledge edge (x = 3*4096 - 256, y+h = 5*4096),
    // so moving +512 subpx on Tick 0 walks completely past x = 3*4096.
    let mut body = KinematicBody2D::new(
        3 * DEFAULT_TILE_SUBPX - 256,
        5 * DEFAULT_TILE_SUBPX - 2048,
        2048,
        2048,
    )
    .unwrap();
    body.grounded = true;

    // Tick 0: walks right off the ledge (x becomes >= 3*4096, no floor underneath).
    let c0 = step_body(
        &grid,
        &mut body,
        &cfg,
        KinematicInput {
            move_x: 1,
            ..KinematicInput::default()
        },
    )
    .unwrap();
    assert_no_solid_overlap(&grid, &body);
    assert!(!c0.grounded);
    assert_eq!(body.coyote_ticks, 2);

    // Tick 1 (1 tick after walk-off): still falling, no jump yet.
    let c1 = step_body(&grid, &mut body, &cfg, KinematicInput::default()).unwrap();
    assert_no_solid_overlap(&grid, &body);
    assert!(!c1.grounded);
    assert_eq!(body.coyote_ticks, 1);

    // Tick 2 (2 ticks after walk-off): coyote jump succeeds!
    let c2 = step_body(
        &grid,
        &mut body,
        &cfg,
        KinematicInput {
            jump_pressed: true,
            jump_held: true,
            ..KinematicInput::default()
        },
    )
    .unwrap();
    assert_no_solid_overlap(&grid, &body);
    assert!(c2.jumped);
    assert_eq!(body.vy, -1400 + 64);
    assert_eq!(body.coyote_ticks, 0);

    // Confirm no double jump on Tick 3!
    let c3 = step_body(
        &grid,
        &mut body,
        &cfg,
        KinematicInput {
            jump_pressed: true,
            jump_held: true,
            ..KinematicInput::default()
        },
    )
    .unwrap();
    assert!(!c3.jumped);
}

#[test]
fn variable_jump_cut_shortens_apex_when_released_early() {
    let mut grid = TileColliderGrid::new(8, 12, DEFAULT_TILE_SUBPX).unwrap();
    grid.fill_rect(0, 10, 8, 1, TileSolidity::Solid).unwrap();

    let cfg = KinematicConfig {
        gravity_subpx: 64,
        jump_speed_subpx: 1536,
        jump_cut_num: 1,
        jump_cut_den: 2,
        ..KinematicConfig::default()
    };

    let start_y = 10 * DEFAULT_TILE_SUBPX - 2048;
    let mut full_body = KinematicBody2D::new(2 * DEFAULT_TILE_SUBPX, start_y, 2048, 2048).unwrap();
    full_body.grounded = true;
    let mut short_body = full_body;

    let mut min_y_full = start_y;
    let mut min_y_short = start_y;

    for tick in 0..40 {
        let press = tick == 0;
        let _ = step_body(
            &grid,
            &mut full_body,
            &cfg,
            KinematicInput {
                jump_pressed: press,
                jump_held: true,
                ..KinematicInput::default()
            },
        )
        .unwrap();
        assert_no_solid_overlap(&grid, &full_body);
        min_y_full = min_y_full.min(full_body.y);

        let _ = step_body(
            &grid,
            &mut short_body,
            &cfg,
            KinematicInput {
                jump_pressed: press,
                jump_held: press, // Released immediately on tick 1!
                ..KinematicInput::default()
            },
        )
        .unwrap();
        assert_no_solid_overlap(&grid, &short_body);
        min_y_short = min_y_short.min(short_body.y);
    }

    assert!(
        min_y_full < min_y_short,
        "full jump must reach higher (smaller y) than early-cut jump"
    );
}

#[test]
fn one_way_platform_pass_up_land_and_drop_through() {
    let mut grid = TileColliderGrid::new(8, 10, DEFAULT_TILE_SUBPX).unwrap();
    grid.fill_rect(0, 8, 8, 1, TileSolidity::Solid).unwrap();
    grid.fill_rect(1, 5, 6, 1, TileSolidity::OneWayPlatform)
        .unwrap();

    let cfg = KinematicConfig {
        gravity_subpx: 0,
        ..KinematicConfig::default()
    };

    let plat_top = 5 * DEFAULT_TILE_SUBPX;
    let mut body =
        KinematicBody2D::new(2 * DEFAULT_TILE_SUBPX, plat_top + 1000, 2048, 2048).unwrap();
    body.vy = -2000;

    // 1. Pass UP cleanly through one-way platform without hitting ceiling.
    let c_up = step_body(
        &grid,
        &mut body,
        &cfg,
        KinematicInput {
            jump_held: true,
            ..KinematicInput::default()
        },
    )
    .unwrap();
    assert_no_solid_overlap(&grid, &body);
    assert!(!c_up.hit_ceiling);
    assert!(!c_up.grounded);
    assert_eq!(body.y, plat_top - 1000); // Partially overlapping platform from below.

    // While overlapping from below/middle, falling does NOT snap onto platform top.
    body.vy = 200;
    let c_mid = step_body(&grid, &mut body, &cfg, KinematicInput::default()).unwrap();
    assert!(!c_mid.grounded);
    assert!(!c_mid.landed_on_one_way);

    // 2. Place cleanly above platform and fall onto it -> lands!
    body.y = plat_top - body.h - 300;
    body.vy = 500;
    let c_land = step_body(&grid, &mut body, &cfg, KinematicInput::default()).unwrap();
    assert_no_solid_overlap(&grid, &body);
    assert!(c_land.grounded);
    assert!(c_land.landed);
    assert!(c_land.landed_on_one_way);
    assert_eq!(body.y + body.h, plat_top);
    assert_eq!(body.vy, 0);

    // 3. Drop through when `drop_through` is true!
    body.vy = 300;
    let c_drop = step_body(
        &grid,
        &mut body,
        &cfg,
        KinematicInput {
            drop_through: true,
            ..KinematicInput::default()
        },
    )
    .unwrap();
    assert_no_solid_overlap(&grid, &body);
    assert!(!c_drop.grounded);
    assert!(!c_drop.landed_on_one_way);
    assert_eq!(body.y + body.h, plat_top + 300);
}

#[test]
fn wall_slide_clamps_fall_speed_and_sets_wall_contact() {
    let mut grid = TileColliderGrid::new(8, 12, DEFAULT_TILE_SUBPX).unwrap();
    grid.fill_rect(5, 0, 1, 12, TileSolidity::Solid).unwrap();

    let cfg = KinematicConfig {
        gravity_subpx: 100,
        max_fall_speed_subpx: 2000,
        wall_slide_max_fall_subpx: 350,
        ..KinematicConfig::default()
    };

    let wall_x = 5 * DEFAULT_TILE_SUBPX;
    let mut body = KinematicBody2D::new(wall_x - 2048, DEFAULT_TILE_SUBPX, 2048, 2048).unwrap();
    body.vy = 1500;

    let c = step_body(
        &grid,
        &mut body,
        &cfg,
        KinematicInput {
            move_x: 1,
            ..KinematicInput::default()
        },
    )
    .unwrap();
    assert_no_solid_overlap(&grid, &body);
    assert!(c.on_wall_right);
    assert!(!c.on_wall_left);
    assert_eq!(body.vy, 350);
    assert_eq!(body.y, DEFAULT_TILE_SUBPX + 350);
}

#[test]
fn hazard_detection_and_zero_tunneling_high_speed_wall_and_floor() {
    let mut grid = TileColliderGrid::new(40, 20, DEFAULT_TILE_SUBPX).unwrap();
    // 1-tile-thick solid wall at tx = 30, 1-tile-thick solid floor at ty = 15.
    grid.fill_rect(30, 0, 1, 16, TileSolidity::Solid).unwrap();
    grid.fill_rect(0, 15, 31, 1, TileSolidity::Solid).unwrap();
    // 1-tile hazard strip at tx = 10, ty = 2.
    grid.set_tile(10, 2, TileSolidity::Hazard).unwrap();

    let cfg = KinematicConfig {
        gravity_subpx: 0,
        max_substeps: 16,
        clamp_to_world: false,
        ..KinematicConfig::default()
    };

    // High-speed horizontal sweep across the 1-tile hazard into the 1-tile wall!
    let mut body =
        KinematicBody2D::new(DEFAULT_TILE_SUBPX, 2 * DEFAULT_TILE_SUBPX, 2048, 2048).unwrap();
    body.vx = 500_000; // Far larger than 16 * half-tile AND larger than the entire grid!
    let c_wall = step_body(&grid, &mut body, &cfg, KinematicInput::default()).unwrap();
    assert_no_solid_overlap(&grid, &body);
    assert!(c_wall.on_wall_right);
    assert!(
        c_wall.touching_hazard,
        "swept path crossed hazard tile (10, 2)"
    );
    assert_eq!(body.x + body.w, 30 * DEFAULT_TILE_SUBPX);
    assert_eq!(body.vx, 0);
    assert_eq!(c_wall.substeps_used, 16);

    // High-speed vertical sweep into 1-tile-thick floor.
    body.x = 5 * DEFAULT_TILE_SUBPX;
    body.y = DEFAULT_TILE_SUBPX;
    body.vy = 500_000;
    let c_floor = step_body(&grid, &mut body, &cfg, KinematicInput::default()).unwrap();
    assert_no_solid_overlap(&grid, &body);
    assert!(c_floor.grounded);
    assert!(c_floor.landed);
    assert_eq!(body.y + body.h, 15 * DEFAULT_TILE_SUBPX);
    assert_eq!(body.vy, 0);

    // Ceiling collision sets hit_ceiling and stops upward velocity.
    grid.fill_rect(4, 1, 3, 1, TileSolidity::Solid).unwrap();
    body.y = 4 * DEFAULT_TILE_SUBPX;
    body.vy = -50_000;
    body.grounded = false;
    let c_ceil = step_body(&grid, &mut body, &cfg, KinematicInput::default()).unwrap();
    assert_no_solid_overlap(&grid, &body);
    assert!(c_ceil.hit_ceiling);
    assert_eq!(body.y, 2 * DEFAULT_TILE_SUBPX);
    assert_eq!(body.vy, 0);
}

#[test]
fn topdown_eight_way_motion_and_wall_sliding() {
    let mut grid = TileColliderGrid::new(12, 12, DEFAULT_TILE_SUBPX).unwrap();
    // Vertical wall at tx = 5, plus a OneWayPlatform at (2, 2) that must be passable in top-down mode.
    grid.fill_rect(5, 0, 1, 12, TileSolidity::Solid).unwrap();
    grid.set_tile(2, 2, TileSolidity::OneWayPlatform).unwrap();
    grid.set_tile(4, 5, TileSolidity::Hazard).unwrap();

    let cfg = KinematicConfig {
        gravity_subpx: 500, // Ignored in top-down mode.
        accel_ground_subpx: 200,
        friction_ground_subpx: 100,
        max_move_speed_subpx: 600,
        ..KinematicConfig::default()
    };

    let mut body = KinematicBody2D::new(
        5 * DEFAULT_TILE_SUBPX - 2048 - 150,
        2 * DEFAULT_TILE_SUBPX,
        2048,
        2048,
    )
    .unwrap();

    // Move diagonally down-right (+1, +1) into vertical wall at tx = 5:
    // X stops flush at wall, Y slides freely downward!
    let c0 = step_topdown_body(
        &grid,
        &mut body,
        &cfg,
        KinematicInput {
            move_x: 1,
            move_y: 1,
            ..KinematicInput::default()
        },
    )
    .unwrap();
    assert_no_solid_overlap(&grid, &body);
    assert!(!c0.grounded);
    assert!(c0.on_wall_right);
    assert_eq!(body.x + body.w, 5 * DEFAULT_TILE_SUBPX);
    assert_eq!(body.vx, 0);
    assert_eq!(body.vy, 200);
    assert_eq!(body.y, 2 * DEFAULT_TILE_SUBPX + 200);

    // Keep sliding down across hazard at (4, 5).
    for _ in 0..30 {
        let c = step_topdown_body(
            &grid,
            &mut body,
            &cfg,
            KinematicInput {
                move_x: 0,
                move_y: 1,
                ..KinematicInput::default()
            },
        )
        .unwrap();
        assert_no_solid_overlap(&grid, &body);
        assert!(!c.grounded);
        if c.touching_hazard {
            assert!(body.touching_hazard);
            return;
        }
    }
    panic!("top-down sliding should have reached hazard tile (4, 5)");
}

#[test]
fn subpixel_precision_preserved_at_q24_8() {
    let grid = TileColliderGrid::new(8, 8, DEFAULT_TILE_SUBPX).unwrap();
    let cfg = KinematicConfig {
        gravity_subpx: 1,
        max_move_speed_subpx: SUBPX_PER_PX,
        accel_ground_subpx: 1,
        accel_air_subpx: 1,
        ..KinematicConfig::default()
    };
    let mut body = KinematicBody2D::new(1000, 1000, 1024, 1024).unwrap();
    let _ = step_body(
        &grid,
        &mut body,
        &cfg,
        KinematicInput {
            move_x: 1,
            ..KinematicInput::default()
        },
    )
    .unwrap();
    assert_eq!(body.x, 1001);
    assert_eq!(body.y, 1001);
}
