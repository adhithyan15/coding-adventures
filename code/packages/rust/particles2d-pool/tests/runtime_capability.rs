//! Runtime capability conformance gate (`VER08b`) for `particles2d-pool`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Pre-allocates a compact 64-particle `ParticlePool` and snapshot buffer (`< 8 KiB`,
//! strictly `< 1 MiB`) during Phase A setup prior to arming `Rings::ALL` seccomp +
//! Landlock sandboxing so glibc never issues `mremap` or dynamic allocations during
//! the sandboxed Phase B exercise.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use particles2d_pool::{
    lerp_rgba32, validate_burst_count, validate_capacity, validate_drag_shift,
    validate_speed_range, validate_ttl_range, EmitterSpec, OverflowPolicy, ParticleError,
    ParticlePool, ParticleSnapshot, MAX_BURST, MAX_DRAG_SHIFT, MAX_PARTICLES, Q8_ONE,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    // Pre-allocate compact 64-slot pool and snapshot slice (< 8 KiB) during Phase A.
    let mut pool = ParticlePool::new(64, OverflowPolicy::OverwriteOldest).expect("pool");
    let mut snapshots = vec![ParticleSnapshot::default(); 64];

    let spec = EmitterSpec {
        origin_x_q8: 16 * Q8_ONE,
        origin_y_q8: 32 * Q8_ONE,
        count: 16,
        speed_min_q8: Q8_ONE,
        speed_max_q8: 2 * Q8_ONE,
        gravity_y_q8: 16,
        drag_shift: 2,
        ttl_min: 3,
        ttl_max: 6,
        size_px: 2,
        color_start_rgba: 0xFF80_00FF,
        color_end_rgba: 0x0000_0000,
        kind: 1,
        spread_mask: 0xFF,
    };

    Box::new(move || {
        let mut checks = Vec::with_capacity(4);

        let validators_ok = validate_capacity(1).is_ok()
            && validate_capacity(MAX_PARTICLES).is_ok()
            && validate_capacity(0) == Err(ParticleError::InvalidCapacity)
            && validate_capacity(MAX_PARTICLES + 1) == Err(ParticleError::InvalidCapacity)
            && validate_burst_count(MAX_BURST).is_ok()
            && validate_burst_count(MAX_BURST + 1) == Err(ParticleError::InvalidBurstCount)
            && validate_ttl_range(1, 10).is_ok()
            && validate_ttl_range(0, 10) == Err(ParticleError::InvalidTtlRange)
            && validate_speed_range(-256, 256).is_ok()
            && validate_speed_range(257, 256) == Err(ParticleError::InvalidSpeedRange)
            && validate_drag_shift(MAX_DRAG_SHIFT).is_ok()
            && validate_drag_shift(MAX_DRAG_SHIFT + 1) == Err(ParticleError::InvalidDragShift);
        checks.push(check("warrant contract validators", validators_ok));

        pool.clear();
        let emit_ok = pool.emit_burst(&spec, 42).is_ok() && pool.live_count() == 16;
        let step_ok = pool.step(spec.gravity_y_q8, spec.drag_shift).is_ok();
        let snap_count = pool.snapshot_particles(&mut snapshots);
        let lerp_ok = lerp_rgba32(0xFF00_00FF, 0x0000_FF00, 1, 2) == 0x7F00_7F7F;
        checks.push(check(
            "emit_burst + step + snapshot + lerp zero-alloc",
            emit_ok && step_ok && snap_count == 16 && lerp_ok,
        ));

        let digest_ok = pool.state_digest() != [0_u8; 32];
        checks.push(check("sha256 state digest zero-alloc", digest_ok));

        let mut bad_spec = spec;
        bad_spec.count = MAX_BURST + 1;
        let hostile_ok = pool.emit_burst(&bad_spec, 1) == Err(ParticleError::InvalidBurstCount)
            && pool.step(0, MAX_DRAG_SHIFT + 1) == Err(ParticleError::InvalidDragShift);
        checks.push(check("hostile input bounds enforced", hostile_ok));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/particles2d-pool",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
