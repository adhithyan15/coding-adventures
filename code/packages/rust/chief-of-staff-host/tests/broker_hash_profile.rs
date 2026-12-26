//! The broker launch hashes the broker binary inside the host's bootstrap
//! timeout (D18S), so dev and test builds must not run that hash unoptimized.
//!
//! `level_one_host.rs` is what fails when they do, but only when the runner is
//! slow or the debug binary large enough, and then only as `BrokerLaunch`.
//! This test fails every time, and says why. It reads the workspace manifest
//! at compile time, so it needs no filesystem access and no clock.

const WORKSPACE_MANIFEST: &str = include_str!("../../Cargo.toml");

/// The lines of one manifest table, comments and blank lines left out.
fn table(header: &str) -> Vec<&'static str> {
    WORKSPACE_MANIFEST
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != header)
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect()
}

#[test]
fn the_crates_a_broker_launch_hashes_with_are_optimized_in_dev_builds() {
    for name in ["coding_adventures_sha256", "coding_adventures_zeroize"] {
        let header = format!("[profile.dev.package.{name}]");
        assert!(
            table(&header).contains(&"opt-level = 3"),
            "{header} must set opt-level = 3: the broker hash runs inside the \
             host's bootstrap timeout"
        );
    }
}
