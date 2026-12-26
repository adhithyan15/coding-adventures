//! The test doubles must stay out of ordinary builds. Tests always have the
//! feature on (see the dev-dependency), so this reads the declarations.

#[test]
fn the_in_memory_store_is_only_exported_behind_the_testing_feature() {
    let lib = include_str!("../src/lib.rs");
    assert!(lib.contains("#[cfg(feature = \"testing\")]\npub mod testing;"));
    assert!(!lib.contains("pub use testing"));
    let manifest = include_str!("../Cargo.toml");
    assert!(manifest.contains("\ntesting = []\n"));
    assert!(!manifest.contains("default ="));
}
