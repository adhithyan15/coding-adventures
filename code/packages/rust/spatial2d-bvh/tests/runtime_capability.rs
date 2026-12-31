//! Runtime capability conformance gate (`VER08b`) for `spatial2d-bvh`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Pre-allocates compact `SpatialIndex2D` and scratch buffers (`< 1 MiB`)
//! during Phase A setup prior to arming `Rings::ALL` seccomp + Landlock sandboxing.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use spatial2d_bvh::{
    validate_aabb_axis, validate_body_count, validate_pair_limit, validate_query_limit,
    validate_ray_dir, Aabb2I, BodyEntry, Ray2I, SpatialError, SpatialIndex2D, MAX_BODIES,
    MAX_OVERLAP_PAIRS, MAX_QUERY_HITS, MAX_SNAPSHOT_BYTES,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    std::panic::set_hook(Box::new(|_| {}));

    let mut idx = SpatialIndex2D::new();
    idx.insert_or_update(
        BodyEntry::new(1, 0b01, 0b11, Aabb2I::new(0, 0, 20, 20).expect("aabb")).expect("body"),
    )
    .expect("insert");
    idx.insert_or_update(
        BodyEntry::new(2, 0b10, 0b11, Aabb2I::new(10, 10, 30, 30).expect("aabb")).expect("body"),
    )
    .expect("insert");

    let mut qhits = [0u32; MAX_QUERY_HITS];
    let mut pairs = [(0u32, 0u32); MAX_OVERLAP_PAIRS];
    let mut snap = [0u8; MAX_SNAPSHOT_BYTES];

    Box::new(move || {
        let mut checks = Vec::with_capacity(3);

        let validators_ok = validate_body_count(0).is_ok()
            && validate_body_count(MAX_BODIES).is_ok()
            && validate_body_count(MAX_BODIES + 1) == Err(SpatialError::CapacityExceeded)
            && validate_query_limit(MAX_QUERY_HITS).is_ok()
            && validate_pair_limit(MAX_OVERLAP_PAIRS).is_ok()
            && validate_aabb_axis(0, 10).is_ok()
            && validate_ray_dir(1, 0).is_ok();
        checks.push(check("warrant contract validators", validators_ok));

        let pipeline_ok = match (
            idx.query_point(15, 15, 0b11, &mut qhits),
            idx.pair_overlaps(&mut pairs),
            idx.raycast_closest(Ray2I::new(-5, 5, 1, 0).expect("ray"), 0b11),
            idx.encode_snapshot(&mut snap),
        ) {
            (Ok(2), Ok(1), Ok(Some(hit)), Ok(n)) => {
                hit.body_id == 1
                    && pairs[0] == (1, 2)
                    && SpatialIndex2D::from_snapshot(&snap[..n])
                        .map(|r| r.spatial_digest() == idx.spatial_digest())
                        .unwrap_or(false)
            }
            _ => false,
        };
        checks.push(check("bvh query + raycast + gsp1 pipeline", pipeline_ok));

        let hostile_ok = Aabb2I::new(10, 0, 5, 0) == Err(SpatialError::InvalidAabb)
            && Ray2I::new(0, 0, 0, 0) == Err(SpatialError::ZeroRayDirection);
        checks.push(check("hostile inputs rejected inside jail", hostile_ok));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/spatial2d-bvh",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
