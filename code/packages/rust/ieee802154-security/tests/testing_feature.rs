//! The test doubles must stay out of ordinary builds. Tests always have the
//! feature on (see the dev-dependency), so this reads the declarations.

/// Whether a manifest turns any feature on by default, however it is spaced.
fn declares_default_features(manifest: &str) -> bool {
    let compact: String = manifest.chars().filter(|c| !c.is_whitespace()).collect();
    compact.contains("default=")
}

/// Negative control: the unspaced and wrapped spellings are caught, and a
/// dependency's `default-features` is not mistaken for one.
#[test]
fn the_default_feature_check_ignores_spacing() {
    for manifest in [
        "[features]\ndefault=[\"testing\"]\n",
        "[features]\ndefault   =\n  [\"testing\"]\n",
    ] {
        assert!(declares_default_features(manifest), "{manifest}");
    }
    assert!(!declares_default_features(
        "x = { default-features = false }"
    ));
}

#[test]
fn the_in_memory_store_is_only_exported_behind_the_testing_feature() {
    let lib = include_str!("../src/lib.rs");
    assert!(lib.contains("#[cfg(feature = \"testing\")]\npub mod testing;"));
    assert!(!lib.contains("pub use testing"));
    let manifest = include_str!("../Cargo.toml");
    assert!(manifest.contains("\ntesting = []\n"));
    assert!(!declares_default_features(manifest));
}
