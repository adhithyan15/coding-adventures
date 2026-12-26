//! The source gates name their files; a new module must be added to them.

#[test]
fn the_source_gates_cover_every_module() {
    let mut files: Vec<String> = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    assert_eq!(
        files,
        [
            "counters.rs",
            "hazmat.rs",
            "lib.rs",
            "replay.rs",
            "seal.rs",
            "testing.rs"
        ]
    );
}
