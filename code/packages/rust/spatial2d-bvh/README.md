# `spatial2d-bvh` (`ITEM-47`)

Pure Tier 0 (`"capabilities": []`), `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, 100% pure-integer (zero `f32`/`f64`/`libm`) deterministic 2D broadphase BVH spatial index, integer slab raycaster, and canonical `GSP1` binary snapshot codec.

## Features

- **Bounded Fixed-Capacity BVH**: `MAX_BODIES = 256`, `MAX_QUERY_HITS = 64`, `MAX_OVERLAP_PAIRS = 512`, `MAX_BVH_NODES = 511` stored inline with **0 B** hot-path heap allocation.
- **Pure-Integer Queries & Raycasting**: `query_aabb`, `query_point`, `pair_overlaps` (canonical `(min_id, max_id)` order), `raycast_aabb_slab`, `raycast_bodies`, and `raycast_closest` using `i64`/`i128` cross-products (`CWE-190`/`CWE-369` safe across `i32::MIN..=i32::MAX`).
- **Canonical `GSP1` Snapshot Codec & Digest**: `encode_snapshot` / `decode_snapshot` with trailing FIPS 180-4 SHA-256 checksum and atomic destination preservation on decode error, plus `spatial_digest()`.

## Usage

```rust
use spatial2d_bvh::{Aabb2I, BodyEntry, Ray2I, SpatialIndex2D, MAX_QUERY_HITS};

let mut idx = SpatialIndex2D::new();
idx.insert_or_update(BodyEntry::new(1, 1, 1, Aabb2I::new(0, 0, 20, 20).unwrap()).unwrap()).unwrap();
let mut hits = [0u32; MAX_QUERY_HITS];
let n = idx.query_point(10, 10, 1, &mut hits).unwrap();
assert_eq!(&hits[..n], &[1]);

let hit = idx.raycast_closest(Ray2I::new(-5, 10, 1, 0).unwrap(), 1).unwrap().unwrap();
assert_eq!(hit.body_id, 1);
```
