//! Conformance and determinism suite for `spatial2d-bvh` (`ITEM-47`).

#![forbid(unsafe_code)]

use spatial2d_bvh::{
    raycast_aabb_slab, validate_aabb_axis, validate_body_count, validate_pair_limit,
    validate_query_limit, validate_ray_dir, Aabb2I, BodyEntry, PureCapabilities, Ray2I, RayHit,
    SpatialError, SpatialIndex2D, MAX_BODIES, MAX_OVERLAP_PAIRS, MAX_QUERY_HITS,
    MAX_SNAPSHOT_BYTES, MIN_SNAPSHOT_BYTES,
};

#[test]
fn warrant_validators_match_exact_boundaries() {
    assert_eq!(validate_body_count(0), Ok(true));
    assert_eq!(validate_body_count(MAX_BODIES), Ok(true));
    assert_eq!(
        validate_body_count(MAX_BODIES + 1),
        Err(SpatialError::CapacityExceeded)
    );

    assert_eq!(validate_query_limit(1), Ok(true));
    assert_eq!(validate_query_limit(MAX_QUERY_HITS), Ok(true));
    assert_eq!(
        validate_query_limit(0),
        Err(SpatialError::InvalidQueryLimit)
    );
    assert_eq!(
        validate_query_limit(MAX_QUERY_HITS + 1),
        Err(SpatialError::InvalidQueryLimit)
    );

    assert_eq!(validate_pair_limit(1), Ok(true));
    assert_eq!(validate_pair_limit(MAX_OVERLAP_PAIRS), Ok(true));
    assert_eq!(validate_pair_limit(0), Err(SpatialError::InvalidPairLimit));
    assert_eq!(
        validate_pair_limit(MAX_OVERLAP_PAIRS + 1),
        Err(SpatialError::InvalidPairLimit)
    );

    assert_eq!(validate_aabb_axis(0, 0), Ok(true));
    assert_eq!(validate_aabb_axis(i32::MIN, i32::MAX), Ok(true));
    assert_eq!(validate_aabb_axis(10, 9), Err(SpatialError::InvalidAabb));

    assert_eq!(validate_ray_dir(1, 0), Ok(true));
    assert_eq!(validate_ray_dir(0, -1), Ok(true));
    assert_eq!(validate_ray_dir(0, 0), Err(SpatialError::ZeroRayDirection));

    let _cap = PureCapabilities;
}

#[test]
fn insert_update_remove_and_order_invariance() {
    let entries = [
        BodyEntry::new(30, 0b01, 0b11, Aabb2I::new(100, 100, 120, 120).unwrap()).unwrap(),
        BodyEntry::new(10, 0b10, 0b11, Aabb2I::new(0, 0, 20, 20).unwrap()).unwrap(),
        BodyEntry::new(20, 0b11, 0b11, Aabb2I::new(15, 15, 35, 35).unwrap()).unwrap(),
    ];

    let mut idx_fwd = SpatialIndex2D::new();
    for e in entries {
        assert_eq!(idx_fwd.insert_or_update(e), Ok(true));
    }

    let mut idx_rev = SpatialIndex2D::new();
    for e in entries.into_iter().rev() {
        assert_eq!(idx_rev.insert_or_update(e), Ok(true));
    }

    assert_eq!(idx_fwd.spatial_digest(), idx_rev.spatial_digest());
    assert_eq!(idx_fwd.len(), 3);
    assert_eq!(idx_fwd.bodies()[0].id, 10);
    assert_eq!(idx_fwd.bodies()[1].id, 20);
    assert_eq!(idx_fwd.bodies()[2].id, 30);

    // Update existing body 20
    let updated = BodyEntry::new(20, 0b11, 0b11, Aabb2I::new(50, 50, 70, 70).unwrap()).unwrap();
    assert_eq!(idx_fwd.insert_or_update(updated), Ok(false));
    assert_eq!(idx_fwd.len(), 3);
    assert_eq!(idx_fwd.get(20), Some(updated));
    assert_ne!(idx_fwd.spatial_digest(), idx_rev.spatial_digest());

    // Remove body 20
    assert_eq!(idx_fwd.remove(20), Ok(updated));
    assert_eq!(idx_fwd.len(), 2);
    assert_eq!(idx_fwd.remove(20), Err(SpatialError::BodyNotFound));
}

#[test]
fn query_aabb_point_and_mask_filtering() {
    let mut idx = SpatialIndex2D::new();
    idx.insert_or_update(
        BodyEntry::new(1, 0b001, 0b111, Aabb2I::new(0, 0, 10, 10).unwrap()).unwrap(),
    )
    .unwrap();
    idx.insert_or_update(
        BodyEntry::new(2, 0b010, 0b111, Aabb2I::new(5, 5, 15, 15).unwrap()).unwrap(),
    )
    .unwrap();
    idx.insert_or_update(
        BodyEntry::new(3, 0b100, 0b111, Aabb2I::new(100, 100, 110, 110).unwrap()).unwrap(),
    )
    .unwrap();

    let mut hits = [0u32; MAX_QUERY_HITS];
    let n = idx
        .query_aabb(Aabb2I::new(8, 8, 12, 12).unwrap(), 0b011, &mut hits)
        .unwrap();
    assert_eq!(&hits[..n], &[1, 2]);

    let n_mask = idx
        .query_aabb(Aabb2I::new(8, 8, 12, 12).unwrap(), 0b010, &mut hits)
        .unwrap();
    assert_eq!(&hits[..n_mask], &[2]);

    let n_pt = idx.query_point(5, 5, 0b111, &mut hits).unwrap();
    assert_eq!(&hits[..n_pt], &[1, 2]);

    let n_none = idx.query_point(50, 50, 0b111, &mut hits).unwrap();
    assert_eq!(n_none, 0);
}

#[test]
fn pair_overlaps_returns_canonical_min_max_pairs() {
    let mut idx = SpatialIndex2D::new();
    idx.insert_or_update(
        BodyEntry::new(50, 0b01, 0b10, Aabb2I::new(0, 0, 20, 20).unwrap()).unwrap(),
    )
    .unwrap();
    idx.insert_or_update(
        BodyEntry::new(10, 0b10, 0b01, Aabb2I::new(10, 10, 30, 30).unwrap()).unwrap(),
    )
    .unwrap();
    idx.insert_or_update(
        BodyEntry::new(30, 0b01, 0b01, Aabb2I::new(15, 15, 25, 25).unwrap()).unwrap(),
    )
    .unwrap();
    // Incompatible mask with 10/30/50
    idx.insert_or_update(
        BodyEntry::new(40, 0b1000, 0b1000, Aabb2I::new(15, 15, 25, 25).unwrap()).unwrap(),
    )
    .unwrap();

    let mut pairs = [(0u32, 0u32); MAX_OVERLAP_PAIRS];
    let n = idx.pair_overlaps(&mut pairs).unwrap();
    assert_eq!(&pairs[..n], &[(10, 30), (10, 50), (30, 50)]);
}

#[test]
fn raycast_aabb_slab_and_raycast_bodies_are_exact() {
    let box_a = Aabb2I::new(10, 0, 20, 10).unwrap();
    let ray = Ray2I::new(0, 5, 2, 0).unwrap();
    let hit = raycast_aabb_slab(ray, box_a).unwrap().unwrap();
    assert_eq!(
        hit,
        RayHit {
            body_id: 0,
            t_num: 10,
            t_den: 2,
            normal_x: -1,
            normal_y: 0,
        }
    );

    // Parallel ray outside Y slab -> None
    let miss_ray = Ray2I::new(0, 11, 1, 0).unwrap();
    assert_eq!(raycast_aabb_slab(miss_ray, box_a), Ok(None));

    // Ray starting inside AABB -> t = 0
    let inside_ray = Ray2I::new(15, 5, 0, -1).unwrap();
    let inside_hit = raycast_aabb_slab(inside_ray, box_a).unwrap().unwrap();
    assert_eq!(inside_hit.t_num, 0);
    assert_eq!(inside_hit.t_den, 1);

    let mut idx = SpatialIndex2D::new();
    idx.insert_or_update(BodyEntry::new(2, 1, 1, Aabb2I::new(30, 0, 40, 10).unwrap()).unwrap())
        .unwrap();
    idx.insert_or_update(BodyEntry::new(1, 1, 1, Aabb2I::new(10, 0, 20, 10).unwrap()).unwrap())
        .unwrap();

    let mut hits = [RayHit {
        body_id: 0,
        t_num: 0,
        t_den: 1,
        normal_x: 0,
        normal_y: 0,
    }; MAX_QUERY_HITS];
    let n = idx.raycast_bodies(ray, 1, &mut hits).unwrap();
    assert_eq!(n, 2);
    assert_eq!(hits[0].body_id, 1);
    assert_eq!(hits[1].body_id, 2);

    let closest = idx.raycast_closest(ray, 1).unwrap().unwrap();
    assert_eq!(closest.body_id, 1);
}

#[test]
fn gsp1_snapshot_roundtrip_and_digest() {
    let mut idx = SpatialIndex2D::new();
    let mut buf = [0u8; MAX_SNAPSHOT_BYTES];

    // Empty roundtrip
    let empty_len = idx.encode_snapshot(&mut buf).unwrap();
    assert_eq!(empty_len, MIN_SNAPSHOT_BYTES);
    let decoded_empty = SpatialIndex2D::from_snapshot(&buf[..empty_len]).unwrap();
    assert_eq!(decoded_empty.spatial_digest(), idx.spatial_digest());

    for i in 0..25u32 {
        let aabb = Aabb2I::new(i as i32 * 10, -5, i as i32 * 10 + 8, 15).unwrap();
        idx.insert_or_update(BodyEntry::new(100 - i, 0xFF, 0xFF, aabb).unwrap())
            .unwrap();
    }

    let n = idx.encode_snapshot(&mut buf).unwrap();
    let mut restored = SpatialIndex2D::new();
    restored.decode_snapshot(&buf[..n]).unwrap();
    assert_eq!(restored.len(), idx.len());
    assert_eq!(restored.spatial_digest(), idx.spatial_digest());
    assert_eq!(restored.bodies(), idx.bodies());
    assert_eq!(restored, idx);
}

#[test]
fn stale_slot_equality_after_clear_remove_and_shrinking_decode() {
    let e1 = BodyEntry::new(1, 1, 1, Aabb2I::new(0, 0, 10, 10).unwrap()).unwrap();
    let e2 = BodyEntry::new(2, 1, 1, Aabb2I::new(20, 20, 30, 30).unwrap()).unwrap();

    // 1. clear() vs fresh SpatialIndex2D::new()
    let mut cleared = SpatialIndex2D::new();
    cleared.insert_or_update(e1).unwrap();
    cleared.clear();
    assert_eq!(cleared, SpatialIndex2D::new());

    // 2. insert(e1, e2) -> remove(e2) vs fresh with only e1
    let mut removed = SpatialIndex2D::new();
    removed.insert_or_update(e1).unwrap();
    removed.insert_or_update(e2).unwrap();
    removed.remove(e2.id).unwrap();

    let mut only_e1 = SpatialIndex2D::new();
    only_e1.insert_or_update(e1).unwrap();
    assert_eq!(removed, only_e1);

    // 3. shrinking decode_snapshot() into a larger index vs from_snapshot()
    let mut one_snap = [0u8; MAX_SNAPSHOT_BYTES];
    let one_len = only_e1.encode_snapshot(&mut one_snap).unwrap();

    let mut two_idx = SpatialIndex2D::new();
    two_idx.insert_or_update(e1).unwrap();
    two_idx.insert_or_update(e2).unwrap();
    two_idx.decode_snapshot(&one_snap[..one_len]).unwrap();
    assert_eq!(
        two_idx,
        SpatialIndex2D::from_snapshot(&one_snap[..one_len]).unwrap()
    );
}
