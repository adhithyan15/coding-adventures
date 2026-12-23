//! Hostile-input CVE proof suite and seeded 2,500-case fuzz campaign for
//! `lighting2d-visibility` (`ITEM-36`).
//!
//! Covers:
//! - `CWE-20` / `CWE-125`: out-of-bounds origins (`i32::MIN`, `i32::MAX`, `-1`, `width`,
//!   `height`), zero-dimension and oversized grids, mismatched slice lengths, oversized FOV
//!   and light radii, too many light sources, and atomic state preservation on `Err`.
//! - `CWE-190`: `Slope` cross-multiplication and sign-negation overflow boundaries
//!   (`i64::MIN`, `i64::MAX`, zero denominator), `u8::MAX` intensity/falloff arithmetic,
//!   `SaturatingAdd` clamping, and `u32::MAX -> 1` BFS generation stamp wrapping.
//! - `CWE-400` / `CWE-674` / `CWE-835`: worst-case `256x256` checkerboard and serpentine
//!   corridor maps at `MAX_FOV_RADIUS = 64` and `MAX_LIGHT_SOURCES = 128` (`MAX_LIGHT_RADIUS = 32`),
//!   proving bounded work, zero recursion / stack overflow, and deterministic termination.
//! - Seeded 2,500-case hostile fuzz campaign (`SplitMix64`) verifying FOV symmetry,
//!   origin-always-visible, zero 2-wall immediate corner leaks, and 100% light
//!   slice-order independence.

#![forbid(unsafe_code)]

use lighting2d_visibility::{
    CellOpacity, LightCombineMode, LightSource, Slope, VisibilityError, VisibilityGrid,
    VisibilityState, MAX_CELLS, MAX_FOV_RADIUS, MAX_HEIGHT, MAX_LIGHT_RADIUS, MAX_LIGHT_SOURCES,
    MAX_WIDTH,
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

    fn next_u8(&mut self) -> u8 {
        (self.next_u64() >> 56) as u8
    }

    fn next_usize(&mut self, upper: usize) -> usize {
        (self.next_u64() as usize) % upper
    }
}

#[test]
fn cwe20_cwe125_out_of_bounds_and_dimension_rejections_preserve_state() {
    // Zero and oversized grid dimensions.
    for &(w, h) in &[
        (0, 0),
        (0, 1),
        (1, 0),
        (MAX_WIDTH + 1, 1),
        (1, MAX_HEIGHT + 1),
        (u16::MAX, u16::MAX),
    ] {
        assert_eq!(
            VisibilityGrid::new(w, h),
            Err(VisibilityError::InvalidDimensions)
        );
    }

    assert_eq!(
        VisibilityGrid::from_opacities(4, 4, &[CellOpacity::Transparent; 15]),
        Err(VisibilityError::InvalidDimensions)
    );
    assert_eq!(
        VisibilityGrid::from_opacities(4, 4, &[CellOpacity::Transparent; 17]),
        Err(VisibilityError::InvalidDimensions)
    );

    let mut grid = VisibilityGrid::new(8, 8).unwrap();
    grid.compute_fov(3, 3, 2).unwrap();
    grid.compute_lighting(&[LightSource::new(3, 3, 3, 180, 20)], LightCombineMode::Max)
        .unwrap();
    let baseline = grid.clone();
    let baseline_digest = grid.state_digest();

    // Out-of-bounds query/mutation coordinates including i32::MIN / i32::MAX.
    for &(ox, oy) in &[
        (i32::MIN, 0),
        (0, i32::MIN),
        (i32::MAX, 0),
        (0, i32::MAX),
        (-1, 0),
        (0, -1),
        (8, 0),
        (0, 8),
        (8, 8),
    ] {
        assert_eq!(grid.opacity(ox, oy), Err(VisibilityError::OutOfBounds));
        assert_eq!(
            grid.set_opacity(ox, oy, CellOpacity::Opaque),
            Err(VisibilityError::OutOfBounds)
        );
        assert_eq!(grid.visibility(ox, oy), Err(VisibilityError::OutOfBounds));
        assert_eq!(grid.light_level(ox, oy), Err(VisibilityError::OutOfBounds));
        assert_eq!(
            grid.compute_fov(ox, oy, 2),
            Err(VisibilityError::OutOfBounds)
        );
        assert_eq!(grid, baseline);
        assert_eq!(grid.state_digest(), baseline_digest);

        // Out-of-bounds light source (even after a valid light at index 0) leaves state untouched.
        let lights = [
            LightSource::new(1, 1, 2, 255, 10),
            LightSource::new(ox, oy, 2, 255, 10),
        ];
        assert_eq!(
            grid.compute_lighting(&lights, LightCombineMode::SaturatingAdd),
            Err(VisibilityError::OutOfBounds)
        );
        assert_eq!(grid, baseline);
        assert_eq!(grid.state_digest(), baseline_digest);
    }

    // Oversized FOV radius leaves visibility untouched.
    assert_eq!(
        grid.compute_fov(3, 3, MAX_FOV_RADIUS + 1),
        Err(VisibilityError::FovRadiusTooLarge)
    );
    assert_eq!(
        grid.compute_fov(3, 3, u16::MAX),
        Err(VisibilityError::FovRadiusTooLarge)
    );
    assert_eq!(grid, baseline);

    // Oversized light radius leaves lighting untouched.
    assert_eq!(
        grid.compute_lighting(
            &[
                LightSource::new(2, 2, 4, 100, 10),
                LightSource::new(4, 4, MAX_LIGHT_RADIUS + 1, 100, 10),
            ],
            LightCombineMode::Max,
        ),
        Err(VisibilityError::LightRadiusTooLarge)
    );
    assert_eq!(
        grid.compute_lighting(
            &[LightSource::new(4, 4, u8::MAX, 100, 10)],
            LightCombineMode::Max,
        ),
        Err(VisibilityError::LightRadiusTooLarge)
    );
    assert_eq!(grid, baseline);

    // Too many light sources (> MAX_LIGHT_SOURCES) leaves lighting untouched.
    let too_many = vec![LightSource::new(0, 0, 1, 100, 10); MAX_LIGHT_SOURCES + 1];
    assert_eq!(
        grid.compute_lighting(&too_many, LightCombineMode::SaturatingAdd),
        Err(VisibilityError::TooManyLightSources)
    );
    assert_eq!(grid, baseline);
}

#[test]
fn cwe190_slope_and_lighting_extreme_arithmetic_and_u32_wrap() {
    assert_eq!(Slope::new(1, 0), Err(VisibilityError::InvalidSlope));
    assert_eq!(Slope::new(0, 0), Err(VisibilityError::InvalidSlope));
    assert_eq!(
        Slope::new(i64::MIN, -1),
        Err(VisibilityError::ArithmeticOverflow)
    );
    assert_eq!(
        Slope::new(1, i64::MIN),
        Err(VisibilityError::ArithmeticOverflow)
    );
    assert_eq!(
        Slope::new(i64::MIN, 1).unwrap().round_ties_up(i64::MAX),
        Err(VisibilityError::ArithmeticOverflow)
    );

    // Extreme cross-multiplied comparisons without i64 overflow.
    let s_max = Slope::new(i64::MAX, i64::MAX - 1).unwrap();
    let s_one = Slope::new(i64::MAX, i64::MAX).unwrap();
    let s_neg = Slope::new(i64::MIN + 1, i64::MAX).unwrap();
    assert_eq!(s_one, Slope::ONE);
    assert!(s_max > s_one);
    assert!(s_neg < Slope::ZERO);

    // Lighting extreme u8::MAX intensity and falloff + 128 saturated lights.
    let mut grid = VisibilityGrid::new(16, 16).unwrap();
    let extreme_lights =
        vec![LightSource::new(8, 8, MAX_LIGHT_RADIUS, u8::MAX, u8::MAX); MAX_LIGHT_SOURCES];
    grid.compute_lighting(&extreme_lights, LightCombineMode::SaturatingAdd)
        .unwrap();
    assert_eq!(grid.light_level(8, 8).unwrap(), u8::MAX);
    assert_eq!(grid.light_level(8, 7).unwrap(), 0);

    // u32::MAX generation stamp wrap without stale aliasing.
    let mut wrap_grid = VisibilityGrid::with_initial_light_generation(8, 8, u32::MAX - 1).unwrap();
    wrap_grid
        .compute_lighting(&[LightSource::new(0, 0, 3, 200, 20)], LightCombineMode::Max)
        .unwrap();
    assert_eq!(wrap_grid.light_generation(), u32::MAX);
    assert_eq!(wrap_grid.light_level(2, 0).unwrap(), 160);

    // Next call wraps u32::MAX -> 1 and clears visited marks cleanly.
    wrap_grid
        .compute_lighting(&[LightSource::new(0, 0, 2, 100, 10)], LightCombineMode::Max)
        .unwrap();
    assert_eq!(wrap_grid.light_generation(), 1);
    assert_eq!(wrap_grid.light_level(2, 0).unwrap(), 80);
    assert_eq!(wrap_grid.light_level(3, 0).unwrap(), 0);
}

#[test]
fn cwe400_cwe674_cwe835_worst_case_256x256_checkerboard_and_128_lights() {
    let mut grid = VisibilityGrid::new(MAX_WIDTH, MAX_HEIGHT).unwrap();
    assert_eq!(grid.cell_count(), MAX_CELLS);

    for y in 0..i32::from(MAX_HEIGHT) {
        for x in 0..i32::from(MAX_WIDTH) {
            if (x + y) % 2 == 1 {
                grid.set_opacity(x, y, CellOpacity::Opaque).unwrap();
            }
        }
    }

    // Worst-case fragmentation on 256x256 checkerboard at MAX_FOV_RADIUS = 64.
    grid.compute_fov(128, 128, MAX_FOV_RADIUS).unwrap();
    assert_eq!(grid.visibility(128, 128).unwrap(), VisibilityState::Visible);

    // Open 256x256 grid with 128 overlapping lights at MAX_LIGHT_RADIUS = 32.
    grid.fill_opacity(CellOpacity::Transparent);
    let mut lights = Vec::with_capacity(MAX_LIGHT_SOURCES);
    for i in 0..MAX_LIGHT_SOURCES {
        let x = ((i * 17) % 256) as i32;
        let y = ((i * 31) % 256) as i32;
        lights.push(LightSource::new(x, y, MAX_LIGHT_RADIUS, 200, 5));
    }
    grid.compute_lighting(&lights, LightCombineMode::SaturatingAdd)
        .unwrap();
    let d1 = grid.state_digest();
    lights.reverse();
    grid.compute_lighting(&lights, LightCombineMode::SaturatingAdd)
        .unwrap();
    assert_eq!(grid.state_digest(), d1);
}

#[test]
fn seeded_2500_case_fuzz_fov_symmetry_corner_safety_and_light_order_independence() {
    let mut rng = SplitMix64(0xCAFE_BABE_DEAD_BEEF);

    for case in 0..2_500_usize {
        let w = (rng.next_usize(14) + 3) as u16;
        let h = (rng.next_usize(14) + 3) as u16;
        let mut grid = VisibilityGrid::new(w, h).unwrap();

        let wall_pct = (case % 5) * 15 + 10; // 10%, 25%, 40%, 55%, 70%
        for y in 0..i32::from(h) {
            for x in 0..i32::from(w) {
                if rng.next_usize(100) < wall_pct {
                    grid.set_opacity(x, y, CellOpacity::Opaque).unwrap();
                }
            }
        }

        // 1. Verify FOV symmetry & immediate 2-wall corner non-leak on sampled origin pairs.
        let radius = rng.next_usize(12) as u16;
        let ax = rng.next_usize(usize::from(w)) as i32;
        let ay = rng.next_usize(usize::from(h)) as i32;
        let bx = rng.next_usize(usize::from(w)) as i32;
        let by = rng.next_usize(usize::from(h)) as i32;

        grid.reset_fog();
        grid.compute_fov(ax, ay, radius).unwrap();
        assert_eq!(grid.visibility(ax, ay).unwrap(), VisibilityState::Visible);

        // Immediate 2-wall diagonal check around (ax, ay).
        if radius >= 2 {
            for &(sx, sy) in &[(1, 1), (1, -1), (-1, 1), (-1, -1)] {
                let diag_x = ax + sx;
                let diag_y = ay + sy;
                if grid.in_bounds(diag_x, diag_y) {
                    let c1_opaque = grid.opacity(ax + sx, ay).unwrap() == CellOpacity::Opaque;
                    let c2_opaque = grid.opacity(ax, ay + sy).unwrap() == CellOpacity::Opaque;
                    if c1_opaque && c2_opaque {
                        assert_eq!(
                            grid.visibility(diag_x, diag_y).unwrap(),
                            VisibilityState::Unexplored,
                            "case {case}: 2-wall corner leak from ({ax},{ay}) to ({diag_x},{diag_y})"
                        );
                    }
                }
            }
        }

        let a_sees_b = grid.visibility(bx, by).unwrap() == VisibilityState::Visible;
        if grid.opacity(ax, ay).unwrap() == CellOpacity::Transparent
            && grid.opacity(bx, by).unwrap() == CellOpacity::Transparent
        {
            grid.reset_fog();
            grid.compute_fov(bx, by, radius).unwrap();
            assert_eq!(grid.visibility(bx, by).unwrap(), VisibilityState::Visible);
            let b_sees_a = grid.visibility(ax, ay).unwrap() == VisibilityState::Visible;
            assert_eq!(
                a_sees_b, b_sees_a,
                "case {case}: FOV asymmetry between ({ax},{ay}) and ({bx},{by}) at radius {radius}"
            );
        }

        // 2. Verify multi-source light order independence under random shuffle.
        let n_lights = rng.next_usize(10);
        let mut lights = Vec::with_capacity(n_lights);
        for _ in 0..n_lights {
            lights.push(LightSource::new(
                rng.next_usize(usize::from(w)) as i32,
                rng.next_usize(usize::from(h)) as i32,
                rng.next_usize(usize::from(MAX_LIGHT_RADIUS) + 1) as u8,
                rng.next_u8(),
                rng.next_u8(),
            ));
        }

        let mode = if case % 2 == 0 {
            LightCombineMode::Max
        } else {
            LightCombineMode::SaturatingAdd
        };
        grid.compute_lighting(&lights, mode).unwrap();
        let expected_levels = grid.light_levels().to_vec();
        let expected_digest = grid.state_digest();

        // Deterministic Fisher-Yates shuffle on lights slice.
        if lights.len() > 1 {
            for i in (1..lights.len()).rev() {
                let j = rng.next_usize(i + 1);
                lights.swap(i, j);
            }
        }
        grid.compute_lighting(&lights, mode).unwrap();
        assert_eq!(
            grid.light_levels(),
            expected_levels.as_slice(),
            "case {case}: light order changed light_levels"
        );
        assert_eq!(
            grid.state_digest(),
            expected_digest,
            "case {case}: light order changed state_digest"
        );
    }
}
