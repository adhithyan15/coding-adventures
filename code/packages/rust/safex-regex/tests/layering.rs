//! # The dependency direction
//!
//! `safex-vm` is the bottom layer and has no dependencies; this crate sits on
//! it and has only that one. Read from the manifests, so that an edge added
//! the wrong way round fails here.

/// The names listed under `[dependencies]`.
fn dependencies(manifest: &str) -> Vec<&str> {
    manifest
        .lines()
        .skip_while(|line| line.trim() != "[dependencies]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split_once('='))
        .map(|(name, _)| name.trim())
        .collect()
}

#[test]
fn safex_vm_does_not_depend_on_the_front_end() {
    let vm = include_str!("../../safex-vm/Cargo.toml");
    assert!(dependencies(vm).is_empty(), "safex-vm has no dependencies");
    assert!(!vm.contains("safex-regex"), "not even for tests");
    let ours = include_str!("../Cargo.toml");
    assert_eq!(dependencies(ours), ["safex-vm"]);
}

/// The check itself can fail.
#[test]
fn a_reversed_edge_would_be_seen() {
    let bad = "[package]\n[dependencies]\nsafex-regex = { path = \"..\" }\n[dev-dependencies]\n";
    assert_eq!(dependencies(bad), ["safex-regex"]);
}
