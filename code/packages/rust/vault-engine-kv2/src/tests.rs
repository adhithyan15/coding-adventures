use super::*;

/// Test helper: build a `MintContext` for a KV-v2 write at
/// `path` with `body` and optional CAS expectation.
fn kv_ctx(path: &str, body: &[u8], cas: Option<u64>, ttl: u64) -> MintContext {
    MintContext {
        principal: "test-principal".into(),
        now_ms: 1_000_000,
        requested_ttl_ms: ttl,
        path: Some(path.into()),
        input: Some(Zeroizing::new(body.to_vec())),
        cas_token: cas,
    }
}

fn fresh() -> KvV2Engine {
    KvV2Engine::new(KvV2Config::default()).unwrap()
}

#[test]
fn mount_path_round_trips() {
    let e = fresh();
    assert_eq!(e.mount_path(), "kv/");
}

#[test]
fn empty_mount_path_returns_invalid_parameter() {
    let mut cfg = KvV2Config::default();
    cfg.mount_path = String::new();
    let r = KvV2Engine::new(cfg);
    assert!(matches!(r, Err(EngineError::InvalidParameter(_))));
}

#[test]
fn mint_returns_minted_secret() {
    let e = fresh();
    let m = e
        .mint(&Role::new("r"), &kv_ctx("p1", b"first", None, 60_000))
        .unwrap();
    assert_eq!(m.body.as_slice(), b"first");
    match m.secret_ref {
        SecretRef::KvV2 { path, version } => {
            assert_eq!(path, "p1");
            assert_eq!(version, 1);
        }
        other => panic!("wrong variant: {:?}", other),
    }
    assert_eq!(m.granted_ttl_ms, 60_000);
}

#[test]
fn second_write_increments_version() {
    let e = fresh();
    let m1 = e
        .mint(&Role::new("r"), &kv_ctx("p", b"v1", None, 60_000))
        .unwrap();
    let m2 = e
        .mint(&Role::new("r"), &kv_ctx("p", b"v2", None, 60_000))
        .unwrap();
    let v2_n = match m2.secret_ref {
        SecretRef::KvV2 { version, .. } => version,
        _ => panic!("wrong variant"),
    };
    let v1_n = match m1.secret_ref {
        SecretRef::KvV2 { version, .. } => version,
        _ => panic!("wrong variant"),
    };
    assert_eq!(v1_n, 1);
    assert_eq!(v2_n, 2);
}

#[test]
fn read_latest_returns_most_recent_live_version() {
    let e = fresh();
    e.mint(&Role::new("r"), &kv_ctx("p", b"v1", None, 60_000))
        .unwrap();
    e.mint(&Role::new("r"), &kv_ctx("p", b"v2", None, 60_000))
        .unwrap();
    let bytes = e.read_latest("p").unwrap();
    assert_eq!(bytes.as_slice(), b"v2");
}

#[test]
fn read_version_specific() {
    let e = fresh();
    e.mint(&Role::new("r"), &kv_ctx("p", b"v1", None, 60_000))
        .unwrap();
    e.mint(&Role::new("r"), &kv_ctx("p", b"v2", None, 60_000))
        .unwrap();
    let b1 = e.read_version("p", 1).unwrap();
    assert_eq!(b1.as_slice(), b"v1");
    let b2 = e.read_version("p", 2).unwrap();
    assert_eq!(b2.as_slice(), b"v2");
}

#[test]
fn read_unknown_path_is_unknown_secret() {
    let e = fresh();
    assert!(matches!(
        e.read_latest("missing"),
        Err(EngineError::UnknownSecret)
    ));
    assert!(matches!(
        e.read_version("missing", 1),
        Err(EngineError::UnknownSecret)
    ));
}

#[test]
fn cas_create_only_rejects_overwrite() {
    let e = fresh();
    e.mint(&Role::new("r"), &kv_ctx("p", b"v1", Some(0), 60_000))
        .unwrap();
    // Second create-only write should conflict.
    assert!(matches!(
        e.mint(&Role::new("r"), &kv_ctx("p", b"v2", Some(0), 60_000)),
        Err(EngineError::Conflict)
    ));
}

#[test]
fn cas_update_from_wrong_version_rejected() {
    let e = fresh();
    e.mint(&Role::new("r"), &kv_ctx("p", b"v1", None, 60_000))
        .unwrap();
    // Latest is 1; ask to update from 7 → conflict.
    assert!(matches!(
        e.mint(&Role::new("r"), &kv_ctx("p", b"v2", Some(7), 60_000)),
        Err(EngineError::Conflict)
    ));
}

#[test]
fn cas_update_from_correct_version_accepted() {
    let e = fresh();
    e.mint(&Role::new("r"), &kv_ctx("p", b"v1", None, 60_000))
        .unwrap();
    let m = e
        .mint(&Role::new("r"), &kv_ctx("p", b"v2", Some(1), 60_000))
        .unwrap();
    let v = match m.secret_ref {
        SecretRef::KvV2 { version, .. } => version,
        _ => panic!("wrong variant"),
    };
    assert_eq!(v, 2);
}

#[test]
fn cas_token_overflow_u32_rejected() {
    let e = fresh();
    let mut ctx = kv_ctx("p", b"v", None, 60_000);
    ctx.cas_token = Some(u64::MAX);
    assert!(matches!(
        e.mint(&Role::new("r"), &ctx),
        Err(EngineError::InvalidParameter(_))
    ));
}

#[test]
fn mint_without_path_errors() {
    let e = fresh();
    let mut ctx = kv_ctx("p", b"v", None, 60_000);
    ctx.path = None;
    assert!(matches!(
        e.mint(&Role::new("r"), &ctx),
        Err(EngineError::InvalidParameter(_))
    ));
}

#[test]
fn mint_without_input_errors() {
    let e = fresh();
    let mut ctx = kv_ctx("p", b"v", None, 60_000);
    ctx.input = None;
    assert!(matches!(
        e.mint(&Role::new("r"), &ctx),
        Err(EngineError::InvalidParameter(_))
    ));
}

#[test]
fn mint_with_empty_path_errors() {
    let e = fresh();
    let ctx = kv_ctx("", b"v", None, 60_000);
    assert!(matches!(
        e.mint(&Role::new("r"), &ctx),
        Err(EngineError::InvalidParameter(_))
    ));
}

#[test]
fn mint_with_empty_input_errors() {
    let e = fresh();
    let ctx = kv_ctx("p", b"", None, 60_000);
    assert!(matches!(
        e.mint(&Role::new("r"), &ctx),
        Err(EngineError::InvalidParameter(_))
    ));
}

#[test]
fn revoke_makes_version_unreadable() {
    let e = fresh();
    let m = e
        .mint(&Role::new("r"), &kv_ctx("p", b"v1", None, 60_000))
        .unwrap();
    e.revoke(&m.secret_ref).unwrap();
    assert!(matches!(
        e.read_version("p", 1),
        Err(EngineError::UnknownSecret)
    ));
    // Latest also gone since the only version is destroyed.
    assert!(matches!(
        e.read_latest("p"),
        Err(EngineError::UnknownSecret)
    ));
}

#[test]
fn revoke_idempotent() {
    let e = fresh();
    let m = e
        .mint(&Role::new("r"), &kv_ctx("p", b"v1", None, 60_000))
        .unwrap();
    e.revoke(&m.secret_ref).unwrap();
    e.revoke(&m.secret_ref).unwrap();
}

#[test]
fn revoke_unknown_ref_returns_unknown_secret() {
    let e = fresh();
    let bogus = SecretRef::KvV2 {
        path: "no-such".into(),
        version: 1,
    };
    assert!(matches!(e.revoke(&bogus), Err(EngineError::UnknownSecret)));
}

#[test]
fn revoke_wrong_variant_returns_unknown_secret() {
    let e = fresh();
    let r = SecretRef::DbUsername("u".into());
    assert!(matches!(e.revoke(&r), Err(EngineError::UnknownSecret)));
}

#[test]
fn revoke_then_latest_falls_back_to_prior_live() {
    let e = fresh();
    e.mint(&Role::new("r"), &kv_ctx("p", b"v1", None, 60_000))
        .unwrap();
    let m2 = e
        .mint(&Role::new("r"), &kv_ctx("p", b"v2", None, 60_000))
        .unwrap();
    e.revoke(&m2.secret_ref).unwrap();
    let bytes = e.read_latest("p").unwrap();
    assert_eq!(bytes.as_slice(), b"v1");
}

#[test]
fn ttl_clamped_to_engine_max() {
    let mut cfg = KvV2Config::default();
    cfg.max_ttl_ms = 1_000;
    let e = KvV2Engine::new(cfg).unwrap();
    let m = e
        .mint(&Role::new("r"), &kv_ctx("p", b"v", None, 60_000))
        .unwrap();
    assert_eq!(m.granted_ttl_ms, 1_000);
}

#[test]
fn ttl_clamped_to_role_max() {
    let e = fresh();
    let role = Role {
        name: "r".into(),
        default_ttl_ms: None,
        max_ttl_ms: Some(500),
    };
    let m = e.mint(&role, &kv_ctx("p", b"v", None, 60_000)).unwrap();
    assert_eq!(m.granted_ttl_ms, 500);
}

#[test]
fn zero_request_uses_default_ttl() {
    let e = fresh();
    let m = e
        .mint(&Role::new("r"), &kv_ctx("p", b"v", None, 0))
        .unwrap();
    assert_eq!(m.granted_ttl_ms, 60 * 60 * 1_000);
}

#[test]
fn rotate_root_succeeds_repeatedly() {
    let e = fresh();
    for _ in 0..5 {
        e.rotate_root().unwrap();
    }
}

#[test]
fn max_versions_caps_live_history_and_keeps_tombstones() {
    let mut cfg = KvV2Config::default();
    cfg.max_versions = 3;
    let e = KvV2Engine::new(cfg).unwrap();
    // Write 5 live versions; only the last 3 live should
    // remain readable. Older live versions are evicted.
    for i in 0..5u8 {
        e.mint(
            &Role::new("r"),
            &kv_ctx("p", format!("v{}", i).as_bytes(), None, 60_000),
        )
        .unwrap();
    }
    // v0 (version 1) and v1 (version 2) — evicted (too old).
    assert!(matches!(
        e.read_version("p", 1),
        Err(EngineError::UnknownSecret)
    ));
    assert!(matches!(
        e.read_version("p", 2),
        Err(EngineError::UnknownSecret)
    ));
    // v2..v4 (versions 3,4,5) still readable.
    assert_eq!(e.read_version("p", 3).unwrap().as_slice(), b"v2");
    assert_eq!(e.read_version("p", 5).unwrap().as_slice(), b"v4");
    // Now soft-delete v3; live count drops to 2 (v4, v5).
    // Tombstones don't count against the cap, so the next
    // live write goes through without evicting anyone.
    let r3 = SecretRef::KvV2 {
        path: "p".into(),
        version: 3,
    };
    e.revoke(&r3).unwrap();
    e.mint(&Role::new("r"), &kv_ctx("p", b"v5b", None, 60_000))
        .unwrap();
    // v4 and v5 still live.
    assert_eq!(e.read_version("p", 4).unwrap().as_slice(), b"v3");
    assert_eq!(e.read_version("p", 5).unwrap().as_slice(), b"v4");
    // v3 is destroyed → unknown secret on read.
    assert!(matches!(
        e.read_version("p", 3),
        Err(EngineError::UnknownSecret)
    ));
}

#[test]
fn summary_reports_redacted_mount_inventory() {
    let e = fresh();
    assert_eq!(
        e.summary(),
        KvV2EngineSummary {
            mount_path: "kv/".into(),
            max_versions: 16,
            max_ttl_ms: 24 * 60 * 60 * 1_000,
            default_ttl_ms: 60 * 60 * 1_000,
            root_generation: 0,
            path_count: 0,
            live_versions: 0,
            destroyed_versions: 0,
            retained_versions: 0,
        }
    );

    let first = e
        .mint(
            &Role::new("r"),
            &kv_ctx("alpha", b"secret-alpha", None, 60_000),
        )
        .unwrap();
    e.mint(
        &Role::new("r"),
        &kv_ctx("alpha", b"secret-alpha-2", None, 60_000),
    )
    .unwrap();
    e.mint(
        &Role::new("r"),
        &kv_ctx("beta", b"secret-beta", None, 60_000),
    )
    .unwrap();
    e.revoke(&first.secret_ref).unwrap();
    e.rotate_root().unwrap();

    assert_eq!(
        e.summary(),
        KvV2EngineSummary {
            mount_path: "kv/".into(),
            max_versions: 16,
            max_ttl_ms: 24 * 60 * 60 * 1_000,
            default_ttl_ms: 60 * 60 * 1_000,
            root_generation: 1,
            path_count: 2,
            live_versions: 2,
            destroyed_versions: 1,
            retained_versions: 3,
        }
    );
}

#[test]
fn path_summaries_report_counts_without_secret_bytes() {
    let e = fresh();
    let first = e
        .mint(
            &Role::new("r"),
            &kv_ctx("alpha", b"top-secret-alpha", None, 60_000),
        )
        .unwrap();
    e.mint(
        &Role::new("r"),
        &kv_ctx("alpha", b"top-secret-alpha-2", None, 60_000),
    )
    .unwrap();
    e.mint(
        &Role::new("r"),
        &kv_ctx("beta", b"top-secret-beta", None, 60_000),
    )
    .unwrap();
    e.revoke(&first.secret_ref).unwrap();

    assert_eq!(
        e.path_summary("alpha"),
        Some(KvV2PathSummary {
            path: "alpha".into(),
            high_water_version: 2,
            latest_live_version: Some(2),
            live_versions: 1,
            destroyed_versions: 1,
            retained_versions: 2,
        })
    );
    assert_eq!(e.path_summary("missing"), None);

    let summaries = e.list_path_summaries();
    assert_eq!(summaries.len(), 2);
    assert_eq!(summaries[0].path, "alpha");
    assert_eq!(summaries[1].path, "beta");

    let debug = format!("{summaries:?}");
    assert!(!debug.contains("top-secret"));
}

#[test]
fn engine_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<KvV2Engine>();
    assert_send_sync::<Box<dyn SecretEngine>>();
}

#[test]
fn into_lease_payload_after_mint() {
    let e = fresh();
    let m = e
        .mint(&Role::new("r"), &kv_ctx("p", b"deadbeef", None, 60_000))
        .unwrap();
    let lp = m.into_lease_payload();
    assert_eq!(lp.as_bytes(), b"deadbeef");
}

#[test]
fn concurrent_mints_do_not_cross_streams() {
    // Two threads minting to different paths concurrently
    // must end up with their own bytes at their own paths.
    // Before the fix this was a confused-deputy race via the
    // single staged-write slot; now each mint() carries its
    // own input on the MintContext so cross-talk is
    // structurally impossible.
    use std::sync::Arc;
    use std::thread;
    let e = Arc::new(fresh());
    let mut handles = Vec::new();
    for i in 0..16 {
        let e = e.clone();
        handles.push(thread::spawn(move || {
            let path = format!("p{}", i);
            let body = format!("body-{}", i);
            let ctx = kv_ctx(&path, body.as_bytes(), None, 60_000);
            let m = e.mint(&Role::new("r"), &ctx).unwrap();
            assert_eq!(m.body.as_slice(), body.as_bytes());
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    // Verify all paths landed correctly.
    for i in 0..16 {
        let path = format!("p{}", i);
        let body = format!("body-{}", i);
        assert_eq!(e.read_latest(&path).unwrap().as_slice(), body.as_bytes());
    }
}
