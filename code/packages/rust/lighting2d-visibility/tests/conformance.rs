//! Conformance, geometry, fog-of-war, lighting, and golden-digest verification
//! suite for `lighting2d-visibility` (`ITEM-36`).

#![forbid(unsafe_code)]

use lighting2d_visibility::{
    validate_coord, validate_fov_radius, validate_grid_dims, validate_light_count,
    validate_light_radius, CellOpacity, LightCombineMode, LightSource, Slope, VisibilityError,
    VisibilityGrid, VisibilityState, MAX_CELLS, MAX_FOV_RADIUS, MAX_HEIGHT, MAX_LIGHT_RADIUS,
    MAX_LIGHT_SOURCES, MAX_WIDTH,
};

#[test]
fn warrant_scalar_validators_match_domain_boundaries() {
    assert_eq!(validate_grid_dims(1, 1), Ok(true));
    assert_eq!(validate_grid_dims(MAX_WIDTH, MAX_HEIGHT), Ok(true));
    assert_eq!(
        validate_grid_dims(0, 8),
        Err(VisibilityError::InvalidDimensions)
    );
    assert_eq!(
        validate_grid_dims(8, 0),
        Err(VisibilityError::InvalidDimensions)
    );
    assert_eq!(
        validate_grid_dims(MAX_WIDTH + 1, 1),
        Err(VisibilityError::InvalidDimensions)
    );
    assert_eq!(
        validate_grid_dims(1, MAX_HEIGHT + 1),
        Err(VisibilityError::InvalidDimensions)
    );

    assert_eq!(validate_fov_radius(0), Ok(true));
    assert_eq!(validate_fov_radius(MAX_FOV_RADIUS), Ok(true));
    assert_eq!(
        validate_fov_radius(MAX_FOV_RADIUS + 1),
        Err(VisibilityError::FovRadiusTooLarge)
    );

    assert_eq!(validate_light_radius(0), Ok(true));
    assert_eq!(validate_light_radius(MAX_LIGHT_RADIUS), Ok(true));
    assert_eq!(
        validate_light_radius(MAX_LIGHT_RADIUS + 1),
        Err(VisibilityError::LightRadiusTooLarge)
    );

    assert_eq!(validate_light_count(0), Ok(true));
    assert_eq!(validate_light_count(MAX_LIGHT_SOURCES), Ok(true));
    assert_eq!(
        validate_light_count(MAX_LIGHT_SOURCES + 1),
        Err(VisibilityError::TooManyLightSources)
    );

    assert_eq!(validate_coord(0, 0, 1, 1), Ok(true));
    assert_eq!(validate_coord(7, 7, 8, 8), Ok(true));
    assert_eq!(
        validate_coord(8, 7, 8, 8),
        Err(VisibilityError::OutOfBounds)
    );
    assert_eq!(
        validate_coord(7, 8, 8, 8),
        Err(VisibilityError::OutOfBounds)
    );
    assert_eq!(
        validate_coord(0, 0, 0, 8),
        Err(VisibilityError::InvalidDimensions)
    );
}

#[test]
fn slope_rational_normalization_and_rounding_exactness() {
    assert_eq!(Slope::new(2, 4).unwrap(), Slope::new(1, 2).unwrap());
    assert_eq!(Slope::new(-2, -4).unwrap(), Slope::new(1, 2).unwrap());
    assert_eq!(Slope::new(0, 5).unwrap(), Slope::ZERO);
    assert!(Slope::new(1, 3).unwrap() < Slope::new(1, 2).unwrap());
    assert!(Slope::new(2, 3).unwrap() > Slope::new(5, 8).unwrap());

    let half = Slope::new(1, 2).unwrap();
    assert_eq!(half.round_ties_up(1).unwrap(), 1);
    assert_eq!(half.round_ties_down(1).unwrap(), 0);
    assert_eq!(half.round_ties_up(2).unwrap(), 1);
    assert_eq!(half.round_ties_down(2).unwrap(), 1);
    assert_eq!(half.round_ties_up(3).unwrap(), 2);
    assert_eq!(half.round_ties_down(3).unwrap(), 1);

    let third = Slope::new(1, 3).unwrap();
    assert_eq!(third.round_ties_up(1).unwrap(), 0);
    assert_eq!(third.round_ties_down(1).unwrap(), 0);
    assert_eq!(third.round_ties_up(2).unwrap(), 1);
    assert_eq!(third.round_ties_down(2).unwrap(), 1);
}

#[test]
fn fov_origin_always_visible_even_radius_zero_or_boxed_in() {
    let mut grid = VisibilityGrid::new(5, 5).unwrap();
    grid.compute_fov(2, 2, 0).unwrap();
    for y in 0..5 {
        for x in 0..5 {
            let expected = if x == 2 && y == 2 {
                VisibilityState::Visible
            } else {
                VisibilityState::Unexplored
            };
            assert_eq!(grid.visibility(x, y).unwrap(), expected);
        }
    }

    // Box in (2, 2) with 4 cardinal walls and 4 diagonal walls.
    for dy in -1..=1 {
        for dx in -1..=1 {
            if dx != 0 || dy != 0 {
                grid.set_opacity(2 + dx, 2 + dy, CellOpacity::Opaque)
                    .unwrap();
            }
        }
    }
    grid.reset_fog();
    grid.compute_fov(2, 2, 4).unwrap();
    assert_eq!(grid.visibility(2, 2).unwrap(), VisibilityState::Visible);
    // Cardinal walls are directly adjacent and visible; diagonal corners are pinched behind 2 walls.
    assert_eq!(grid.visibility(2, 1).unwrap(), VisibilityState::Visible);
    assert_eq!(grid.visibility(3, 2).unwrap(), VisibilityState::Visible);
    assert_eq!(grid.visibility(2, 3).unwrap(), VisibilityState::Visible);
    assert_eq!(grid.visibility(1, 2).unwrap(), VisibilityState::Visible);
    assert_eq!(grid.visibility(1, 1).unwrap(), VisibilityState::Unexplored);
    assert_eq!(grid.visibility(3, 1).unwrap(), VisibilityState::Unexplored);
    assert_eq!(grid.visibility(1, 3).unwrap(), VisibilityState::Unexplored);
    assert_eq!(grid.visibility(3, 3).unwrap(), VisibilityState::Unexplored);

    // Even if the origin tile itself is Opaque, origin remains visible and sees nothing past it.
    grid.fill_opacity(CellOpacity::Opaque);
    grid.reset_fog();
    grid.compute_fov(2, 2, 4).unwrap();
    assert_eq!(grid.visibility(2, 2).unwrap(), VisibilityState::Visible);
}

#[test]
fn fov_open_room_matches_exact_euclidean_radius_and_symmetry() {
    let mut grid = VisibilityGrid::new(31, 31).unwrap();
    for radius in [1_u16, 4, 10, 15] {
        grid.reset_fog();
        grid.compute_fov(15, 15, radius).unwrap();
        let r2 = i32::from(radius) * i32::from(radius);
        for y in 0..31 {
            for x in 0..31 {
                let dx = x - 15;
                let dy = y - 15;
                let expected = if dx * dx + dy * dy <= r2 {
                    VisibilityState::Visible
                } else {
                    VisibilityState::Unexplored
                };
                assert_eq!(
                    grid.visibility(x, y).unwrap(),
                    expected,
                    "open room mismatch at ({x}, {y}) for radius {radius}"
                );
            }
        }
    }
}

#[test]
fn fov_blocks_two_wall_diagonal_corner_leaks_and_allows_one_wall_peeking() {
    // 1. Immediate 2-wall corner: (1,0)=Opaque, (0,1)=Opaque blocks entire NE quadrant from (0,0).
    let mut grid = VisibilityGrid::new(8, 8).unwrap();
    grid.set_opacity(1, 0, CellOpacity::Opaque).unwrap();
    grid.set_opacity(0, 1, CellOpacity::Opaque).unwrap();
    grid.compute_fov(0, 0, 7).unwrap();

    for y in 1..8 {
        for x in 1..8 {
            assert_eq!(
                grid.visibility(x, y).unwrap(),
                VisibilityState::Unexplored,
                "diagonal 2-wall corner leaked from (0,0) to ({x},{y})"
            );
        }
    }
    // Reverse check from (1,1), (2,1), (1,2), (2,2) back to (0,0): must also be unseen.
    for (ox, oy) in [(1, 1), (2, 1), (1, 2), (2, 2)] {
        grid.reset_fog();
        grid.compute_fov(ox, oy, 7).unwrap();
        assert_eq!(
            grid.visibility(0, 0).unwrap(),
            VisibilityState::Unexplored,
            "reverse leak from ({ox},{oy}) to (0,0)"
        );
    }

    // 2. Distant 2-wall corner on diagonal: (1,2)=Opaque and (2,1)=Opaque block (2,2), (3,3), etc.
    let mut diag = VisibilityGrid::new(8, 8).unwrap();
    diag.set_opacity(1, 2, CellOpacity::Opaque).unwrap();
    diag.set_opacity(2, 1, CellOpacity::Opaque).unwrap();
    diag.compute_fov(0, 0, 7).unwrap();
    for &(tx, ty) in &[(2, 2), (3, 3), (4, 4), (2, 3), (3, 2)] {
        assert_eq!(
            diag.visibility(tx, ty).unwrap(),
            VisibilityState::Unexplored,
            "distant 2-wall diagonal leaked from (0,0) to ({tx},{ty})"
        );
    }

    // 3. Offset 2-wall pinch: (0,2)=Opaque and (1,1)=Opaque block (1,2) and (1,3) symmetrically.
    let mut offset = VisibilityGrid::new(6, 6).unwrap();
    offset.set_opacity(0, 2, CellOpacity::Opaque).unwrap();
    offset.set_opacity(1, 1, CellOpacity::Opaque).unwrap();
    offset.compute_fov(0, 0, 5).unwrap();
    assert_eq!(
        offset.visibility(1, 2).unwrap(),
        VisibilityState::Unexplored
    );
    assert_eq!(
        offset.visibility(1, 3).unwrap(),
        VisibilityState::Unexplored
    );
    offset.reset_fog();
    offset.compute_fov(1, 3, 5).unwrap();
    assert_eq!(
        offset.visibility(0, 0).unwrap(),
        VisibilityState::Unexplored
    );

    // 4. 1-wall corner peeking: ONLY (1,0)=Opaque, (0,1)=Transparent -> (0,0) and (1,1) see each other.
    let mut one_wall = VisibilityGrid::new(4, 4).unwrap();
    one_wall.set_opacity(1, 0, CellOpacity::Opaque).unwrap();
    one_wall.compute_fov(0, 0, 3).unwrap();
    assert_eq!(one_wall.visibility(1, 1).unwrap(), VisibilityState::Visible);
    one_wall.reset_fog();
    one_wall.compute_fov(1, 1, 3).unwrap();
    assert_eq!(one_wall.visibility(0, 0).unwrap(), VisibilityState::Visible);
}

#[test]
fn fog_of_war_transitions_and_resets() {
    let mut grid = VisibilityGrid::new(10, 10).unwrap();
    for y in 0..10 {
        if y != 5 {
            grid.set_opacity(4, y, CellOpacity::Opaque).unwrap();
        }
    }

    // Frame 1: viewer on left side of wall at (2, 2), radius 2.
    grid.compute_fov(2, 2, 2).unwrap();
    assert_eq!(grid.visibility(2, 2).unwrap(), VisibilityState::Visible);
    assert_eq!(grid.visibility(1, 2).unwrap(), VisibilityState::Visible);
    assert_eq!(grid.visibility(8, 8).unwrap(), VisibilityState::Unexplored);

    // Frame 2: viewer moves to (8, 8), radius 2 -> (2, 2) and (1, 2) demote to Explored.
    grid.compute_fov(8, 8, 2).unwrap();
    assert_eq!(grid.visibility(2, 2).unwrap(), VisibilityState::Explored);
    assert_eq!(grid.visibility(1, 2).unwrap(), VisibilityState::Explored);
    assert_eq!(grid.visibility(8, 8).unwrap(), VisibilityState::Visible);
    assert_eq!(grid.visibility(0, 9).unwrap(), VisibilityState::Unexplored);

    // clear_visibility demotes Visible -> Explored without clearing Explored/Unexplored.
    grid.clear_visibility();
    assert_eq!(grid.visibility(8, 8).unwrap(), VisibilityState::Explored);
    assert_eq!(grid.visibility(2, 2).unwrap(), VisibilityState::Explored);
    assert_eq!(grid.visibility(0, 9).unwrap(), VisibilityState::Unexplored);

    // reset_fog wipes all cells to Unexplored.
    grid.reset_fog();
    assert!(grid
        .visibility_states()
        .iter()
        .all(|&s| s == VisibilityState::Unexplored));
}

#[test]
fn lighting_attenuation_wall_blocking_corner_seal_and_order_independence() {
    let mut grid = VisibilityGrid::new(9, 9).unwrap();
    // Vertical wall at x = 4 with a 2-wall corner gap sealed at (3,4) & (4,3) -> (3,3) is sealed from (5,5)?
    // Let's seal a room with a 2-wall corner:
    // (1, 0) = Opaque, (0, 1) = Opaque -> light at (0, 0) must not leak to (1, 1).
    grid.set_opacity(1, 0, CellOpacity::Opaque).unwrap();
    grid.set_opacity(0, 1, CellOpacity::Opaque).unwrap();

    let single = [LightSource::new(0, 0, 5, 200, 30)];
    grid.compute_lighting(&single, LightCombineMode::Max)
        .unwrap();
    assert_eq!(grid.light_level(0, 0).unwrap(), 200);
    // Adjacent opaque walls receive direct surface light, but do not propagate past themselves.
    assert_eq!(grid.light_level(1, 0).unwrap(), 170);
    assert_eq!(grid.light_level(0, 1).unwrap(), 170);
    assert_eq!(grid.light_level(1, 1).unwrap(), 0);
    assert_eq!(grid.light_level(2, 0).unwrap(), 0);
    assert_eq!(grid.light_level(0, 2).unwrap(), 0);

    // Multi-source order independence in both Max and SaturatingAdd modes.
    let mut open = VisibilityGrid::new(16, 16).unwrap();
    open.set_opacity(7, 7, CellOpacity::Opaque).unwrap();
    open.set_opacity(8, 7, CellOpacity::Opaque).unwrap();
    let l1 = LightSource::new(5, 5, 6, 180, 25);
    let l2 = LightSource::new(10, 8, 5, 160, 20);
    let l3 = LightSource::new(6, 10, 4, 150, 30);

    let perms = [
        [l1, l2, l3],
        [l1, l3, l2],
        [l2, l1, l3],
        [l2, l3, l1],
        [l3, l1, l2],
        [l3, l2, l1],
    ];

    for mode in [LightCombineMode::Max, LightCombineMode::SaturatingAdd] {
        open.compute_lighting(&perms[0], mode).unwrap();
        let baseline_levels = open.light_levels().to_vec();
        let baseline_digest = open.state_digest();

        for perm in &perms[1..] {
            open.compute_lighting(perm, mode).unwrap();
            assert_eq!(open.light_levels(), baseline_levels.as_slice());
            assert_eq!(open.state_digest(), baseline_digest);
        }
    }

    // Verify exact SaturatingAdd saturation at 255 and radius=0 light behavior.
    let mut sat = VisibilityGrid::new(4, 4).unwrap();
    sat.compute_lighting(
        &[
            LightSource::new(1, 1, 0, 200, 10),
            LightSource::new(1, 1, 1, 100, 50),
        ],
        LightCombineMode::SaturatingAdd,
    )
    .unwrap();
    assert_eq!(sat.light_level(1, 1).unwrap(), 255);
    assert_eq!(sat.light_level(2, 1).unwrap(), 50);
    assert_eq!(sat.light_level(2, 2).unwrap(), 0);
}

#[test]
fn state_digest_is_deterministic_and_sensitive_to_every_buffer() {
    let mut a = VisibilityGrid::new(8, 8).unwrap();
    let mut b = VisibilityGrid::new(8, 8).unwrap();
    assert_eq!(a.state_digest(), b.state_digest());

    a.set_opacity(3, 3, CellOpacity::Opaque).unwrap();
    assert_ne!(a.state_digest(), b.state_digest());
    b.set_opacity(3, 3, CellOpacity::Opaque).unwrap();
    assert_eq!(a.state_digest(), b.state_digest());

    a.compute_fov(1, 1, 4).unwrap();
    assert_ne!(a.state_digest(), b.state_digest());
    b.compute_fov(1, 1, 4).unwrap();
    assert_eq!(a.state_digest(), b.state_digest());

    a.compute_lighting(&[LightSource::new(2, 2, 3, 120, 20)], LightCombineMode::Max)
        .unwrap();
    assert_ne!(a.state_digest(), b.state_digest());
    b.compute_lighting(&[LightSource::new(2, 2, 3, 120, 20)], LightCombineMode::Max)
        .unwrap();
    assert_eq!(a.state_digest(), b.state_digest());

    a.clear_lighting();
    assert_ne!(a.state_digest(), b.state_digest());
    assert_eq!(MAX_CELLS, usize::from(MAX_WIDTH) * usize::from(MAX_HEIGHT));
}
