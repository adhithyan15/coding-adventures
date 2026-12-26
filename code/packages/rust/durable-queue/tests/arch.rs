//! Shape checks: the queue only delivers (PRN32 section 9).

#[allow(non_snake_case)]
mod ARCH {
    use std::fs;
    use std::path::Path;

    /// Words of the layers above and below the queue. (`item` is not one: it
    /// is the ordering crate's generic word for a queued thing.)
    const FORBIDDEN: [&str; 12] = [
        "effect",
        "began",
        "doubt",
        "confirm",
        "capability",
        "site",
        "shop",
        "price",
        "label",
        "printer",
        "raster",
        "page",
    ];

    /// The log's fault seam, which was named before the split.
    const ALLOWED: [&str; 2] = ["MediumEffect", "StoreEffect"];

    /// The queue and everything of this repository it is built on.
    const CRATES: [&str; 4] = [
        "durable-queue",
        "record-log",
        "idempotency-store",
        "schedule-policy",
    ];

    /// The forbidden words among the identifiers of `code`. Comments are not
    /// code.
    fn offences(code: &str) -> Vec<String> {
        let mut found = Vec::new();
        for line in code.lines() {
            let line = line.split("//").next().unwrap_or("");
            for word in line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
                if ALLOWED.contains(&word) {
                    continue;
                }
                // `begin_effect` and `InDoubt` are read as their parts.
                let mut parts = vec![String::new()];
                for c in word.chars() {
                    if c == '_' || c.is_ascii_uppercase() {
                        parts.push(String::new());
                    }
                    if c != '_' {
                        parts.last_mut().unwrap().push(c.to_ascii_lowercase());
                    }
                }
                let named = |f: &&str| {
                    parts
                        .iter()
                        .any(|p| p == f || p.strip_suffix('s') == Some(f))
                };
                if FORBIDDEN.iter().any(named) {
                    found.push(word.to_string());
                }
            }
        }
        found
    }

    /// Fault fakes and tests speak of the faults they inject.
    fn test_only(path: &Path) -> bool {
        let name = path.file_stem().and_then(|n| n.to_str()).unwrap_or("");
        name.starts_with("fake") || name.ends_with("tests") || name == "harness"
    }

    fn sources(directory: &Path, out: &mut Vec<String>) {
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") && !test_only(&path) {
                out.push(fs::read_to_string(path).unwrap());
            }
        }
    }

    /// The path dependencies a manifest needs outside its tests.
    fn dependencies(manifest: &str) -> Vec<String> {
        manifest
            .split("\n[")
            .map(|table| table.trim_start_matches('['))
            .filter(|table| table.starts_with("dependencies]"))
            .flat_map(str::lines)
            .filter(|line| line.contains("path ="))
            .filter_map(|line| line.split(['=', ' ', '.']).next())
            .map(String::from)
            .collect()
    }

    #[test]
    fn the_queue_only_delivers() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut todo = vec!["durable-queue".to_string()];
        let mut seen = Vec::new();
        while let Some(name) = todo.pop() {
            let manifest = fs::read_to_string(root.join(&name).join("Cargo.toml")).unwrap();
            todo.extend(dependencies(&manifest));
            seen.push(name);
        }
        assert!(seen.len() > 3, "the walk found nothing");
        for layer in ["effect-ledger", "effect-policy"] {
            assert!(!seen.iter().any(|n| n == layer), "depends on {layer}");
        }
        for name in CRATES {
            let mut files = Vec::new();
            sources(&root.join(name).join("src"), &mut files);
            for code in files {
                assert_eq!(offences(&code), Vec::<String>::new(), "{name}");
            }
        }
    }

    /// Negative control: the check sees what it is there to see.
    #[test]
    fn the_queue_only_delivers_would_catch_an_offender() {
        assert_eq!(
            offences("fn begin_effect(shop: u8) { let x: InDoubt; }"),
            ["begin_effect", "shop", "InDoubt"]
        );
        assert_eq!(
            dependencies("[dependencies]\neffect-ledger = { path = \"../effect-ledger\" }\n"),
            ["effect-ledger"]
        );
    }
}
