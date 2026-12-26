//! # What `Cargo.toml` may say (supply chain)
//!
//! Source files are not the only code a build runs. A *build script* runs on
//! the builder's machine before the crate compiles, a *procedural macro* runs
//! inside the compiler, and every *dependency* brings its own of both. This
//! crate needs none of the three, so its manifest is held to an allowlist.
//!
//! The capability analyzer does not cover this on its own: it accepts a
//! `build.rs` that lives inside the package (it scans it like any other
//! source), and Cargo picks up a `build.rs` with no manifest key at all. So
//! the manifest says `build = false`, which switches that discovery off, and
//! the test below checks that it still says so.
//!
//! The check is deliberately not a TOML parser. It accepts only the few line
//! shapes this manifest uses and rejects everything else, so a new table or
//! key fails until someone reviews it and widens the list.

const MANIFEST: &str = include_str!("../Cargo.toml");

/// The keys `[package]` may set with any value.
const FREE_KEYS: [&str; 4] = ["name", "version", "edition", "description"];

/// `Ok(())` if `manifest` is a single `[package]` table holding only
/// [`FREE_KEYS`] and `build = false`; otherwise the first offending line.
fn check(manifest: &str) -> Result<(), String> {
    let mut lines = manifest
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'));
    if lines.next() != Some("[package]") {
        return Err("must start with [package]".into());
    }
    let mut build_disabled = false;
    for line in lines {
        if line == "build = false" {
            build_disabled = true;
            continue;
        }
        let allowed = line.split_once(" = ").is_some_and(|(key, value)| {
            FREE_KEYS.contains(&key)
                && value.len() >= 2
                && value.starts_with('"')
                && value.ends_with('"')
                && !value.starts_with("\"\"\"")
        });
        if !allowed {
            return Err(format!("line not on the allowlist: {line}"));
        }
    }
    if build_disabled {
        Ok(())
    } else {
        Err("missing `build = false`".into())
    }
}

#[test]
fn manifest_has_no_build_script_proc_macro_or_dependency() {
    assert_eq!(check(MANIFEST), Ok(()));
}

#[test]
fn manifest_check_rejects_each_supply_chain_addition() {
    // Negative controls: the oracle above must be able to fail.
    let good = "[package]\nname = \"x\"\nbuild = false\n";
    assert_eq!(check(good), Ok(()));
    for planted in [
        "build = \"build.rs\"\n",
        "build = true\n",
        "links = \"z\"\n",
        "[lib]\nproc-macro = true\n",
        "[dependencies]\nlibc = \"0.2\"\n",
        "[build-dependencies]\ncc = \"1\"\n",
        "[target.'cfg(unix)'.dependencies]\nlibc = \"0.2\"\n",
    ] {
        assert!(check(&format!("{good}{planted}")).is_err(), "{planted}");
    }
    // Leaving the key out re-enables build.rs discovery.
    assert!(check("[package]\nname = \"x\"\n").is_err());
}
