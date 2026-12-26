//! # Allocation budgets for `mosaic-ios-project`
//!
//! The project file is generated from a description that comes from a
//! package manifest. An unusable description must be refused before any of
//! the project is built.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling, not an exact figure: each sits two to three times
//! above the measured number written beside it. It is there to catch work
//! that grows, and, for a refused input, work that should not have started.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosaic_ios_project::{default_bundle_identifier, project_pbxproj, IosApp, ProjectError};

coding_adventures_test_bootstrap::install_counting_allocator!();

/// Run `f` and return its value with the bytes it asked the heap for.
/// `measure` reports `None` if the allocator is not installed, so this fails
/// instead of passing on a count of zero.
fn allocated<R>(f: impl FnOnce() -> R) -> (R, u64) {
    let (value, stats) = measure(f);
    let stats = stats.expect("the counting allocator is installed");
    (value, stats.bytes_allocated)
}

/// A small, valid app with one Swift source.
fn app() -> IosApp {
    IosApp {
        product_name: "Card".to_string(),
        display_name: "Card".to_string(),
        bundle_identifier: default_bundle_identifier("card"),
        marketing_version: "1.0".to_string(),
        deployment_target: "16.0".to_string(),
        swift_sources: vec!["Sources/Card.swift".to_string()],
        c_sources: Vec::new(),
        headers: Vec::new(),
        header_search_paths: Vec::new(),
        swift_include_paths: Vec::new(),
        preprocessor_definitions: Vec::new(),
        xcframeworks: Vec::new(),
        source_root: String::new(),
        ui_test_sources: Vec::new(),
        debug_compilation_conditions: Vec::new(),
    }
}

/// A one-source project is generated within its budget.
#[test]
fn a_small_project_stays_within_budget() {
    let app = app();
    let (project, bytes) = allocated(|| project_pbxproj(&app));
    assert!(project.is_ok());
    // Measured 65802 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 160 * 1024, "{bytes} bytes");
}

/// A control character in the product name is refused with only the error
/// value allocated.
#[test]
fn an_unusable_name_is_refused_before_building() {
    let mut app = app();
    app.product_name = "Card\n".to_string();
    let (project, bytes) = allocated(|| project_pbxproj(&app));
    assert!(matches!(
        project,
        Err(ProjectError::InvalidText {
            field: "product_name",
            ..
        })
    ));
    // Measured 5 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 16, "{bytes} bytes");
}
