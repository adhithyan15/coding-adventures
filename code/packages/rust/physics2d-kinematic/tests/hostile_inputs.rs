//! Hostile-input security regression and seeded 2,000-case fuzz suite for `physics2d-kinematic`.
//!
//! Covers:
//! - `CWE-190`: `i32::MIN` / `i32::MAX` coordinates, velocities, and configurations
//! - `CWE-400`: zero/oversized grids, invalid `tile_size_subpx`, `w <= 0` / `h <= 0`,
//!   `jump_cut_den <= 0`, `max_substeps == 0` or `> 16`, out-of-range directional inputs
//! - `CWE-835`: extreme speed bounded substeps (`<= MAX_SUBSTEPS = 16`)
//! - Atomic rollback on `Err` for `step_body`, `step_topdown_body`, `set_tile`, and `fill_rect`
//! - Seeded 2,000-case hostile fuzz campaign (`SplitMix64`) proving zero panics and
//!   strict non-overlap preservation against an independent tile-AABB oracle.

#![forbid(unsafe_code)]

use physics2d_kinematic::{
    compute_substep_count, step_body, step_topdown_body, KinematicBody2D, KinematicConfig,
    KinematicInput, PhysicsError, TileColliderGrid, TileSolidity, DEFAULT_TILE_SUBPX, MAX_GRID_DIM,
    MAX_SUBSTEPS, MAX_TILE_SUBPX,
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

    fn next_i32(&mut self) -> i32 {
        (self.next_u64() >> 32) as i32
    }

    fn next_u8(&mut self) -> u8 {
        (self.next_u64() >> 56) as u8
    }

    fn next_hostile_i32(&mut self) -> i32 {
        match self.next_u64() % 12 {
            0 => i32::MIN,
            1 => i32::MIN + 1,
            2 => i32::MAX,
            3 => i32::MAX - 1,
            4 => 0,
            5 => -1,
            6 => 1,
            7 => -4096,
            8 => 4096,
            9 => 1_000_000,
            10 => -1_000_000,
            _ => self.next_i32(),
        }
    }
}

fn oracle_overlaps_solid(grid: &TileColliderGrid, body: &KinematicBody2D) -> bool {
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
                if bx0 < tx0 + s && bx1 > tx0 && by0 < ty0 + s && by1 > ty0 {
                    return true;
                }
            }
        }
    }
    false
}

#[test]
fn cwe400_rejects_hostile_grid_and_tile_bounds() {
    assert_eq!(
        TileColliderGrid::new(0, 8, DEFAULT_TILE_SUBPX),
        Err(PhysicsError::InvalidGridDimensions)
    );
    assert_eq!(
        TileColliderGrid::new(8, 0, DEFAULT_TILE_SUBPX),
        Err(PhysicsError::InvalidGridDimensions)
    );
    assert_eq!(
        TileColliderGrid::new(MAX_GRID_DIM + 1, 1, DEFAULT_TILE_SUBPX),
        Err(PhysicsError::InvalidGridDimensions)
    );
    assert_eq!(
        TileColliderGrid::new(1, MAX_GRID_DIM + 1, DEFAULT_TILE_SUBPX),
        Err(PhysicsError::InvalidGridDimensions)
    );
    assert_eq!(
        TileColliderGrid::new(u16::MAX, u16::MAX, DEFAULT_TILE_SUBPX),
        Err(PhysicsError::InvalidGridDimensions)
    );

    assert_eq!(
        TileColliderGrid::new(8, 8, 0),
        Err(PhysicsError::InvalidTileSize)
    );
    assert_eq!(
        TileColliderGrid::new(8, 8, -1),
        Err(PhysicsError::InvalidTileSize)
    );
    assert_eq!(
        TileColliderGrid::new(8, 8, i32::MIN),
        Err(PhysicsError::InvalidTileSize)
    );
    assert_eq!(
        TileColliderGrid::new(8, 8, MAX_TILE_SUBPX + 1),
        Err(PhysicsError::InvalidTileSize)
    );
    assert_eq!(
        TileColliderGrid::new(8, 8, i32::MAX),
        Err(PhysicsError::InvalidTileSize)
    );

    let mut grid = TileColliderGrid::new(4, 4, DEFAULT_TILE_SUBPX).unwrap();
    assert_eq!(grid.get_tile(4, 0), Err(PhysicsError::TileOutOfBounds));
    assert_eq!(grid.get_tile(0, 4), Err(PhysicsError::TileOutOfBounds));
    assert_eq!(
        grid.set_tile(u16::MAX, u16::MAX, TileSolidity::Solid),
        Err(PhysicsError::TileOutOfBounds)
    );
    assert_eq!(
        grid.fill_rect(u16::MAX, 0, 2, 1, TileSolidity::Solid),
        Err(PhysicsError::TileOutOfBounds)
    );
    assert_eq!(
        grid.fill_rect(2, 2, 3, 2, TileSolidity::Solid),
        Err(PhysicsError::TileOutOfBounds)
    );
    // Grid stayed completely empty after rejected fill_rect.
    assert!(grid.tiles().iter().all(|&t| t == TileSolidity::Empty));
}

#[test]
fn cwe190_cwe400_cwe835_rejects_hostile_body_config_input_with_atomic_rollback() {
    let mut grid = TileColliderGrid::new(8, 8, DEFAULT_TILE_SUBPX).unwrap();
    grid.set_tile(3, 3, TileSolidity::Solid).unwrap();

    // Body dimension rejection.
    assert_eq!(
        KinematicBody2D::new(0, 0, 0, 100),
        Err(PhysicsError::InvalidBodyDimensions)
    );
    assert_eq!(
        KinematicBody2D::new(0, 0, 100, 0),
        Err(PhysicsError::InvalidBodyDimensions)
    );
    assert_eq!(
        KinematicBody2D::new(0, 0, i32::MIN, 100),
        Err(PhysicsError::InvalidBodyDimensions)
    );

    // Invalid configs and substeps.
    let valid_cfg = KinematicConfig::default();
    let valid_input = KinematicInput::default();
    let mut body = KinematicBody2D::new(100, 100, 1024, 1024).unwrap();

    let bad_configs = [
        KinematicConfig {
            jump_cut_den: 0,
            ..valid_cfg
        },
        KinematicConfig {
            jump_cut_den: -1,
            ..valid_cfg
        },
        KinematicConfig {
            jump_cut_den: i32::MIN,
            ..valid_cfg
        },
        KinematicConfig {
            jump_cut_num: -1,
            ..valid_cfg
        },
        KinematicConfig {
            jump_cut_num: 3,
            jump_cut_den: 2,
            ..valid_cfg
        },
        KinematicConfig {
            max_substeps: 0,
            ..valid_cfg
        },
        KinematicConfig {
            max_substeps: MAX_SUBSTEPS + 1,
            ..valid_cfg
        },
        KinematicConfig {
            gravity_subpx: -1,
            ..valid_cfg
        },
        KinematicConfig {
            max_fall_speed_subpx: -1,
            ..valid_cfg
        },
        KinematicConfig {
            max_move_speed_subpx: -1,
            ..valid_cfg
        },
        KinematicConfig {
            jump_speed_subpx: -1,
            ..valid_cfg
        },
    ];

    for bad_cfg in bad_configs {
        let snap = body;
        assert!(step_body(&grid, &mut body, &bad_cfg, valid_input).is_err());
        assert_eq!(body, snap);
        assert!(step_topdown_body(&grid, &mut body, &bad_cfg, valid_input).is_err());
        assert_eq!(body, snap);
    }

    // Invalid inputs.
    for (mx, my) in [(-2, 0), (2, 0), (0, -2), (0, 2), (i8::MIN, i8::MAX)] {
        let bad_in = KinematicInput {
            move_x: mx,
            move_y: my,
            ..valid_input
        };
        let snap = body;
        assert_eq!(
            step_body(&grid, &mut body, &valid_cfg, bad_in),
            Err(PhysicsError::InvalidInput)
        );
        assert_eq!(body, snap);
        assert_eq!(
            step_topdown_body(&grid, &mut body, &valid_cfg, bad_in),
            Err(PhysicsError::InvalidInput)
        );
        assert_eq!(body, snap);
    }

    // Initial overlap rejected atomically.
    let mut overlapping =
        KinematicBody2D::new(3 * DEFAULT_TILE_SUBPX, 3 * DEFAULT_TILE_SUBPX, 1024, 1024).unwrap();
    let snap = overlapping;
    assert_eq!(
        step_body(&grid, &mut overlapping, &valid_cfg, valid_input),
        Err(PhysicsError::InitialOverlap)
    );
    assert_eq!(overlapping, snap);

    // ArithmeticOverflow on unconstrained i32::MAX / i32::MIN extremes, atomically rolled back.
    let unconstrained_cfg = KinematicConfig {
        clamp_to_world: false,
        gravity_subpx: 0,
        ..valid_cfg
    };
    let mut edge_max = KinematicBody2D::new(i32::MAX, 0, 1024, 1024).unwrap();
    edge_max.vx = 1;
    let snap_max = edge_max;
    assert_eq!(
        step_body(&grid, &mut edge_max, &unconstrained_cfg, valid_input),
        Err(PhysicsError::ArithmeticOverflow)
    );
    assert_eq!(edge_max, snap_max);

    let mut edge_min = KinematicBody2D::new(i32::MIN, i32::MIN, 1024, 1024).unwrap();
    edge_min.vy = i32::MIN;
    let snap_min = edge_min;
    assert_eq!(
        step_body(
            &grid,
            &mut edge_min,
            &unconstrained_cfg,
            KinematicInput {
                jump_held: true,
                ..valid_input
            }
        ),
        Err(PhysicsError::ArithmeticOverflow)
    );
    assert_eq!(edge_min, snap_min);

    // CWE-835: extreme velocities strictly bounded by MAX_SUBSTEPS.
    assert_eq!(
        compute_substep_count(i32::MIN, i32::MAX, 1, MAX_SUBSTEPS),
        Ok(MAX_SUBSTEPS)
    );
}

#[test]
fn seeded_2000_case_hostile_fuzz_campaign() {
    let mut rng = SplitMix64(0x5048_5953_3244_4B49);

    for case in 0..2_000_u32 {
        let w = ((rng.next_u8() % 16) + 1) as u16;
        let h = ((rng.next_u8() % 16) + 1) as u16;
        let tile_sz = match rng.next_u64() % 4 {
            0 => 1,
            1 => 256,
            2 => DEFAULT_TILE_SUBPX,
            _ => MAX_TILE_SUBPX,
        };
        let mut grid = TileColliderGrid::new(w, h, tile_sz).unwrap();
        for ty in 0..h {
            for tx in 0..w {
                let sol = match rng.next_u64() % 8 {
                    0 | 1 => TileSolidity::Solid,
                    2 => TileSolidity::OneWayPlatform,
                    3 => TileSolidity::Hazard,
                    _ => TileSolidity::Empty,
                };
                grid.set_tile(tx, ty, sol).unwrap();
            }
        }

        let mut body = KinematicBody2D {
            x: rng.next_hostile_i32(),
            y: rng.next_hostile_i32(),
            w: if rng.next_u64().is_multiple_of(8) {
                rng.next_hostile_i32()
            } else {
                ((rng.next_u64() % (tile_sz as u64 * 2)) + 1) as i32
            },
            h: if rng.next_u64().is_multiple_of(8) {
                rng.next_hostile_i32()
            } else {
                ((rng.next_u64() % (tile_sz as u64 * 2)) + 1) as i32
            },
            vx: rng.next_hostile_i32(),
            vy: rng.next_hostile_i32(),
            coyote_ticks: rng.next_u8(),
            jump_buffer_ticks: rng.next_u8(),
            grounded: (rng.next_u64() & 1) == 1,
            on_wall_left: (rng.next_u64() & 1) == 1,
            on_wall_right: (rng.next_u64() & 1) == 1,
            hit_ceiling: (rng.next_u64() & 1) == 1,
            touching_hazard: (rng.next_u64() & 1) == 1,
        };

        // Ensure ~half the fuzz cases start from a valid non-overlapping interior state
        // so both rejection paths AND deep collision paths are thoroughly exercised.
        if case % 2 == 0 {
            let gw = grid.world_width_subpx();
            let gh = grid.world_height_subpx();
            body.w = ((rng.next_u64() % (tile_sz as u64)) + 1).min(gw as u64) as i32;
            body.h = ((rng.next_u64() % (tile_sz as u64)) + 1).min(gh as u64) as i32;
            if gw > body.w && gh > body.h {
                body.x = (rng.next_u64() % ((gw - body.w) as u64)) as i32;
                body.y = (rng.next_u64() % ((gh - body.h) as u64)) as i32;
                // Clear solid tiles under initial placement if needed.
                let s = i64::from(tile_sz);
                let tx0 = (i64::from(body.x) / s) as u16;
                let ty0 = (i64::from(body.y) / s) as u16;
                let tx1 = ((i64::from(body.x) + i64::from(body.w) - 1) / s) as u16;
                let ty1 = ((i64::from(body.y) + i64::from(body.h) - 1) / s) as u16;
                for ty in ty0..=ty1.min(h - 1) {
                    for tx in tx0..=tx1.min(w - 1) {
                        if grid.get_tile(tx, ty).unwrap() == TileSolidity::Solid {
                            grid.set_tile(tx, ty, TileSolidity::Empty).unwrap();
                        }
                    }
                }
            }
        }

        let cfg = KinematicConfig {
            gravity_subpx: if rng.next_u64().is_multiple_of(10) {
                rng.next_hostile_i32()
            } else {
                (rng.next_u64() % 512) as i32
            },
            max_fall_speed_subpx: if rng.next_u64().is_multiple_of(10) {
                rng.next_hostile_i32()
            } else {
                (rng.next_u64() % 4096) as i32
            },
            max_move_speed_subpx: if rng.next_u64().is_multiple_of(10) {
                rng.next_hostile_i32()
            } else {
                (rng.next_u64() % 4096) as i32
            },
            accel_ground_subpx: (rng.next_u64() % 1024) as i32,
            accel_air_subpx: (rng.next_u64() % 1024) as i32,
            friction_ground_subpx: (rng.next_u64() % 1024) as i32,
            jump_speed_subpx: (rng.next_u64() % 4096) as i32,
            jump_cut_num: if rng.next_u64().is_multiple_of(12) {
                rng.next_hostile_i32()
            } else {
                1
            },
            jump_cut_den: if rng.next_u64().is_multiple_of(12) {
                rng.next_hostile_i32()
            } else {
                2
            },
            coyote_window_ticks: rng.next_u8(),
            jump_buffer_window_ticks: rng.next_u8(),
            wall_slide_max_fall_subpx: (rng.next_u64() % 2048) as i32,
            max_substeps: if rng.next_u64().is_multiple_of(12) {
                rng.next_u8()
            } else {
                (rng.next_u8() % MAX_SUBSTEPS) + 1
            },
            clamp_to_world: (rng.next_u64() & 1) == 1,
        };

        let input = KinematicInput {
            move_x: if rng.next_u64().is_multiple_of(15) {
                rng.next_u8() as i8
            } else {
                ((rng.next_u64() % 3) as i8) - 1
            },
            move_y: if rng.next_u64().is_multiple_of(15) {
                rng.next_u8() as i8
            } else {
                ((rng.next_u64() % 3) as i8) - 1
            },
            jump_pressed: (rng.next_u64() & 1) == 1,
            jump_held: (rng.next_u64() & 1) == 1,
            drop_through: (rng.next_u64() & 1) == 1,
        };

        let snap = body;
        let res = if case % 3 == 0 {
            step_topdown_body(&grid, &mut body, &cfg, input)
        } else {
            step_body(&grid, &mut body, &cfg, input)
        };

        match res {
            Ok(contacts) => {
                assert!(contacts.substeps_used >= 1 && contacts.substeps_used <= cfg.max_substeps);
                assert!(
                    !oracle_overlaps_solid(&grid, &body),
                    "fuzz case {case} violated solid non-overlap invariant"
                );
            }
            Err(_) => {
                assert_eq!(body, snap, "fuzz case {case} mutated body on Err");
            }
        }
    }
}
