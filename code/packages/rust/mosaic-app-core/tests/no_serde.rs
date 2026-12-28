//! The core's dependency closure holds no Serde.
//!
//! The test walks manifests, not a lockfile: a lockfile covers the whole
//! workspace, where Serde is all over. Starting at this crate's `Cargo.toml`
//! it follows every normal, build and target dependency and demands two
//! things of each:
//!
//! 1. it is not a `serde*` package, under its own name or a rename; and
//! 2. it has a `path`. A registry or git crate could pull Serde in where no
//!    manifest here would show it, so none is allowed at all.
//!
//! Dev-dependencies are not part of what ships and are not followed.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// One dependency entry: its key, its `package =` rename and its `path =`.
#[derive(Debug, Default, PartialEq)]
struct Dependency {
    key: String,
    package: Option<String>,
    path: Option<String>,
}

/// The value of `field = "..."` inside an inline table or a table line.
fn field(text: &str, field: &str) -> Option<String> {
    text.split([',', '{', '}']).find_map(|part| {
        let (key, value) = part.split_once('=')?;
        (key.trim() == field).then(|| value.trim().trim_matches(['"', '\'']).to_owned())
    })
}

fn unquote(key: &str) -> String {
    key.trim().trim_matches(['"', '\'']).to_owned()
}

/// Whether a TOML key names a table of shipped dependencies.
fn is_table(key: &str) -> bool {
    matches!(
        unquote(key).as_str(),
        "dependencies" | "build-dependencies" | "build_dependencies"
    )
}

/// Read the shipped dependencies out of a manifest. This reads the subset of
/// TOML that manifests use; an entry written some other way has no `path`
/// here and so fails rule 2 rather than slipping through.
fn dependencies(manifest: &str) -> Vec<Dependency> {
    let manifest = manifest.replace("\r\n", "\n");
    let mut found: Vec<Dependency> = Vec::new();
    // `Some(true)`: inside `[dependencies]`. `Some(false)`: inside
    // `[dependencies.<key>]`, whose lines describe the last entry.
    let mut section: Option<bool> = None;
    // Before the first header, or under `[target...]`, a dotted key can name
    // a dependency table by itself.
    let mut open_table = true;
    for line in manifest.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(header) = line.strip_prefix('[') {
            let header = header.split(']').next().unwrap_or_default();
            let parts: Vec<&str> = header.split('.').map(str::trim).collect();
            open_table = parts.first() == Some(&"target");
            let table = parts.iter().position(|part| is_table(part));
            section = table.map(|index| match parts.get(index + 1) {
                None => true,
                Some(key) => {
                    found.push(Dependency {
                        key: unquote(key),
                        ..Dependency::default()
                    });
                    false
                }
            });
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        // `dependencies.serde = "1"` and `dependencies = { ... }` are legal
        // TOML that no manifest here uses, so they are refused outright: an
        // entry with no path fails rule 2 whatever it names.
        if section.is_none() && open_table && key.split('.').any(|part| is_table(part.trim())) {
            found.push(Dependency {
                key: unquote(key),
                ..Dependency::default()
            });
            continue;
        }
        match section {
            Some(true) => found.push(Dependency {
                key: unquote(key.split('.').next().unwrap_or_default()),
                package: field(value, "package"),
                path: field(value, "path"),
            }),
            Some(false) => {
                if let Some(entry) = found.last_mut() {
                    match key.trim() {
                        "package" => entry.package = Some(unquote(value)),
                        "path" => entry.path = Some(unquote(value)),
                        _ => {}
                    }
                }
            }
            None => {}
        }
    }
    found
}

/// Why an entry may not be in the closure, if it may not.
fn objection(dependency: &Dependency) -> Option<&'static str> {
    let serde = |name: &str| name.to_ascii_lowercase().starts_with("serde");
    if serde(&dependency.key) || dependency.package.as_deref().is_some_and(serde) {
        Some("is Serde")
    } else if dependency.path.is_none() {
        Some("is not a path dependency")
    } else {
        None
    }
}

/// `base` joined with a manifest's `/`-separated relative path, one component
/// at a time so that it works with Windows separators too.
fn join(base: &Path, relative: &str) -> PathBuf {
    let mut path = base.to_path_buf();
    for part in relative.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                path.pop();
            }
            part => path.push(part),
        }
    }
    path
}

#[test]
fn the_dependency_closure_has_no_serde() {
    let mut pending = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR"))];
    let mut visited = BTreeSet::new();
    while let Some(directory) = pending.pop() {
        if !visited.insert(directory.clone()) {
            continue;
        }
        let manifest = std::fs::read_to_string(directory.join("Cargo.toml"))
            .expect("every crate in the closure has a readable manifest");
        for dependency in dependencies(&manifest) {
            assert_eq!(
                objection(&dependency),
                None,
                "{} in {}",
                dependency.key,
                directory.display()
            );
            let path = dependency.path.expect("checked above");
            pending.push(join(&directory, &path));
        }
    }
    // The scan really walked: this crate and bounded-json.
    let names: BTreeSet<_> = visited.iter().filter_map(|dir| dir.file_name()).collect();
    assert_eq!(
        names,
        ["bounded-json", "mosaic-app-core"]
            .iter()
            .map(std::ffi::OsStr::new)
            .collect()
    );
}

#[test]
fn negative_control_the_scan_sees_serde_however_it_is_written() {
    for manifest in [
        "[dependencies]\nserde = \"1\"\n",
        "[dependencies]\r\nserde_json = { version = \"1\" }\r\n",
        "[dependencies]\nserde.workspace = true\n",
        "[dependencies]\njson = { package = \"serde_json\", path = \"../x\" }\n",
        "[dependencies.serde]\nversion = \"1\"\n",
        "[dependencies.json]\npackage = \"serde_json\"\npath = \"../x\"\n",
        "[target.'cfg(unix)'.dependencies]\nserde = \"1\"\n",
        "[build-dependencies]\n\"serde\" = \"1\"\n",
        "[dependencies]\nlibc = \"0.2\"\n",
        "dependencies.serde = \"1\"\n",
        "dependencies = { serde = { version = \"1\", path = \"../x\" } }\n",
        "build-dependencies.serde.version = \"1\"\n",
        "target.'cfg(unix)'.dependencies.serde = \"1\"\n",
        "[target.'cfg(unix)']\ndependencies.serde = \"1\"\n",
    ] {
        let found = dependencies(manifest);
        assert_eq!(found.len(), 1, "{manifest:?}");
        assert!(objection(&found[0]).is_some(), "{manifest:?}");
    }
}

#[test]
fn positive_control_path_dependencies_and_dev_dependencies_pass() {
    let manifest = "[package]\r\nname = \"x\"\r\n\r\n[dependencies]\r\n# serde = \"1\"\r\n\
                    a = { path = \"../a\", features = [\"b\"] }\r\n\r\n\
                    [dev-dependencies]\r\nserde = \"1\"\r\n";
    let found = dependencies(manifest);
    assert_eq!(found.len(), 1);
    assert_eq!(objection(&found[0]), None);
    assert_eq!(found[0].path.as_deref(), Some("../a"));
    assert_eq!(
        join(Path::new("r/mosaic-app-core"), "../bounded-json"),
        Path::new("r").join("bounded-json")
    );
}
