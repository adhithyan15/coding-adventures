//! Secret keys must only reach the fixed-work AES entry point.
//!
//! The table-based and fixed-work functions return identical ciphertext, so no
//! black-box test can tell them apart. This reads the source instead: the only
//! item taken from the AES crate must be `aes128_encrypt_block_fixed`, and no
//! other path into that crate may be spelled out.

const SOURCES: [&str; 6] = [
    include_str!("../src/lib.rs"),
    include_str!("../src/counters.rs"),
    include_str!("../src/hazmat.rs"),
    include_str!("../src/replay.rs"),
    include_str!("../src/seal.rs"),
    include_str!("../src/testing.rs"),
];

#[test]
fn the_only_aes_item_used_is_the_fixed_work_entry_point() {
    let mentions: Vec<&str> = SOURCES
        .iter()
        .flat_map(|source| source.lines())
        .filter(|line| line.contains("coding_adventures_aes"))
        .collect();
    assert_eq!(
        mentions,
        ["use coding_adventures_aes::aes128_encrypt_block_fixed;"]
    );
}
