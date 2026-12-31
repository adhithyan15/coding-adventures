# Changelog

All notable changes to `spatial2d-bvh` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-31

### Added
- Initial implementation of `ITEM-47` (`spatial2d-bvh`): pure Tier 0 (`"capabilities": []`), 100% pure-integer deterministic 2D broadphase BVH spatial index, integer slab raycaster, and `GSP1` binary snapshot codec.
- Fixed-capacity `SpatialIndex2D` (`MAX_BODIES = 256`, `MAX_QUERY_HITS = 64`, `MAX_OVERLAP_PAIRS = 512`), `BodyEntry`, `Aabb2I`, `Ray2I`, `RayHit`, and `raycast_aabb_slab` with `i64`/`i128` cross-products (`CWE-190`/`CWE-369` safe across `i32::MIN..=i32::MAX`) and 0 B hot-path heap allocation.
- Canonical `GSP1` little-endian binary snapshot codec (`encode_snapshot` / `decode_snapshot` / `from_snapshot`) with trailing FIPS 180-4 SHA-256 checksum, atomic destination preservation on decode error, and `spatial_digest()`.
- Verification suites (`tests/conformance.rs`, `tests/hostile_inputs.rs`, `tests/microbenchmarks.rs`, `tests/runtime_capability.rs`) and formal assurance artifacts (`code/specs/spatial2d-bvh.warrant`, `required_capabilities.json`, `src/capabilities.rs`, `effect_certificate.json`, `assurance-profile.json`, `assurance_report.json`).
