//! No mutant switches in the shipped code.
//!
//! A *mutant* is a copy of a bug, kept to show that a test would catch it. It
//! belongs to the tests. If the hub carried a flag that turns a bug back on,
//! every release build would ship that bug with one boolean between it and the
//! user. So the sources are checked: the only conditional compilation they may
//! hold is the `fake` feature, the README doc test and the unit-test module.

use std::fs;
use std::path::Path;

/// The whole of `src/`. A new file fails the test until it is listed here, so
/// nothing escapes the check by being new.
const SOURCES: [&str; 6] = [
    "capabilities.rs",
    "fake.rs",
    "hub.rs",
    "lib.rs",
    "retained.rs",
    "seq.rs",
];

#[test]
fn the_sources_hold_no_way_to_bring_a_bug_back() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found: Vec<String> = fs::read_dir(&src)
        .expect("src is readable")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    found.sort();
    assert_eq!(found, SOURCES);
    for name in SOURCES {
        let text = fs::read_to_string(src.join(name)).expect("readable");
        // The unit tests at the foot of a file are not shipped.
        let shipped = text.split("#[cfg(test)]\nmod tests").next().unwrap_or("");
        assert!(!shipped.is_empty(), "{name}");
        for word in ["switch", "mutant", "cfg(test)", "cfg!(", "cfg_attr"] {
            assert!(
                !shipped.to_lowercase().contains(word),
                "{name} holds a test hook: {word}"
            );
        }
    }
}
