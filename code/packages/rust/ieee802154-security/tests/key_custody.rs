//! Key custody: a key must not leak through formatting, must not be silently
//! duplicated, and must be wiped when it is dropped. The "not Copy" half is a
//! `compile_fail` doctest on `Aes128Key`.

use ieee802154_security::{Aes128Key, InMemoryKeyStore, KeyStoreSummary, NormalizedKeyIdentifier};

/// Sixteen distinct bytes, so any leak of any byte is recognisable.
const KEY: [u8; 16] = [
    0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xab, 0xac, 0xad, 0xae, 0xaf,
];

/// Every spelling a derived `Debug` could use for a key byte.
fn assert_no_key_bytes(rendered: &str) {
    // Type names contain digits and hex pairs of their own ("Aes128Key").
    let lower = rendered
        .replace("Aes128Key", "")
        .replace("InMemoryKeyStore", "")
        .to_lowercase();
    for byte in KEY {
        for spelling in [format!("{byte}"), format!("{byte:02x}")] {
            assert!(
                !lower.contains(&spelling),
                "{spelling} leaked in {rendered}"
            );
        }
    }
}

#[test]
fn debug_output_is_redacted() {
    let key = Aes128Key::new(KEY);
    assert_eq!(format!("{key:?}"), "Aes128Key(..)");
    assert_no_key_bytes(&format!("{key:#?}"));
}

#[test]
fn debug_output_of_a_key_store_is_redacted() {
    let mut store = InMemoryKeyStore::new();
    store.insert(NormalizedKeyIdentifier::Implicit, Aes128Key::new(KEY));
    assert_no_key_bytes(&format!("{store:?}"));
}

#[test]
fn keys_have_a_drop_step_to_wipe_them() {
    // A type holding only `[u8; 16]` needs no drop; one that wipes does.
    assert!(std::mem::needs_drop::<Aes128Key>());
}

#[test]
fn a_looked_up_key_is_borrowed_from_the_store() {
    let mut store = InMemoryKeyStore::new();
    store.insert(NormalizedKeyIdentifier::Implicit, Aes128Key::new(KEY));
    let key = store.lookup(&NormalizedKeyIdentifier::Implicit).unwrap();
    assert_eq!(key.expose_for_crypto(), &KEY);
}

#[test]
fn any_one_kind_of_explicit_key_counts_as_explicit() {
    let only = |identifier: NormalizedKeyIdentifier| {
        KeyStoreSummary::from_identifiers([&identifier]).has_explicit_keys()
    };
    assert!(!only(NormalizedKeyIdentifier::Implicit));
    assert!(only(NormalizedKeyIdentifier::KeyIndex(1)));
    assert!(only(NormalizedKeyIdentifier::KeySource4 {
        source: [0; 4],
        index: 1
    }));
    assert!(only(NormalizedKeyIdentifier::KeySource8 {
        source: [0; 8],
        index: 1
    }));
}
