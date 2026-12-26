//! Secret keys must only reach the fixed-work AES entry point.
//!
//! This crate no longer calls AES itself: CCM* is the `aes-ccm` brick, which
//! uses only the fixed-work block function and has its own gate for that. The
//! table-based functions return identical ciphertext, so no black-box test
//! could tell them apart. This reads the source instead: the brick is the only
//! door to AES, and the AES crate is neither named nor depended on.

const SOURCES: [&str; 6] = [
    include_str!("../src/lib.rs"),
    include_str!("../src/counters.rs"),
    include_str!("../src/hazmat.rs"),
    include_str!("../src/replay.rs"),
    include_str!("../src/seal.rs"),
    include_str!("../src/testing.rs"),
];

#[test]
fn the_only_way_to_aes_is_the_ccm_brick() {
    let mentions: Vec<&str> = SOURCES
        .iter()
        .flat_map(|source| source.lines())
        .filter(|line| line.contains("coding_adventures_aes"))
        .collect();
    assert_eq!(
        mentions,
        ["use coding_adventures_aes_ccm::{AesCcm, SecurityLevel as CcmLevel};"]
    );
}

#[test]
fn the_aes_crate_is_not_a_direct_dependency() {
    let manifest = include_str!("../Cargo.toml");
    assert!(!manifest.contains("coding_adventures_aes ="));
    assert!(manifest.contains("coding_adventures_aes_ccm ="));
}
