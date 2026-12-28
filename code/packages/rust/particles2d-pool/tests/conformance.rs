//! Conformance, Q24.8 kinematics, RGBA32 integer lerp, pool policy, and golden-digest
//! verification suite for `particles2d-pool` (`ITEM-38`).

#![forbid(unsafe_code)]

use particles2d_pool::{
    lerp_rgba32, validate_burst_count, validate_capacity, validate_drag_shift,
    validate_speed_range, validate_ttl_range, EmitterSpec, OverflowPolicy, Particle, ParticleError,
    ParticlePool, ParticleSnapshot, PureCapabilities, MAX_BURST, MAX_DRAG_SHIFT, MAX_PARTICLES,
    Q8_ONE,
};

fn base_spec() -> EmitterSpec {
    EmitterSpec {
        origin_x_q8: 10 * Q8_ONE,
        origin_y_q8: 20 * Q8_ONE,
        count: 8,
        speed_min_q8: Q8_ONE,
        speed_max_q8: 4 * Q8_ONE,
        gravity_y_q8: Q8_ONE / 4,
        drag_shift: 2,
        ttl_min: 4,
        ttl_max: 8,
        size_px: 3,
        color_start_rgba: 0xFF80_40FF,
        color_end_rgba: 0x0020_8000,
        kind: 7,
        spread_mask: 0xFF,
    }
}

#[test]
fn warrant_scalar_validators_match_domain_boundaries() {
    assert_eq!(validate_capacity(1), Ok(true));
    assert_eq!(validate_capacity(MAX_PARTICLES), Ok(true));
    assert_eq!(validate_capacity(0), Err(ParticleError::InvalidCapacity));
    assert_eq!(
        validate_capacity(MAX_PARTICLES + 1),
        Err(ParticleError::InvalidCapacity)
    );

    assert_eq!(validate_burst_count(0), Ok(true));
    assert_eq!(validate_burst_count(MAX_BURST), Ok(true));
    assert_eq!(
        validate_burst_count(MAX_BURST + 1),
        Err(ParticleError::InvalidBurstCount)
    );

    assert_eq!(validate_ttl_range(1, 1), Ok(true));
    assert_eq!(validate_ttl_range(1, u16::MAX), Ok(true));
    assert_eq!(
        validate_ttl_range(0, 10),
        Err(ParticleError::InvalidTtlRange)
    );
    assert_eq!(
        validate_ttl_range(11, 10),
        Err(ParticleError::InvalidTtlRange)
    );

    assert_eq!(validate_speed_range(i32::MIN, i32::MAX), Ok(true));
    assert_eq!(validate_speed_range(-256, -256), Ok(true));
    assert_eq!(
        validate_speed_range(257, 256),
        Err(ParticleError::InvalidSpeedRange)
    );

    for shift in 0..=MAX_DRAG_SHIFT {
        assert_eq!(validate_drag_shift(shift), Ok(true));
    }
    assert_eq!(
        validate_drag_shift(MAX_DRAG_SHIFT + 1),
        Err(ParticleError::InvalidDragShift)
    );
}

#[test]
fn pure_capabilities_witness_is_constructible() {
    let witness = PureCapabilities;
    assert_eq!(witness, PureCapabilities);
}

#[test]
fn emit_burst_is_deterministic_and_free_of_global_state() {
    let spec = base_spec();
    let mut pool_a = ParticlePool::new(64, OverflowPolicy::DropNew).unwrap();
    let mut pool_b = ParticlePool::new(64, OverflowPolicy::DropNew).unwrap();

    // Emit unrelated bursts on pool_b first, then clear and emit with the same seed.
    let mut noise = base_spec();
    noise.count = 32;
    pool_b.emit_burst(&noise, 999_999).unwrap();
    pool_b.step_with_spec(&noise).unwrap();
    pool_b.clear();

    let report_a = pool_a.emit_burst(&spec, 0x1234_5678_9ABC_DEF0).unwrap();
    let report_b = pool_b.emit_burst(&spec, 0x1234_5678_9ABC_DEF0).unwrap();
    assert_eq!(report_a, report_b);
    assert_eq!(pool_a.state_digest(), pool_b.state_digest());

    let mut snap_a = vec![ParticleSnapshot::default(); 64];
    let mut snap_b = vec![ParticleSnapshot::default(); 64];
    let n_a = pool_a.snapshot_particles(&mut snap_a);
    let n_b = pool_b.snapshot_particles(&mut snap_b);
    assert_eq!(n_a, spec.count as usize);
    assert_eq!(snap_a[..n_a], snap_b[..n_b]);

    // Different seed changes the particle stream and digest.
    let mut pool_c = ParticlePool::new(64, OverflowPolicy::DropNew).unwrap();
    pool_c.emit_burst(&spec, 0x1234_5678_9ABC_DEF1).unwrap();
    assert_ne!(pool_a.state_digest(), pool_c.state_digest());

    // count == 0 is a valid no-op.
    let mut zero_spec = spec;
    zero_spec.count = 0;
    let before = pool_a.state_digest();
    let rep = pool_a.emit_burst(&zero_spec, 42).unwrap();
    assert_eq!(rep.spawned, 0);
    assert_eq!(rep.dropped, 0);
    assert_eq!(rep.overwritten, 0);
    assert_eq!(pool_a.state_digest(), before);
}

#[test]
fn q24_8_kinematics_gravity_and_symmetric_drag_match_exact_integer_math() {
    let mut pool = ParticlePool::new(8, OverflowPolicy::DropNew).unwrap();

    // Positive +X particle with spread_mask = 0 -> angle 0 -> (+speed, 0).
    let pos_spec = EmitterSpec {
        origin_x_q8: 0,
        origin_y_q8: 0,
        count: 1,
        speed_min_q8: 2 * Q8_ONE, // 512
        speed_max_q8: 2 * Q8_ONE,
        gravity_y_q8: 64,
        drag_shift: 2, // divisor 4
        ttl_min: 5,
        ttl_max: 5,
        size_px: 2,
        color_start_rgba: 0xFFFF_FFFF,
        color_end_rgba: 0x0000_0000,
        kind: 1,
        spread_mask: 0,
    };
    // Symmetric negative -X particle using negative speed_min/max.
    let neg_spec = EmitterSpec {
        speed_min_q8: -2 * Q8_ONE, // -512
        speed_max_q8: -2 * Q8_ONE,
        ..pos_spec
    };

    pool.emit_burst(&pos_spec, 1).unwrap();
    pool.emit_burst(&neg_spec, 1).unwrap();

    // Tick 1 with gravity = +64, drag_shift = 2 (divisor 4):
    //   pos: vx = 512 - 512/4 = 384, vy = (0 + 64) - 64/4 = 48
    //   neg: vx = -512 - (-512)/4 = -384, vy = 48
    let step1 = pool.step(64, 2).unwrap();
    assert_eq!(step1.surviving, 2);
    assert_eq!(step1.expired, 0);

    let mut snap = [ParticleSnapshot::default(); 2];
    assert_eq!(pool.snapshot_particles(&mut snap), 2);
    assert_eq!(snap[0].vel_x_q8, 384);
    assert_eq!(snap[0].vel_y_q8, 48);
    assert_eq!(snap[0].pos_x_q8, 384);
    assert_eq!(snap[0].pos_y_q8, 48);
    assert_eq!(snap[0].ttl_ticks, 4);

    // Exact X symmetry between +v and -v.
    assert_eq!(snap[1].vel_x_q8, -384);
    assert_eq!(snap[1].pos_x_q8, -384);
    assert_eq!(snap[1].vel_y_q8, 48);
    assert_eq!(snap[1].pos_y_q8, 48);

    // Zero drag (drag_shift = 0) preserves horizontal velocity without damping.
    let step2 = pool.step(0, 0).unwrap();
    assert_eq!(step2.surviving, 2);
    assert_eq!(pool.snapshot_particles(&mut snap), 2);
    assert_eq!(snap[0].vel_x_q8, 384);
    assert_eq!(snap[0].pos_x_q8, 768);
    assert_eq!(snap[0].pos_x_q8 >> 8, 3);
}

#[test]
fn pure_integer_rgba32_lerp_and_expiration_recycling() {
    // Direct lerp verification against `(t * end + (max - t) * start) / max`.
    let start = 0xFF00_8040_u32;
    let end = 0x00FF_00C0_u32;
    assert_eq!(lerp_rgba32(start, end, 0, 4), start);
    assert_eq!(lerp_rgba32(start, end, 4, 4), end);
    assert_eq!(lerp_rgba32(start, end, 1, 0), end); // defensive max_ttl == 0

    // At t = 1, max = 4:
    //   R = (1*0 + 3*255)/4 = 191 (0xBF)
    //   G = (1*255 + 3*0)/4 = 63  (0x3F)
    //   B = (1*0 + 3*128)/4 = 96  (0x60)
    //   A = (1*192 + 3*64)/4 = 96 (0x60)
    assert_eq!(lerp_rgba32(start, end, 1, 4), 0xBF3F_6060);

    let p = Particle {
        pos_x_q8: 2560,
        pos_y_q8: -512,
        vel_x_q8: 0,
        vel_y_q8: 0,
        ttl_ticks: 3,
        max_ttl_ticks: 4,
        size_px: 1,
        color_start_rgba: start,
        color_end_rgba: end,
        kind: 0,
        seed_tag: 0,
    };
    assert_eq!(p.pos_x_px(), 10);
    assert_eq!(p.pos_y_px(), -2);
    assert_eq!(p.interpolated_color_rgba(), 0xBF3F_6060);

    // Pool lifecycle: 4-tick particle expires on tick 4 and is recycled cleanly.
    let mut pool = ParticlePool::new(4, OverflowPolicy::DropNew).unwrap();
    let spec = EmitterSpec {
        origin_x_q8: 0,
        origin_y_q8: 0,
        count: 1,
        speed_min_q8: 0,
        speed_max_q8: 0,
        gravity_y_q8: 0,
        drag_shift: 0,
        ttl_min: 4,
        ttl_max: 4,
        size_px: 2,
        color_start_rgba: start,
        color_end_rgba: end,
        kind: 2,
        spread_mask: 0,
    };
    pool.emit_burst(&spec, 7).unwrap();
    let mut snap = [ParticleSnapshot::default(); 1];
    assert_eq!(pool.snapshot_particles(&mut snap), 1);
    assert_eq!(snap[0].color_rgba, start);

    for expected_elapsed in 1_u16..=3 {
        let rep = pool.step(0, 0).unwrap();
        assert_eq!(rep.surviving, 1);
        assert_eq!(rep.expired, 0);
        assert_eq!(pool.snapshot_particles(&mut snap), 1);
        assert_eq!(
            snap[0].color_rgba,
            lerp_rgba32(start, end, expected_elapsed, 4)
        );
    }

    let final_step = pool.step(0, 0).unwrap();
    assert_eq!(final_step.surviving, 0);
    assert_eq!(final_step.expired, 1);
    assert!(pool.is_empty());
    assert_eq!(pool.total_expired(), 1);
}

#[test]
fn overflow_policies_drop_new_vs_overwrite_oldest() {
    let mut spec = base_spec();
    spec.count = 1;
    spec.spread_mask = 0;
    spec.ttl_min = 100;
    spec.ttl_max = 100;

    // 1. DropNew retains earliest 4 particles and drops subsequent bursts.
    let mut drop_pool = ParticlePool::new(4, OverflowPolicy::DropNew).unwrap();
    for kind in 0_u8..7 {
        spec.kind = kind;
        let rep = drop_pool.emit_burst(&spec, u64::from(kind)).unwrap();
        if kind < 4 {
            assert_eq!(rep.spawned, 1);
            assert_eq!(rep.dropped, 0);
        } else {
            assert_eq!(rep.spawned, 0);
            assert_eq!(rep.dropped, 1);
        }
    }
    assert!(drop_pool.is_full());
    assert_eq!(drop_pool.total_emitted(), 4);
    assert_eq!(drop_pool.total_dropped(), 3);
    let mut snap = [ParticleSnapshot::default(); 4];
    assert_eq!(drop_pool.snapshot_particles(&mut snap), 4);
    let kinds_drop: Vec<u8> = snap.iter().map(|s| s.kind).collect();
    assert_eq!(kinds_drop, vec![0, 1, 2, 3]);

    // 2. OverwriteOldest evicts oldest particles in exact FIFO order.
    let mut over_pool = ParticlePool::new(4, OverflowPolicy::OverwriteOldest).unwrap();
    for kind in 0_u8..7 {
        spec.kind = kind;
        let rep = over_pool.emit_burst(&spec, u64::from(kind)).unwrap();
        assert_eq!(rep.spawned, 1);
        assert_eq!(rep.overwritten, u16::from(kind >= 4));
    }
    assert!(over_pool.is_full());
    assert_eq!(over_pool.total_emitted(), 7);
    assert_eq!(over_pool.total_overwritten(), 3);
    assert_eq!(over_pool.snapshot_particles(&mut snap), 4);
    let kinds_over: Vec<u8> = snap.iter().map(|s| s.kind).collect();
    assert_eq!(kinds_over, vec![3, 4, 5, 6]);
}

#[test]
fn snapshot_truncation_clear_and_state_digest_parity() {
    let mut pool = ParticlePool::new(16, OverflowPolicy::OverwriteOldest).unwrap();
    let empty_digest = pool.state_digest();

    let spec = base_spec();
    pool.emit_burst(&spec, 55).unwrap();
    let populated_digest = pool.state_digest();
    assert_ne!(populated_digest, empty_digest);

    // Partial output slice receives exactly out.len() oldest particles.
    let mut small = [ParticleSnapshot::default(); 3];
    assert_eq!(pool.snapshot_particles(&mut small), 3);

    let mut full = [ParticleSnapshot::default(); 16];
    assert_eq!(pool.snapshot_particles(&mut full), 8);
    assert_eq!(small[..], full[..3]);

    // Clearing restores exact empty state digest and permits full reuse.
    pool.clear();
    assert_eq!(pool.live_count(), 0);
    assert_eq!(pool.state_digest(), empty_digest);

    pool.emit_burst(&spec, 55).unwrap();
    assert_eq!(pool.state_digest(), populated_digest);
}
