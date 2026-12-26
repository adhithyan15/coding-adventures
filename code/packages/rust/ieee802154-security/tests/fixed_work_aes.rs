//! Secret keys must only reach the fixed-work AES entry point.
//!
//! The table-based and fixed-work functions return identical ciphertext, so no
//! black-box test can tell them apart. This reads the source instead: the only
//! item taken from the AES crate must be `aes128_encrypt_block_fixed`, and no
//! other path into that crate may be spelled out.

const SOURCE: &str = include_str!("../src/lib.rs");

#[test]
fn the_only_aes_item_used_is_the_fixed_work_entry_point() {
    let mentions: Vec<&str> = SOURCE
        .lines()
        .filter(|line| line.contains("coding_adventures_aes"))
        .collect();
    assert_eq!(
        mentions,
        ["use coding_adventures_aes::aes128_encrypt_block_fixed;"]
    );
}
