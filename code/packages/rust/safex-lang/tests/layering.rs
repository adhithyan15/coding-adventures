//! **Strict layering**: `safex-vm` and the grammar toolchain are below this
//! crate, so none of them may depend on it, directly or through others.
//!
//! The check reads `cargo metadata` (which only reads manifests; nothing is
//! built or fetched).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The crates that must stay below.
const LOWER: [&str; 4] = ["safex-vm", "grammar-tools", "lexer", "parser"];
const TOP: &str = "safex-lang";

/// Package name → names of the packages it depends on (any kind of
/// dependency), for every package in the graph of `manifest`.
fn dependencies(manifest: &Path) -> BTreeMap<String, BTreeSet<String>> {
    let output = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--format-version",
            "1",
            "--offline",
            "--no-deps",
        ])
        .arg("--manifest-path")
        .arg(manifest)
        .output()
        .expect("cargo metadata runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).expect("JSON");
    json["packages"]
        .as_array()
        .expect("packages")
        .iter()
        .map(|p| {
            let names = p["dependencies"]
                .as_array()
                .expect("dependencies")
                .iter()
                .filter_map(|d| d["name"].as_str().map(str::to_owned))
                .collect();
            (p["name"].as_str().expect("name").to_owned(), names)
        })
        .collect()
}

/// The lower crates that reach [`TOP`], each with the path that does.
fn violations(graph: &BTreeMap<String, BTreeSet<String>>) -> Vec<String> {
    let mut found = Vec::new();
    for lower in LOWER {
        assert!(graph.contains_key(lower), "{lower} is not in the graph");
        let mut stack = vec![vec![lower.to_owned()]];
        let mut seen = BTreeSet::new();
        while let Some(path) = stack.pop() {
            let last = path.last().expect("not empty");
            if last == TOP {
                found.push(path.join(" -> "));
                break;
            }
            for next in graph.get(last).into_iter().flatten() {
                if seen.insert(next.clone()) {
                    stack.push([path.clone(), vec![next.clone()]].concat());
                }
            }
        }
    }
    found
}

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the workspace directory")
        .to_owned()
}

#[test]
fn nothing_below_depends_on_the_front_end() {
    let graph = dependencies(&workspace().join("Cargo.toml"));
    assert!(
        graph[TOP].contains("safex-vm"),
        "the graph is the wrong one"
    );
    assert_eq!(violations(&graph), Vec::<String>::new());
}

/// The negative control: copy the real manifests into a temporary workspace,
/// add the forbidden edge, and require the check to fail.
#[test]
fn an_injected_upward_edge_is_found() {
    let source = workspace();
    let temporary = Path::new(env!("CARGO_TARGET_TMPDIR")).join("layering-negative");
    let _ = std::fs::remove_dir_all(&temporary);

    // Every path dependency reachable from the five crates.
    let mut queue: Vec<String> = LOWER
        .iter()
        .chain([&TOP])
        .map(|s| (*s).to_owned())
        .collect();
    let mut copied = BTreeSet::new();
    while let Some(directory) = queue.pop() {
        if !copied.insert(directory.clone()) {
            continue;
        }
        let manifest = std::fs::read_to_string(source.join(&directory).join("Cargo.toml"))
            .unwrap_or_else(|e| panic!("{directory}: {e}"));
        for part in manifest.split("path = \"../").skip(1) {
            queue.push(part.split('"').next().expect("a path").to_owned());
        }
        let to = temporary.join(&directory);
        std::fs::create_dir_all(to.join("src")).expect("directory");
        std::fs::write(to.join("src/lib.rs"), "").expect("stub");
        std::fs::write(to.join("Cargo.toml"), manifest).expect("manifest");
    }
    let members: Vec<String> = copied.iter().map(|d| format!("\"{d}\"")).collect();
    std::fs::write(
        temporary.join("Cargo.toml"),
        format!(
            "[workspace]\nresolver = \"2\"\nmembers = [{}]\n",
            members.join(", ")
        ),
    )
    .expect("workspace manifest");

    // The copy is clean before the edge is added.
    let clean = dependencies(&temporary.join("Cargo.toml"));
    assert_eq!(violations(&clean), Vec::<String>::new());

    let lexer = temporary.join("lexer/Cargo.toml");
    let manifest = std::fs::read_to_string(&lexer).expect("lexer manifest");
    assert!(manifest.contains("[dependencies]"));
    std::fs::write(
        &lexer,
        manifest.replace(
            "[dependencies]",
            "[dependencies]\nsafex-lang = { path = \"../safex-lang\" }",
        ),
    )
    .expect("inject");
    let found = violations(&dependencies(&temporary.join("Cargo.toml")));
    println!("injected edge found: {found:?}");
    assert!(
        found.iter().any(|p| p == "lexer -> safex-lang"),
        "{found:?}"
    );
    // The parser reaches it through the lexer.
    assert!(
        found.iter().any(|p| p == "parser -> lexer -> safex-lang"),
        "{found:?}"
    );
}
