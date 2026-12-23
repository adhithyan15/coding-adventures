//! Hostile-input CVE proof suite and seeded >= 2,500-case fuzz campaign for
//! `particles2d-pool` (`ITEM-38`).
//!
//! Covers:
//! - `CWE-20`: invalid capacities (`0`, `MAX_PARTICLES + 1`, `usize::MAX`), `ttl_min == 0`,
//!   `ttl_min > ttl_max`, `speed_min_q8 > speed_max_q8`, `count > MAX_BURST`, and
//!   `drag_shift > 8` rejected atomically without mutating pool state.
//! - `CWE-190`: `i32::MIN` / `i32::MAX` positions, velocities, speeds, and gravity,
//!   `u16::MAX` TTLs, and `u64::MAX` / `0` seeds with zero overflow or divide-by-zero panics.
//! - `CWE-400` / `CWE-835`: 10,500-iteration `emit_burst` + `step` flood under both
//!   `OverflowPolicy::DropNew` and `OverflowPolicy::OverwriteOldest`, staying strictly
//!   bounded `<= capacity`.
//! - Deterministic `2,600`-case hostile fuzz campaign verifying atomic error preservation,
//!   capacity invariants, and bit-exact headless parity.

#![forbid(unsafe_code)]

use particles2d_pool::{
    lerp_rgba32, EmitterSpec, OverflowPolicy, ParticleError, ParticlePool, ParticleSnapshot,
    MAX_BURST, MAX_DRAG_SHIFT, MAX_PARTICLES, Q8_ONE,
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

    fn next_u16(&mut self) -> u16 {
        (self.next_u64() >> 48) as u16
    }

    fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    fn next_i32_hostile(&mut self) -> i32 {
        match self.next_u64() % 8 {
            0 => i32::MIN,
            1 => i32::MAX,
            2 => i32::MIN + 1,
            3 => i32::MAX - 1,
            4 => 0,
            5 => -1,
            _ => self.next_u32() as i32,
        }
    }
}

fn valid_baseline_spec() -> EmitterSpec {
    EmitterSpec {
        origin_x_q8: 32 * Q8_ONE,
        origin_y_q8: 48 * Q8_ONE,
        count: 12,
        speed_min_q8: Q8_ONE,
        speed_max_q8: 3 * Q8_ONE,
        gravity_y_q8: 32,
        drag_shift: 3,
        ttl_min: 10,
        ttl_max: 20,
        size_px: 2,
        color_start_rgba: 0xAABB_CCFF,
        color_end_rgba: 0x1122_3300,
        kind: 5,
        spread_mask: 0xFF,
    }
}

#[test]
fn cwe20_invalid_capacities_and_emitter_specs_rejected_atomically() {
    for &bad_cap in &[0, MAX_PARTICLES + 1, MAX_PARTICLES + 1024, usize::MAX] {
        for &policy in &[OverflowPolicy::DropNew, OverflowPolicy::OverwriteOldest] {
            assert_eq!(
                ParticlePool::new(bad_cap, policy),
                Err(ParticleError::InvalidCapacity)
            );
        }
    }

    let mut pool = ParticlePool::new(32, OverflowPolicy::OverwriteOldest).unwrap();
    pool.emit_burst(&valid_baseline_spec(), 1234).unwrap();
    pool.step(16, 2).unwrap();
    let baseline = pool.clone();
    let baseline_digest = pool.state_digest();

    // 1. count > MAX_BURST
    for &bad_count in &[MAX_BURST + 1, MAX_BURST + 100, u16::MAX] {
        let mut bad = valid_baseline_spec();
        bad.count = bad_count;
        assert_eq!(
            pool.emit_burst(&bad, 99),
            Err(ParticleError::InvalidBurstCount)
        );
        assert_eq!(pool, baseline);
        assert_eq!(pool.state_digest(), baseline_digest);
    }

    // 2. ttl_min == 0 or ttl_min > ttl_max
    for &(ttl_min, ttl_max) in &[(0, 0), (0, 10), (11, 10), (u16::MAX, 1)] {
        let mut bad = valid_baseline_spec();
        bad.ttl_min = ttl_min;
        bad.ttl_max = ttl_max;
        assert_eq!(
            pool.emit_burst(&bad, 99),
            Err(ParticleError::InvalidTtlRange)
        );
        assert_eq!(pool, baseline);
        assert_eq!(pool.state_digest(), baseline_digest);
    }

    // 3. speed_min_q8 > speed_max_q8
    for &(min_s, max_s) in &[(1, 0), (i32::MAX, i32::MIN), (-10, -11)] {
        let mut bad = valid_baseline_spec();
        bad.speed_min_q8 = min_s;
        bad.speed_max_q8 = max_s;
        assert_eq!(
            pool.emit_burst(&bad, 99),
            Err(ParticleError::InvalidSpeedRange)
        );
        assert_eq!(pool, baseline);
        assert_eq!(pool.state_digest(), baseline_digest);
    }

    // 4. drag_shift > 8 in both emit_burst and step
    for &bad_drag in &[MAX_DRAG_SHIFT + 1, 16, 31, 64, u8::MAX] {
        let mut bad = valid_baseline_spec();
        bad.drag_shift = bad_drag;
        assert_eq!(
            pool.emit_burst(&bad, 99),
            Err(ParticleError::InvalidDragShift)
        );
        assert_eq!(pool, baseline);
        assert_eq!(pool.state_digest(), baseline_digest);

        assert_eq!(
            pool.step(i32::MAX, bad_drag),
            Err(ParticleError::InvalidDragShift)
        );
        assert_eq!(pool, baseline);
        assert_eq!(pool.state_digest(), baseline_digest);
    }
}

#[test]
fn cwe190_extreme_bounds_no_overflow_or_div_by_zero() {
    let mut pool = ParticlePool::new(64, OverflowPolicy::OverwriteOldest).unwrap();

    let extreme_specs = [
        EmitterSpec {
            origin_x_q8: i32::MIN,
            origin_y_q8: i32::MAX,
            count: 32,
            speed_min_q8: i32::MIN,
            speed_max_q8: i32::MAX,
            gravity_y_q8: i32::MIN,
            drag_shift: 0,
            ttl_min: u16::MAX,
            ttl_max: u16::MAX,
            size_px: u8::MAX,
            color_start_rgba: u32::MAX,
            color_end_rgba: 0,
            kind: u8::MAX,
            spread_mask: 0xFF,
        },
        EmitterSpec {
            origin_x_q8: i32::MAX,
            origin_y_q8: i32::MIN,
            count: 32,
            speed_min_q8: i32::MIN,
            speed_max_q8: i32::MIN,
            gravity_y_q8: i32::MAX,
            drag_shift: MAX_DRAG_SHIFT,
            ttl_min: 1,
            ttl_max: u16::MAX,
            size_px: 0,
            color_start_rgba: 0,
            color_end_rgba: u32::MAX,
            kind: 0,
            spread_mask: 0xFF,
        },
    ];

    for &seed in &[0_u64, 1, u64::MAX - 1, u64::MAX] {
        for spec in &extreme_specs {
            pool.emit_burst(spec, seed).unwrap();
        }
    }

    for shift in 0..=MAX_DRAG_SHIFT {
        pool.step(i32::MAX, shift).unwrap();
        pool.step(i32::MIN, shift).unwrap();
    }

    // Extreme integer RGBA32 lerp boundaries including max_ttl = 0 and u16::MAX.
    assert_eq!(lerp_rgba32(u32::MAX, 0, u16::MAX, u16::MAX), 0);
    assert_eq!(lerp_rgba32(0, u32::MAX, u16::MAX, u16::MAX), u32::MAX);
    assert_eq!(lerp_rgba32(0x1234_5678, 0x9ABC_DEF0, 0, 0), 0x9ABC_DEF0);
    assert_ne!(pool.state_digest(), [0_u8; 32]);
}

#[test]
fn cwe400_cwe835_10000_burst_step_flood_stays_strictly_bounded() {
    for &policy in &[OverflowPolicy::DropNew, OverflowPolicy::OverwriteOldest] {
        let cap = 128;
        let mut pool_a = ParticlePool::new(cap, policy).unwrap();
        let mut pool_b = ParticlePool::new(cap, policy).unwrap();

        let spec = EmitterSpec {
            origin_x_q8: 0,
            origin_y_q8: 0,
            count: 32,
            speed_min_q8: -512,
            speed_max_q8: 512,
            gravity_y_q8: 16,
            drag_shift: 4,
            ttl_min: 1,
            ttl_max: 24,
            size_px: 2,
            color_start_rgba: 0xFF00_00FF,
            color_end_rgba: 0x0000_FF00,
            kind: 3,
            spread_mask: 0xFF,
        };

        for tick in 0_u64..10_500 {
            let seed = tick.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xA5A5_5A5A;
            pool_a.emit_burst(&spec, seed).unwrap();
            pool_b.emit_burst(&spec, seed).unwrap();
            assert!(pool_a.live_count() <= cap);

            pool_a.step(spec.gravity_y_q8, spec.drag_shift).unwrap();
            pool_b.step(spec.gravity_y_q8, spec.drag_shift).unwrap();
            assert!(pool_a.live_count() <= cap);
        }

        assert_eq!(pool_a.state_digest(), pool_b.state_digest());
        assert_eq!(pool_a.total_emitted() + pool_a.total_dropped(), 10_500 * 32);
    }

    // Max-capacity flood burst at MAX_PARTICLES = 4_096 with MAX_BURST = 256.
    let mut max_pool = ParticlePool::new(MAX_PARTICLES, OverflowPolicy::OverwriteOldest).unwrap();
    let max_spec = EmitterSpec {
        count: MAX_BURST,
        ttl_min: 100,
        ttl_max: 100,
        ..valid_baseline_spec()
    };
    for tick in 0_u64..32 {
        max_pool.emit_burst(&max_spec, tick).unwrap();
        assert!(max_pool.live_count() <= MAX_PARTICLES);
        max_pool
            .step(max_spec.gravity_y_q8, max_spec.drag_shift)
            .unwrap();
        assert!(max_pool.live_count() <= MAX_PARTICLES);
    }
    assert_eq!(max_pool.live_count(), MAX_PARTICLES);
    assert_eq!(max_pool.total_overwritten(), 4_096);
}

#[test]
fn seeded_2600_case_hostile_fuzz_campaign() {
    let mut rng = SplitMix64(0xDEAD_BEEF_CAFE_BABE);
    let mut pool_drop = ParticlePool::new(64, OverflowPolicy::DropNew).unwrap();
    let mut pool_over_a = ParticlePool::new(64, OverflowPolicy::OverwriteOldest).unwrap();
    let mut pool_over_b = ParticlePool::new(64, OverflowPolicy::OverwriteOldest).unwrap();
    let mut snap_buf = vec![ParticleSnapshot::default(); 64];

    for case in 0..2_600 {
        let count = match case % 13 {
            0 => MAX_BURST + 1 + (rng.next_u16() % 100),
            1 => 0,
            2 => MAX_BURST,
            _ => rng.next_u16() % (MAX_BURST + 1),
        };
        let ttl_min = if case % 17 == 0 {
            0
        } else {
            1 + (rng.next_u16() % 40)
        };
        let ttl_max = if case % 19 == 0 {
            ttl_min.saturating_sub(1)
        } else {
            ttl_min.saturating_add(rng.next_u16() % 40)
        };
        let speed_min_q8 = rng.next_i32_hostile();
        let speed_max_q8 = if case % 23 == 0 && speed_min_q8 > i32::MIN {
            speed_min_q8 - 1
        } else if speed_min_q8 == i32::MAX {
            i32::MAX
        } else {
            let delta = (rng.next_u32() % 4096) as i32;
            speed_min_q8.saturating_add(delta).max(speed_min_q8)
        };
        let drag_shift = if case % 29 == 0 {
            MAX_DRAG_SHIFT + 1 + (rng.next_u8() % 16)
        } else {
            rng.next_u8() % (MAX_DRAG_SHIFT + 1)
        };

        let spec = EmitterSpec {
            origin_x_q8: rng.next_i32_hostile(),
            origin_y_q8: rng.next_i32_hostile(),
            count,
            speed_min_q8,
            speed_max_q8,
            gravity_y_q8: rng.next_i32_hostile(),
            drag_shift,
            ttl_min,
            ttl_max,
            size_px: rng.next_u8(),
            color_start_rgba: rng.next_u32(),
            color_end_rgba: rng.next_u32(),
            kind: rng.next_u8(),
            spread_mask: rng.next_u8(),
        };
        let seed = rng.next_u64();

        let expected_ok = spec.validate().is_ok();
        let drop_snap = pool_drop.clone();
        let over_snap = pool_over_a.clone();

        let res_drop = pool_drop.emit_burst(&spec, seed);
        let res_over_a = pool_over_a.emit_burst(&spec, seed);
        let res_over_b = pool_over_b.emit_burst(&spec, seed);

        assert_eq!(res_drop.is_ok(), expected_ok);
        assert_eq!(res_over_a, res_over_b);

        if !expected_ok {
            assert_eq!(pool_drop, drop_snap);
            assert_eq!(pool_over_a, over_snap);
        }

        assert!(pool_drop.live_count() <= 64);
        assert!(pool_over_a.live_count() <= 64);

        let step_grav = rng.next_i32_hostile();
        let step_drag = if case % 31 == 0 { 9 } else { rng.next_u8() % 9 };
        let s_drop = pool_drop.step(step_grav, step_drag);
        let s_over_a = pool_over_a.step(step_grav, step_drag);
        let s_over_b = pool_over_b.step(step_grav, step_drag);
        assert_eq!(s_drop.is_ok(), step_drag <= MAX_DRAG_SHIFT);
        assert_eq!(s_over_a, s_over_b);

        let written = pool_over_a.snapshot_particles(&mut snap_buf);
        assert_eq!(written, pool_over_a.live_count());
        assert_eq!(pool_over_a.state_digest(), pool_over_b.state_digest());

        if case % 250 == 249 {
            pool_drop.clear();
            pool_over_a.clear();
            pool_over_b.clear();
        }
    }
}
