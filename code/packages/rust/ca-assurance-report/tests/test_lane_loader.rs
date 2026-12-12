//! WD-004b1: falsification tests for the safe lane artifact loader.
//!
//! Every test that corrupts something does so in a throw-away copy of the
//! artifact layout (`Repo`), never in a tracked file.  The shape of each test
//! is the one VER04h uses: start from a copy that loads, change exactly one
//! thing, and expect the named failure code.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use coding_adventures_ca_assurance_report::json::JsonValue;
use coding_adventures_ca_assurance_report::lane_evidence::parse_consumer_registry;
use coding_adventures_ca_assurance_report::lane_loader::{
    binding_source, canonical_json, labels_manifest_digest, lexical_containment, load_active_lanes,
    load_lane, parse_domain_labels, plain_root_text, read_repo_file, runner_root,
    source_tree_digest, LaneLoadError, PathFlavor, SourceKind, READINESS_CHECKS, UNCLAIMED,
};

const PACKAGES: [&str; 3] = [
    "go/ct-compare",
    "python/ct-compare",
    "typescript/ct-compare",
];

fn real_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..")
}

// ---------------------------------------------------------------------------
// A throw-away repository holding exactly the files a load opens.
// ---------------------------------------------------------------------------

static COUNTER: AtomicU32 = AtomicU32::new(0);

struct Repo {
    root: PathBuf,
}

impl Repo {
    fn new() -> Repo {
        let id = COUNTER.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("wd004b1-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let repo = Repo { root };
        let real = real_root();
        let fixture = "code/specs/fixtures/ct-compare-warrant-v1";
        for rel in [
            "code/specs/ct-compare.warrant".to_string(),
            format!("{fixture}/corpus.json"),
            format!("{fixture}/cases.tfv"),
            format!("{fixture}/consumers.json"),
        ] {
            repo.copy_from(&real, &rel);
        }
        let registry = fs::read(real.join(fixture).join("consumers.json")).unwrap();
        let registry = parse_consumer_registry(&registry).expect("checked-in registry parses");
        for row in &registry.consumers {
            let labels = row
                .evidence_manifest
                .replace("test-manifest.json", "domain-labels.json");
            for rel in [
                &row.binding,
                &row.runner_entry,
                &row.evidence_manifest,
                &labels,
            ]
            .into_iter()
            .chain(row.build_files.iter())
            {
                repo.copy_from(&real, rel);
            }
            // The source root named by the binding and the lane's runner root,
            // which the freshness checks (WD-004b2) walk.
            let binding = String::from_utf8(repo.read(&row.binding)).unwrap();
            let source = binding_source(binding.as_bytes()).expect("checked-in binding source");
            repo.copy_tree(&real, &source_rel(&row.package_root, &source));
            repo.copy_tree(&real, runner_root(&row.lane).expect("runner root"));
            // A Python lane's runner package is scanned whole (WD-004b3).
            if row.lane == "python" {
                repo.copy_tree(&real, "code/packages/python/warrant-corpus");
            }
        }
        repo
    }

    /// Copy a directory tree, leaving out what the digests never read and what
    /// a build may have left behind.
    fn copy_tree(&self, real: &Path, rel: &str) {
        fn walk(from: &Path, to: &Path) {
            fs::create_dir_all(to).unwrap();
            for entry in fs::read_dir(from).unwrap() {
                let entry = entry.unwrap();
                let name = entry.file_name().to_string_lossy().into_owned();
                if ["__pycache__", "node_modules", ".venv", "dist", "target"]
                    .contains(&name.as_str())
                {
                    continue;
                }
                let meta = fs::symlink_metadata(entry.path()).unwrap();
                if meta.is_dir() {
                    walk(&entry.path(), &to.join(&name));
                } else if meta.is_file() {
                    fs::copy(entry.path(), to.join(&name)).unwrap();
                }
            }
        }
        walk(&real.join(rel), &self.root.join(rel));
    }

    fn copy_from(&self, real: &Path, rel: &str) {
        let to = self.root.join(rel);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(real.join(rel), to).unwrap_or_else(|e| panic!("copy {rel}: {e}"));
    }

    fn read(&self, rel: &str) -> Vec<u8> {
        fs::read(self.root.join(rel)).unwrap()
    }

    fn write(&self, rel: &str, bytes: &[u8]) {
        fs::write(self.root.join(rel), bytes).unwrap();
    }

    /// Write a file, creating its directories.
    fn write_deep(&self, rel: &str, bytes: &[u8]) {
        let path = self.root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn edit_text(&self, rel: &str, from: &str, to: &str) {
        let text = String::from_utf8(self.read(rel)).unwrap();
        assert!(text.contains(from), "{rel} does not contain {from:?}");
        self.write(rel, text.replacen(from, to, 1).as_bytes());
    }

    fn load(&self, package: &str) -> Result<(), LaneLoadError> {
        load_lane(&self.root, package).map(|_| ())
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn toolchain_field(manifest: &[u8], field: &str) -> String {
    let text = std::str::from_utf8(manifest).expect("manifest is UTF-8");
    let value = JsonValue::parse(text).expect("manifest is valid JSON");
    value
        .get("toolchain")
        .and_then(|toolchain| toolchain.get(field))
        .and_then(JsonValue::as_str)
        .unwrap_or_else(|| panic!("toolchain.{field} is a string"))
        .to_owned()
}

/// Change one parsed field in a private manifest copy, without guessing what
/// value the checked-in fixture currently carries. The round trip asserts that
/// the requested field changed and every other JSON value stayed the same.
fn mutate_toolchain_field(manifest: &[u8], field: &str) -> (Vec<u8>, String, String) {
    let text = std::str::from_utf8(manifest).expect("manifest is UTF-8");
    let mut value = JsonValue::parse(text).expect("manifest is valid JSON");
    let original = toolchain_field(manifest, field);
    let replacement = format!("{original}-test-variant");
    assert_ne!(original, replacement, "the field mutation is nonempty");

    let JsonValue::Object(root) = &mut value else {
        panic!("manifest is an object");
    };
    let Some(JsonValue::Object(toolchain)) = root.get_mut("toolchain") else {
        panic!("manifest has a toolchain object");
    };
    let previous = toolchain.insert(field.to_owned(), JsonValue::String(replacement.clone()));
    assert_eq!(
        previous.and_then(|value| value.as_str().map(str::to_owned)),
        Some(original.clone())
    );

    let rewritten = canonical_json(&value).into_bytes();
    assert_ne!(rewritten, manifest, "the serialized manifest changed");
    let rewritten_text = std::str::from_utf8(&rewritten).expect("canonical manifest is UTF-8");
    let reparsed = JsonValue::parse(rewritten_text).expect("canonical manifest is valid JSON");
    assert_eq!(reparsed, value, "only the requested semantic field changed");
    assert_eq!(toolchain_field(&rewritten, field), replacement);
    (rewritten, original, replacement)
}

fn source_rel(package_root: &str, source: &str) -> String {
    if source == "." {
        package_root.to_owned()
    } else {
        format!("{package_root}/{source}")
    }
}

/// The repository-relative source root of a checked-in lane.
fn lane_source_rel(package: &str) -> String {
    let (lane, name) = package.split_once('/').unwrap();
    let root = format!("code/packages/{lane}/{name}");
    let binding = fs::read(real_root().join(format!("{root}/evidence.bindings"))).unwrap();
    source_rel(&root, &binding_source(&binding).unwrap())
}

fn manifest_rel(package: &str) -> String {
    format!("code/packages/{package}/evidence/test-manifest.json")
}

/// Return the manifest's runner-selected toolchain version without assuming a
/// particular Python release.
fn toolchain_version(manifest: &JsonValue) -> &str {
    manifest
        .get("toolchain")
        .and_then(|toolchain| toolchain.get("version"))
        .and_then(JsonValue::as_str)
        .expect("manifest has a string toolchain.version")
}

fn toolchain_version_mut(manifest: &mut JsonValue) -> &mut String {
    match manifest {
        JsonValue::Object(root) => match root.get_mut("toolchain") {
            Some(JsonValue::Object(toolchain)) => match toolchain.get_mut("version") {
                Some(JsonValue::String(version)) => version,
                _ => panic!("manifest has a string toolchain.version"),
            },
            _ => panic!("manifest has a toolchain object"),
        },
        _ => panic!("manifest is an object"),
    }
}

fn without_toolchain_version(manifest: &JsonValue) -> JsonValue {
    let mut versionless = manifest.clone();
    match &mut versionless {
        JsonValue::Object(root) => match root.get_mut("toolchain") {
            Some(JsonValue::Object(toolchain)) => {
                assert!(toolchain.remove("version").is_some());
            }
            _ => panic!("manifest has a toolchain object"),
        },
        _ => panic!("manifest is an object"),
    }
    versionless
}

/// Mutate exactly the version field and prove that the serialized manifest's
/// remaining structure is unchanged.
fn replace_toolchain_version(text: &str, replacement: &str) -> String {
    let mut manifest = JsonValue::parse(text).expect("manifest parses");
    assert_ne!(toolchain_version(&manifest), replacement);
    let unchanged_fields = without_toolchain_version(&manifest);
    *toolchain_version_mut(&mut manifest) = replacement.to_owned();
    assert_eq!(without_toolchain_version(&manifest), unchanged_fields);

    let serialized = manifest.to_pretty_string(2);
    let reparsed = JsonValue::parse(&serialized).expect("mutated manifest parses");
    assert_eq!(toolchain_version(&reparsed), replacement);
    assert_eq!(without_toolchain_version(&reparsed), unchanged_fields);
    serialized
}

fn labels_rel(package: &str) -> String {
    format!("code/packages/{package}/evidence/domain-labels.json")
}

fn expect_code<T>(result: Result<T, LaneLoadError>, code: &str, needle: &str) {
    match result {
        Ok(_) => panic!("expected failure `{code}` ({needle}) but the load succeeded"),
        Err(error) => {
            assert_eq!(error.code, code, "wrong failure code: {error}");
            assert!(
                error.to_string().contains(needle),
                "`{error}` does not mention {needle:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The checked-in artifacts load.
// ---------------------------------------------------------------------------

#[test]
fn every_checked_in_lane_loads_with_its_named_checks_and_no_release_claim() {
    for package in PACKAGES {
        let lane =
            load_lane(&real_root(), package).unwrap_or_else(|e| panic!("{package} must load: {e}"));
        assert_eq!(lane.consumer.package, package);
        assert_eq!(lane.manifest.package, package);
        assert_eq!(lane.manifest.tests.len(), 29);
        // The honest headline is the label split, never the manifest's total.
        assert_eq!(lane.labels.cases_by_label.get("full"), Some(&65_537));
        assert_eq!(
            lane.labels.cases_by_label.get("bounded-set"),
            Some(&506_572)
        );
        assert_eq!(lane.readiness.passed, READINESS_CHECKS.to_vec());
        assert!(!lane.readiness.release_ready);
        assert_eq!(lane.readiness.sandbox, "absent");
        let text = lane.render_readiness();
        assert!(text.contains("release_ready: false"), "{text}");
        assert!(text.contains("sandbox: absent"), "{text}");
        assert!(text.contains("makes no claim"), "{text}");
        for unclaimed in UNCLAIMED {
            assert!(text.contains(unclaimed), "{text} lacks {unclaimed}");
        }
    }
}

#[test]
fn the_checked_in_registry_is_active_for_exactly_the_three_lanes() {
    let bytes =
        fs::read(real_root().join("code/specs/fixtures/ct-compare-warrant-v1/consumers.json"))
            .unwrap();
    let registry = parse_consumer_registry(&bytes).unwrap();
    let rows: Vec<(&str, &str)> = registry
        .consumers
        .iter()
        .map(|row| (row.package.as_str(), row.status.as_str()))
        .collect();
    assert_eq!(
        rows,
        vec![
            ("go/ct-compare", "active"),
            ("python/ct-compare", "active"),
            ("typescript/ct-compare", "active"),
        ]
    );
    assert_eq!(registry.active_consumer_count, 3);
    let lanes = load_active_lanes(&real_root()).expect("all active lanes load");
    let loaded: Vec<&str> = lanes
        .iter()
        .map(|lane| lane.consumer.package.as_str())
        .collect();
    assert_eq!(loaded, PACKAGES.to_vec());
}

#[test]
fn a_rust_package_is_not_a_lane_package() {
    // The legacy loader owns `rust/*`; a Rust manifest is never read as a lane.
    let repo = Repo::new();
    expect_code(
        repo.load("rust/ct-compare"),
        "not-registered",
        "rust/ct-compare",
    );
}

// ---------------------------------------------------------------------------
// Registry join.
// ---------------------------------------------------------------------------

fn set_python_status(repo: &Repo, status: &str) {
    let rel = "code/specs/fixtures/ct-compare-warrant-v1/consumers.json";
    let text = String::from_utf8(repo.read(rel)).unwrap();
    let mut registry = JsonValue::parse(&text).unwrap();
    let object = match &mut registry {
        JsonValue::Object(object) => object,
        _ => panic!("registry object"),
    };
    let rows = match object.get_mut("consumers") {
        Some(JsonValue::Array(rows)) => rows,
        _ => panic!("rows"),
    };
    let mut active = 0.0;
    for row in rows.iter_mut() {
        if let JsonValue::Object(row) = row {
            if row.get("package").and_then(JsonValue::as_str) == Some("python/ct-compare") {
                row.insert("status".into(), JsonValue::String(status.into()));
            }
            if row.get("status").and_then(JsonValue::as_str) == Some("active") {
                active += 1.0;
            }
        }
    }
    object.insert("active_consumer_count".into(), JsonValue::Number(active));
    repo.write(rel, registry.to_pretty_string(2).as_bytes());
}

#[test]
fn a_planned_row_cannot_authorize_a_load_but_its_siblings_still_load() {
    let repo = Repo::new();
    set_python_status(&repo, "planned");
    expect_code(repo.load("python/ct-compare"), "not-active", "planned");
    repo.load("go/ct-compare")
        .expect("an active sibling is unaffected");
    let lanes = load_active_lanes(&repo.root).expect("two active lanes load");
    assert_eq!(lanes.len(), 2);
}

#[test]
fn a_manifest_for_another_package_is_refused() {
    // The Go manifest placed where the Python registry row expects its own.
    let repo = Repo::new();
    let go = repo.read(&manifest_rel("go/ct-compare"));
    repo.write(&manifest_rel("python/ct-compare"), &go);
    expect_code(repo.load("python/ct-compare"), "manifest", "package");
}

#[test]
fn a_registry_that_does_not_parse_is_refused() {
    let repo = Repo::new();
    repo.write(
        "code/specs/fixtures/ct-compare-warrant-v1/consumers.json",
        b"{}",
    );
    expect_code(
        repo.load("python/ct-compare"),
        "registry",
        "consumer registry",
    );
}

// ---------------------------------------------------------------------------
// Raw digest checks.
// ---------------------------------------------------------------------------

#[test]
fn a_changed_corpus_spec_or_tfv_byte_is_a_digest_failure() {
    for (rel, needle) in [
        (
            "code/specs/fixtures/ct-compare-warrant-v1/corpus.json",
            "corpus_sha256",
        ),
        (
            "code/specs/fixtures/ct-compare-warrant-v1/cases.tfv",
            "cases_sha256",
        ),
        ("code/specs/ct-compare.warrant", "spec_sha256"),
    ] {
        let repo = Repo::new();
        let mut bytes = repo.read(rel);
        bytes.push(b'\n');
        repo.write(rel, &bytes);
        for package in PACKAGES {
            expect_code(repo.load(package), "digest", needle);
        }
    }
}

#[test]
fn a_changed_binding_byte_is_a_digest_failure_for_that_lane_only() {
    for package in PACKAGES {
        let repo = Repo::new();
        let rel = format!("code/packages/{package}/evidence.bindings");
        let mut bytes = repo.read(&rel);
        bytes.extend_from_slice(b"# edited\n");
        repo.write(&rel, &bytes);
        expect_code(repo.load(package), "digest", "binding_sha256");
        for other in PACKAGES.iter().filter(|p| **p != package) {
            repo.load(other).expect("the other lanes are unaffected");
        }
    }
}

#[test]
fn a_manifest_row_edit_that_keeps_the_schema_is_caught_by_the_join() {
    let repo = Repo::new();
    let rel = manifest_rel("python/ct-compare");
    let text = String::from_utf8(repo.read(&rel)).unwrap();
    let marker = "\"cases\": 120409";
    assert!(text.contains(marker));
    repo.write(
        &rel,
        text.replacen(marker, "\"cases\": 120408", 1).as_bytes(),
    );
    expect_code(repo.load("python/ct-compare"), "join", "");
}

#[test]
fn a_manifest_that_fails_the_strict_parser_is_refused() {
    let repo = Repo::new();
    let rel = manifest_rel("typescript/ct-compare");
    // A duplicate key is rejected by the existing duplicate-key-rejecting parser.
    repo.edit_text(
        &rel,
        "\"faulted\": false,",
        "\"faulted\": false,\n  \"faulted\": false,",
    );
    expect_code(repo.load("typescript/ct-compare"), "manifest", "");
}

// ---------------------------------------------------------------------------
// The labels sidecar and its digest.
// ---------------------------------------------------------------------------

fn sidecar_digest(package: &str) -> String {
    let bytes = fs::read(real_root().join(labels_rel(package))).unwrap();
    parse_domain_labels(&bytes)
        .expect("checked-in sidecar parses")
        .manifest_sha256
}

#[test]
fn the_labels_digest_reproduces_each_runner_written_value() {
    // The three runners wrote `manifest_sha256` with their own canonical
    // writers; agreeing with all three is the cross-language check.
    for package in PACKAGES {
        let manifest = fs::read(real_root().join(manifest_rel(package))).unwrap();
        assert_eq!(
            labels_manifest_digest(&manifest).unwrap(),
            sidecar_digest(package),
            "{package}"
        );
    }
}

#[test]
fn the_labels_digest_ignores_the_toolchain_version_but_not_its_name() {
    let manifest = fs::read(real_root().join(manifest_rel("python/ct-compare"))).unwrap();
    let base = labels_manifest_digest(&manifest).unwrap();
    let (version, old_version, new_version) = mutate_toolchain_field(&manifest, "version");
    assert_ne!(old_version, new_version);
    assert_eq!(
        toolchain_field(&version, "name"),
        toolchain_field(&manifest, "name")
    );
    assert_eq!(labels_manifest_digest(&version).unwrap(), base);
    let (name, old_name, new_name) = mutate_toolchain_field(&manifest, "name");
    assert_ne!(old_name, new_name);
    assert_eq!(
        toolchain_field(&name, "version"),
        toolchain_field(&manifest, "version")
    );
    assert_ne!(labels_manifest_digest(&name).unwrap(), base);
    let source = fs::read(real_root().join(manifest_rel("python/ct-compare"))).unwrap();
    let source = String::from_utf8(source).unwrap();

    // Exercise both observed manifest versions and a third synthetic value.
    // Each case must really change only toolchain.version.
    for (source_version, replacement) in [
        ("3.12.14", "0.0.1"),
        ("3.13.18", "0.0.1"),
        ("9.9.9", "0.0.1"),
    ] {
        let mut fixture = JsonValue::parse(&source).unwrap();
        *toolchain_version_mut(&mut fixture) = source_version.to_owned();
        let fixture = fixture.to_pretty_string(2);
        let before = JsonValue::parse(&fixture).unwrap();
        assert_eq!(toolchain_version(&before), source_version);
        let unchanged_fields = without_toolchain_version(&before);
        let changed = replace_toolchain_version(&fixture, replacement);
        let after = JsonValue::parse(&changed).unwrap();
        assert_eq!(toolchain_version(&after), replacement);
        assert_eq!(without_toolchain_version(&after), unchanged_fields);
        let digest = labels_manifest_digest(fixture.as_bytes()).unwrap();
        assert_eq!(labels_manifest_digest(changed.as_bytes()).unwrap(), digest);
    }

    let name = source.replacen("\"name\": \"python\"", "\"name\": \"cpython\"", 1);
    assert_ne!(name, source);
    let base = labels_manifest_digest(source.as_bytes()).unwrap();
    assert_ne!(labels_manifest_digest(name.as_bytes()).unwrap(), base);
}

#[test]
fn a_different_toolchain_version_still_loads_but_a_different_name_does_not() {
    let repo = Repo::new();
    let rel = manifest_rel("python/ct-compare");
    let original = repo.read(&rel);
    let (version, old_version, new_version) = mutate_toolchain_field(&original, "version");
    assert_ne!(old_version, new_version);
    assert_eq!(
        toolchain_field(&version, "name"),
        toolchain_field(&original, "name")
    );
    repo.write(&rel, &version);
    let original = String::from_utf8(repo.read(&rel)).unwrap();
    let current = toolchain_version(&JsonValue::parse(&original).unwrap()).to_owned();
    let replacement = if current == "9.9.9" { "8.8.8" } else { "9.9.9" };
    let changed = replace_toolchain_version(&original, replacement);
    repo.write(&rel, changed.as_bytes());
    repo.load("python/ct-compare")
        .expect("toolchain.version is not evidence");
    let updated = repo.read(&rel);
    let (name, old_name, new_name) = mutate_toolchain_field(&updated, "name");
    assert_ne!(old_name, new_name);
    assert_eq!(
        toolchain_field(&name, "version"),
        toolchain_field(&updated, "version")
    );
    repo.write(&rel, &name);
    expect_code(repo.load("python/ct-compare"), "labels", "manifest_sha256");
}

#[test]
fn the_canonical_writer_follows_the_conformance_profile() {
    let value = JsonValue::parse(
        "{\"b\":[],\"a\":{},\"\u{e9}\":\"\u{1f600}\\u007f\\u0001\\\"\\\\\\/\\n\",\"n\":[1,20]}",
    )
    .unwrap();
    assert_eq!(
        canonical_json(&value),
        "{\n  \"a\": {},\n  \"b\": [],\n  \"n\": [\n    1,\n    20\n  ],\n  \
         \"\\u00e9\": \"\\ud83d\\ude00\\u007f\\u0001\\\"\\\\/\\n\"\n}\n"
    );
}

#[test]
fn sidecar_tampering_is_refused() {
    let cases: [(&str, &str, &str); 6] = [
        // A label stronger than the descriptors allow.
        ("\"label\": \"bounded-set\"", "\"label\": \"full\"", "label"),
        // A stale binding digest.
        (
            "\"manifest_sha256\": \"",
            "\"manifest_sha256\": \"0",
            "manifest_sha256",
        ),
        // A case count that no longer matches the manifest row.
        ("\"cases\": 120409", "\"cases\": 120408", "cases"),
        // A different package identity.
        (
            "\"package\": \"python/ct-compare\"",
            "\"package\": \"python/other\"",
            "package",
        ),
        // A different schema.
        (
            "warrant-lane-domain-labels-v1",
            "warrant-lane-domain-labels-v2",
            "schema",
        ),
        // An unknown descriptor cannot be labelled.
        (
            "\"domain\": \"u64_edge\"",
            "\"domain\": \"u64_any\"",
            "descriptor",
        ),
    ];
    for (from, to, needle) in cases {
        let repo = Repo::new();
        repo.edit_text(&labels_rel("python/ct-compare"), from, to);
        expect_code(repo.load("python/ct-compare"), "labels", needle);
    }
}

#[test]
fn a_sidecar_with_an_extra_key_or_a_missing_file_is_refused() {
    let repo = Repo::new();
    repo.edit_text(
        &labels_rel("go/ct-compare"),
        "\"schema\": \"warrant-lane-domain-labels-v1\"",
        "\"schema\": \"warrant-lane-domain-labels-v1\",\n  \"extra\": 1",
    );
    expect_code(repo.load("go/ct-compare"), "labels", "closed schema");
    let repo = Repo::new();
    fs::remove_file(repo.root.join(labels_rel("go/ct-compare"))).unwrap();
    expect_code(repo.load("go/ct-compare"), "io", "domain-labels.json");
}

#[test]
fn the_cases_by_label_total_must_be_the_sum_of_the_suites() {
    let repo = Repo::new();
    repo.edit_text(
        &labels_rel("python/ct-compare"),
        "\"full\": 65537",
        "\"full\": 65536",
    );
    expect_code(repo.load("python/ct-compare"), "labels", "cases_by_label");
}

// ---------------------------------------------------------------------------
// Static readiness.
// ---------------------------------------------------------------------------

#[test]
fn the_runner_identity_is_checked() {
    let repo = Repo::new();
    repo.edit_text(
        &manifest_rel("go/ct-compare"),
        "\"name\": \"warrant-corpus\"",
        "\"name\": \"home-made\"",
    );
    expect_code(
        repo.load("go/ct-compare"),
        "runner-identity",
        "warrant-corpus",
    );
}

#[test]
fn each_build_file_must_route_the_manifest_and_the_sabotage_step() {
    for (rel, from, needle) in [
        (
            "code/packages/python/ct-compare/BUILD",
            "evidence/test-manifest.json",
            "test-manifest",
        ),
        (
            "code/packages/go/ct-compare/BUILD_windows",
            "sabotage",
            "sabotage",
        ),
    ] {
        let repo = Repo::new();
        let text = String::from_utf8(repo.read(rel)).unwrap();
        repo.write(rel, text.replace(from, "removed").as_bytes());
        let package = if rel.contains("/python/") {
            "python/ct-compare"
        } else {
            "go/ct-compare"
        };
        expect_code(repo.load(package), "build-routing", needle);
    }
}

#[test]
fn a_missing_registered_file_is_refused() {
    for rel in [
        "code/packages/typescript/ct-compare/tests/warrant-evidence.ts",
        "code/packages/typescript/ct-compare/evidence.bindings",
        "code/packages/typescript/ct-compare/BUILD_windows",
        "code/packages/typescript/ct-compare/evidence/test-manifest.json",
    ] {
        let repo = Repo::new();
        fs::remove_file(repo.root.join(rel)).unwrap();
        expect_code(repo.load("typescript/ct-compare"), "io", rel);
    }
}

// ---------------------------------------------------------------------------
// Bounded, contained reads.
// ---------------------------------------------------------------------------

#[test]
fn reads_are_bounded_before_the_bytes_are_used() {
    let repo = Repo::new();
    let rel = "code/packages/python/ct-compare/BUILD";
    let size = repo.read(rel).len() as u64;
    assert_eq!(
        read_repo_file(&repo.root, rel, size).unwrap().len() as u64,
        size
    );
    expect_code(
        read_repo_file(&repo.root, rel, size - 1),
        "too-large",
        "limit",
    );
    // The real manifest cap: one byte over 16 MiB is refused on size alone.
    let big = vec![b' '; 16 * 1024 * 1024 + 1];
    repo.write(&manifest_rel("python/ct-compare"), &big);
    expect_code(
        repo.load("python/ct-compare"),
        "too-large",
        "test-manifest.json",
    );
}

#[test]
fn paths_that_could_leave_the_repository_are_refused_before_any_io() {
    let repo = Repo::new();
    for bad in [
        "../outside.txt",
        "code/../../outside.txt",
        "/etc/passwd",
        "code\\packages",
        "C:/Windows/win.ini",
        "//server/share/x",
        "code//packages",
        "code/./packages",
        "",
        "code/packages/caf\u{e9}",
    ] {
        expect_code(read_repo_file(&repo.root, bad, 1024), "path", "");
    }
}

#[test]
fn a_directory_is_not_a_regular_file() {
    let repo = Repo::new();
    expect_code(
        read_repo_file(&repo.root, "code/packages", 1024),
        "not-regular",
        "regular file",
    );
}

#[cfg(unix)]
#[test]
fn a_symlink_file_or_directory_component_is_refused() {
    use std::os::unix::fs::symlink;

    let repo = Repo::new();
    let outside = repo.root.join("outside.json");
    fs::write(&outside, b"{}").unwrap();

    // The manifest itself is a link to a file outside the package.
    let rel = manifest_rel("go/ct-compare");
    fs::remove_file(repo.root.join(&rel)).unwrap();
    symlink(&outside, repo.root.join(&rel)).unwrap();
    expect_code(repo.load("go/ct-compare"), "symlink", "test-manifest.json");

    // A directory component is a link: `evidence/` points elsewhere.
    let repo = Repo::new();
    let evidence = repo.root.join("code/packages/python/ct-compare/evidence");
    let moved = repo.root.join("moved-evidence");
    fs::rename(&evidence, &moved).unwrap();
    symlink(&moved, &evidence).unwrap();
    expect_code(repo.load("python/ct-compare"), "symlink", "evidence");

    // A link in the middle of a registered path, read directly.
    expect_code(
        read_repo_file(
            &repo.root,
            "code/packages/python/ct-compare/evidence/test-manifest.json",
            1 << 20,
        ),
        "symlink",
        "evidence",
    );

    // The repository root itself may be reached through a link: it is trusted.
    let alias = std::env::temp_dir().join(format!("wd004b1-alias-{}", std::process::id()));
    let _ = fs::remove_file(&alias);
    let clean = Repo::new();
    symlink(&clean.root, &alias).unwrap();
    let result = load_lane(&alias, "go/ct-compare");
    let _ = fs::remove_file(&alias);
    result.expect("a symlinked repository root is trusted");
}

// ---------------------------------------------------------------------------
// Lexical containment (the lane runners' shared rule).
// ---------------------------------------------------------------------------

fn inside(flavor: PathFlavor, root: &str, child: &str) -> (bool, bool) {
    let c = lexical_containment(flavor, root, child);
    (c.inside, c.same)
}

#[test]
fn posix_containment_compares_whole_components() {
    use PathFlavor::Posix;
    assert_eq!(inside(Posix, "/r", "/r/a/b"), (true, false));
    assert_eq!(inside(Posix, "/r", "/r"), (true, true));
    assert_eq!(inside(Posix, "/r", "/r/"), (true, true));
    assert_eq!(inside(Posix, "/r", "/rr"), (false, false));
    assert_eq!(inside(Posix, "/r", "/r/.."), (false, false));
    assert_eq!(inside(Posix, "/r", "/r/..foo"), (true, false));
    assert_eq!(inside(Posix, "/r", "/r/a/../b"), (true, false));
    assert_eq!(inside(Posix, "/r", "/r/a/../../x"), (false, false));
    assert_eq!(inside(Posix, "/", "/anything"), (true, false));
    // A `..` at the root stays at the root.
    assert_eq!(inside(Posix, "/", "/../.."), (true, true));
    // Case-sensitive; a backslash is an ordinary character.
    assert_eq!(inside(Posix, "/r", "/R/a"), (false, false));
    assert_eq!(inside(Posix, "/r", "/r\\a"), (false, false));
    // Not absolute: never inside.
    assert_eq!(inside(Posix, "/r", "r/a"), (false, false));
    assert_eq!(inside(Posix, "r", "/r/a"), (false, false));
}

#[test]
fn posix_double_leading_slash_is_implementation_defined_so_never_inside() {
    use PathFlavor::Posix;
    assert_eq!(inside(Posix, "/r", "//r/a"), (false, false));
    assert_eq!(inside(Posix, "//r", "//r/a"), (false, false));
    assert_eq!(inside(Posix, "/r", "///r/a"), (true, false));
    assert_eq!(inside(Posix, "///r", "/r/a"), (true, false));
    // `//` inside a path is an ordinary separator.
    assert_eq!(inside(Posix, "/r", "/r//a"), (true, false));
}

#[test]
fn win32_containment_has_no_cross_drive_or_device_escape() {
    use PathFlavor::Win32;
    assert_eq!(inside(Win32, "C:\\r", "C:\\r\\a"), (true, false));
    assert_eq!(inside(Win32, "C:\\r", "c:/R/A"), (true, false));
    assert_eq!(inside(Win32, "C:\\r", "C:\\r"), (true, true));
    // `path.relative` returns an absolute path across drives: never inside.
    assert_eq!(inside(Win32, "C:\\r", "D:\\r\\a"), (false, false));
    assert_eq!(inside(Win32, "C:\\r", "C:\\rr"), (false, false));
    assert_eq!(inside(Win32, "C:\\r", "C:\\r\\.."), (false, false));
    assert_eq!(inside(Win32, "C:\\r", "C:\\r\\..foo"), (true, false));
    // Drive-relative and rootless paths are not absolute.
    assert_eq!(inside(Win32, "C:\\r", "C:r\\a"), (false, false));
    assert_eq!(inside(Win32, "C:\\r", "r\\a"), (false, false));
    // UNC shares compare server and share case-insensitively.
    assert_eq!(
        inside(Win32, "\\\\S\\share\\r", "\\\\s\\SHARE\\r\\a"),
        (true, false)
    );
    assert_eq!(
        inside(Win32, "\\\\s\\share\\r", "\\\\s\\other\\r\\a"),
        (false, false)
    );
    assert_eq!(inside(Win32, "\\\\s\\share\\r", "C:\\r\\a"), (false, false));
}

#[test]
fn win32_device_paths_are_never_inside_whatever_the_separators() {
    use PathFlavor::Win32;
    for device in [
        "\\\\?\\C:\\r\\a",
        "\\\\.\\C:\\r\\a",
        "\\/?\\C:\\r\\a",
        "/\\?/C:/r/a",
        "\\\\?/C:\\r\\a",
        "\\\\?\\UNC\\server\\share\\r\\a",
    ] {
        assert_eq!(inside(Win32, "C:\\r", device), (false, false), "{device}");
        assert_eq!(
            inside(Win32, device, "C:\\r\\a"),
            (false, false),
            "{device}"
        );
        assert_eq!(inside(Win32, device, device), (false, false), "{device}");
    }
}

#[test]
fn the_host_flavour_is_what_production_uses() {
    let expected = if cfg!(windows) {
        PathFlavor::Win32
    } else {
        PathFlavor::Posix
    };
    assert_eq!(PathFlavor::host(), expected);
}

// ---------------------------------------------------------------------------
// Security-review follow-ups: overflow, strict integer tokens, reserved
// names, the spec-pinned readiness list, more negative cases, and the shared
// containment fixture.
// ---------------------------------------------------------------------------

/// A sidecar with `suites` suites of `cases` cases each, all `full` over `bool`.
fn synthetic_sidecar(suites: usize, cases: u64, label: &str, binders: &[(&str, &str)]) -> Vec<u8> {
    let binders_json: Vec<String> = binders
        .iter()
        .map(|(domain, l)| format!("{{\"name\":\"x\",\"domain\":\"{domain}\",\"label\":\"{l}\"}}"))
        .collect();
    // Declared total: the true sum, capped at the loader's 2^53 count bound.
    let declared = (suites as u128 * cases as u128).min(1 << 53);
    let rows: Vec<String> = (0..suites)
        .map(|i| {
            format!(
                "{{\"id\":\"s{i:06}\",\"label\":\"{label}\",\"domain\":\"d\",\"cases\":{cases},\"binders\":[{}]}}",
                binders_json.join(",")
            )
        })
        .collect();
    format!(
        "{{\"schema\":\"warrant-lane-domain-labels-v1\",\"package\":\"p/q\",\"module\":\"m\",\
         \"manifest_sha256\":\"{}\",\"note\":\"n\",\"cases_by_label\":{{\"{label}\":{declared}}},\"suites\":[{}]}}",
        "0".repeat(64),
        rows.join(",")
    )
    .into_bytes()
}

#[test]
fn a_hostile_sidecar_cannot_overflow_the_case_sum() {
    // 2,100 suites at 2^53 cases sum past u64::MAX; this must be a clean
    // refusal, not a debug panic or a release wrap.
    let bytes = synthetic_sidecar(2_100, 1 << 53, "full", &[("bool", "full")]);
    expect_code(parse_domain_labels(&bytes), "labels", "overflow");
}

#[test]
fn the_sidecar_is_parsed_with_the_strict_integer_rules_of_the_manifest() {
    for bad in ["65537.0", "6.5537e4", "065537", "-0"] {
        let repo = Repo::new();
        repo.edit_text(
            &labels_rel("python/ct-compare"),
            "\"full\": 65537",
            &format!("\"full\": {bad}"),
        );
        expect_code(repo.load("python/ct-compare"), "labels", "integer");
    }
}

#[test]
fn windows_reserved_device_names_and_trailing_dots_are_refused() {
    let repo = Repo::new();
    for bad in [
        "code/CON",
        "code/nul.txt",
        "code/Aux.tar.gz",
        "code/prn",
        "code/com1",
        "code/LPT9.log",
        "code/packages/COM5.json",
        "code/trailing.",
    ] {
        expect_code(read_repo_file(&repo.root, bad, 1024), "path", "");
    }
    // Names that merely contain or extend a reserved word stay legal.
    for ok in [
        "code/console",
        "code/com10",
        "code/nullable.txt",
        "code/auxiliary",
    ] {
        let error = read_repo_file(&repo.root, ok, 1024).unwrap_err();
        assert_eq!(error.code, "io", "{ok}: {error}");
    }
}

#[test]
fn the_readiness_list_is_pinned_to_the_spec_table_in_order() {
    let spec =
        fs::read_to_string(real_root().join("code/specs/VER04i-polyglot-warrant-evidence.md"))
            .unwrap();
    let start = spec
        .find("**Static readiness checks (the whole list")
        .expect("spec section");
    let names: Vec<String> = spec[start..]
        .lines()
        .skip_while(|l| !l.starts_with("| Name"))
        .skip(2)
        .take_while(|l| l.starts_with('|'))
        .map(|l| l.split('`').nth(1).expect("backticked name").to_owned())
        .collect();
    let code: Vec<String> = READINESS_CHECKS.iter().map(|s| s.to_string()).collect();
    assert_eq!(names, code);
}

#[test]
fn more_manifest_and_sidecar_identity_failures_are_refused() {
    // runner.lane differing from the manifest lane.
    let repo = Repo::new();
    repo.edit_text(
        &manifest_rel("go/ct-compare"),
        "\"lane\": \"go\",\n    \"name\"",
        "\"lane\": \"python\",\n    \"name\"",
    );
    expect_code(repo.load("go/ct-compare"), "manifest", "runner lane");
    // The sidecar's module.
    let repo = Repo::new();
    repo.edit_text(
        &labels_rel("go/ct-compare"),
        "\"module\": \"ct_compare\"",
        "\"module\": \"other\"",
    );
    expect_code(repo.load("go/ct-compare"), "labels", "module");
    // A suite id that the manifest does not have (still sorted and unique).
    let repo = Repo::new();
    repo.edit_text(
        &labels_rel("go/ct-compare"),
        "warrant/ct_compare/exhaustive/select_rejects_mismatch",
        "warrant/ct_compare/exhaustive/zz_select_rejects_mismatch",
    );
    expect_code(repo.load("go/ct-compare"), "labels", "suites differ");
    // A non-UTF-8 BUILD file.
    let repo = Repo::new();
    repo.write("code/packages/go/ct-compare/BUILD", &[0xff, 0xfe, b'\n']);
    expect_code(repo.load("go/ct-compare"), "build-routing", "UTF-8");
}

#[test]
fn a_suite_is_as_weak_as_its_weakest_binder() {
    let mixed = [("bool", "full"), ("bytes_d1", "bounded-set")];
    let bytes = synthetic_sidecar(1, 5, "full", &mixed);
    expect_code(parse_domain_labels(&bytes), "labels", "weakest");
    let ok = synthetic_sidecar(1, 5, "bounded-set", &mixed);
    parse_domain_labels(&ok).expect("the weakest binder's label is accepted");
}

#[test]
fn the_shared_containment_fixture_passes_in_both_flavours_on_any_host() {
    let text = fs::read_to_string(
        real_root().join("code/specs/fixtures/warrant-corpus-conformance-v1/containment.json"),
    )
    .unwrap();
    let doc = JsonValue::parse(&text).unwrap();
    let cases = doc.get("cases").and_then(JsonValue::as_array).unwrap();
    assert_eq!(cases.len(), 141, "a case added to the fixture must be run");
    for case in cases {
        let id = case.get("id").and_then(JsonValue::as_str).unwrap();
        let flavor = match case.get("flavor").and_then(JsonValue::as_str).unwrap() {
            "posix" => PathFlavor::Posix,
            "win32" => PathFlavor::Win32,
            other => panic!("{id}: unknown flavor {other}"),
        };
        let root = case.get("root").and_then(JsonValue::as_str).unwrap();
        let child = case.get("child").and_then(JsonValue::as_str).unwrap();
        let expect = case.get("expect").unwrap();
        let want = (
            expect.get("inside").and_then(JsonValue::as_bool).unwrap(),
            expect.get("same").and_then(JsonValue::as_bool).unwrap(),
        );
        assert_eq!(
            inside(flavor, root, child),
            want,
            "{id}: {root:?} vs {child:?}"
        );
    }
}

#[test]
fn win32_refuses_reserved_names_and_folds_ascii_only() {
    use PathFlavor::{Posix, Win32};
    let root = r"D:\repo";
    for name in [
        "CON",
        "con",
        "CON.txt",
        "NUL.",
        "nul ",
        "COM1",
        "com9.log",
        "LPT1",
        "com1.tar.gz",
        "x.",
        "CON .txt",
        "NUL  .tar",
        "CON:stream",
        "CON:",
        "nul::$DATA",
        "file.txt:NUL",
        "COM\u{b9}",
        "LPT\u{b2}.txt",
        "com\u{b3}",
        "CONIN$",
        "conout$",
        "CONOUT$.log",
    ] {
        let child = format!(r"{root}\{name}");
        assert_eq!(inside(Win32, root, &child), (false, false), "{name}");
    }
    assert_eq!(inside(Win32, root, r"D:\repo\AUX\x"), (false, false));
    assert_eq!(inside(Win32, root, "D:/repo/AUX/"), (false, false));
    for name in [
        "console.txt",
        "COM10",
        "LPT0",
        "COM0",
        "CONx",
        "xCON",
        ".hidden",
        "a.CON.b",
        "CONsole",
        "CLOCK$",
        "\u{ff23}\u{ff2f}\u{ff2e}",
        "CONIN$x",
        "COM\u{2074}",
        "a$b",
    ] {
        let child = format!(r"{root}\{name}");
        assert_eq!(inside(Win32, root, &child), (true, false), "{name}");
    }
    // Reserved names are a win32 rule only; posix keeps them as ordinary names.
    assert_eq!(inside(Posix, "/repo", "/repo/NUL"), (true, false));
    assert_eq!(inside(Posix, "/repo", "/repo/CON:stream"), (true, false));
    // ASCII folds, everything else is exact.
    assert_eq!(inside(Win32, r"D:\Repo", r"d:\rEPO\x"), (true, false));
    for (a, b) in [
        ("\u{17f}", "s"),
        ("s", "\u{17f}"),
        ("\u{212a}", "k"),
        ("k", "\u{212a}"),
        ("\u{130}", "i"),
        ("i", "\u{130}"),
        ("\u{3a3}", "\u{3c3}"),
        ("\u{3c3}", "\u{3c2}"),
        ("\u{3a3}", "\u{3c2}"),
    ] {
        let (r, c) = (format!(r"D:\{a}"), format!(r"D:\{b}\x"));
        assert_eq!(inside(Win32, &r, &c), (false, false), "{a:?} vs {b:?}");
    }
    assert_eq!(
        inside(Win32, "D:\\\u{17f}", "D:\\\u{17f}\\x"),
        (true, false)
    );
    assert_eq!(
        inside(
            Win32,
            "\\\\\u{17f}erver\\share\\r",
            "\\\\server\\share\\r\\x"
        ),
        (false, false)
    );
}

// ---------------------------------------------------------------------------
// WD-004b2: `source_sha256` and `runner.src_sha256` are recomputed.
// ---------------------------------------------------------------------------

/// A production file that every lane's rule selects, under the lane's source root.
fn production_file(package: &str) -> String {
    let lane = package.split('/').next().unwrap();
    let ext = match lane {
        "python" => "py",
        "typescript" => "ts",
        _ => "go",
    };
    format!("{}/zz_added.{ext}", lane_source_rel(package))
}

#[test]
fn the_readiness_list_has_ten_checks_and_the_unclaimed_list_three() {
    assert_eq!(READINESS_CHECKS.len(), 10);
    assert_eq!(
        &READINESS_CHECKS[8..],
        &["source-fresh", "runner-source-fresh"]
    );
    assert_eq!(
        UNCLAIMED,
        [
            "toolchain authenticity",
            "build execution",
            "sandbox",
            "go.mod go directive version",
            "contents of directories the Go tool ignores",
        ]
    );
}

#[test]
fn the_checked_in_digests_are_reproduced_from_the_tree() {
    // The three runners (Python, TypeScript, Go) wrote these values; the Rust
    // loader reproduces them from the files, so the framing and the per-lane
    // rules agree across four implementations.
    for package in PACKAGES {
        let lane = package.split('/').next().unwrap();
        let loaded = load_lane(&real_root(), package).unwrap();
        let source = source_tree_digest(
            &real_root(),
            &lane_source_rel(package),
            lane,
            SourceKind::Production,
            loaded.manifest.pycache_isolated,
        )
        .unwrap();
        assert_eq!(source, loaded.manifest.source_sha256, "{package} source");
        let runner = source_tree_digest(
            &real_root(),
            runner_root(lane).unwrap(),
            lane,
            SourceKind::Runner,
            loaded.manifest.pycache_isolated,
        )
        .unwrap();
        assert_eq!(
            runner, loaded.manifest.runner_src_sha256,
            "{package} runner"
        );
        assert!(loaded.readiness.passed.contains(&"source-fresh"));
        assert!(loaded.readiness.passed.contains(&"runner-source-fresh"));
    }
}

#[test]
fn an_edited_production_file_is_stale_source_for_that_lane_only() {
    for package in PACKAGES {
        let repo = Repo::new();
        let extra = production_file(package);
        repo.write(&extra, b"added\n");
        expect_code(repo.load(package), "stale-source", "source_sha256");
        for other in PACKAGES.iter().filter(|p| **p != package) {
            repo.load(other)
                .expect("an edit in one lane leaves the others loading");
        }
        // Removing it restores the load: the digest is a function of the tree.
        fs::remove_file(repo.root.join(&extra)).unwrap();
        repo.load(package).expect("the original tree loads");
    }
}

#[test]
fn a_changed_byte_of_an_existing_production_file_is_stale_source() {
    let repo = Repo::new();
    let rel = format!("{}/__init__.py", lane_source_rel("python/ct-compare"));
    let mut bytes = repo.read(&rel);
    bytes.push(b'\n');
    repo.write(&rel, &bytes);
    expect_code(
        repo.load("python/ct-compare"),
        "stale-source",
        "source_sha256",
    );
}

#[test]
fn files_the_rule_skips_by_directory_or_name_do_not_change_the_digest() {
    let python = lane_source_rel("python/ct-compare");
    let ts = lane_source_rel("typescript/ct-compare");
    let go = lane_source_rel("go/ct-compare");
    let repo = Repo::new();
    let ignored = [
        // Directories the Go rule skips (not descended); vendor, dist and node_modules
        // are refused instead (see the uncovered-source probes).
        format!("{go}/testdata/a.go"),
        format!("{go}/_scratch/a.go"),
        format!("{go}/.hidden/a.go"),
        // The spec-listed ignore set: tests and documentation.
        format!("{ts}/index.test.ts"),
        format!("{go}/zz_test.go"),
        format!("{python}/README.md"),
        format!("{python}/changelog.md"),
        format!("{ts}/LICENSE"),
        format!("{python}/.DS_Store"),
    ];
    for rel in &ignored {
        let path = repo.root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"not production source\n").unwrap();
    }
    // An empty `__pycache__` holds nothing the interpreter could load.
    fs::create_dir_all(repo.root.join(&python).join("__pycache__")).unwrap();
    for package in PACKAGES {
        repo.load(package)
            .unwrap_or_else(|e| panic!("{package}: {e}"));
    }
    // ... and the rules select what they should: each of these changes the digest.
    for rel in [
        format!("{python}/py.typed"),
        format!("{python}/zz.pyi"),
        format!("{python}/sub/zz.py"),
        format!("{ts}/sub/zz.ts"),
        format!("{go}/sub/zz.go"),
    ] {
        let repo = Repo::new();
        let path = repo.root.join(&rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"x\n").unwrap();
        let package = if rel.starts_with(&python) {
            "python/ct-compare"
        } else if rel.starts_with(&ts) {
            "typescript/ct-compare"
        } else {
            "go/ct-compare"
        };
        expect_code(repo.load(package), "stale-source", "source_sha256");
    }
}

#[test]
fn a_file_in_the_source_root_that_no_rule_digests_fails_source_fresh() {
    let python = lane_source_rel("python/ct-compare");
    let ts = lane_source_rel("typescript/ct-compare");
    let go = lane_source_rel("go/ct-compare");
    let runner_py = runner_root("python").unwrap();
    let probes: Vec<(&str, String, &str)> = vec![
        (
            "python/ct-compare",
            format!("{python}/native.so"),
            "native.so",
        ),
        ("python/ct-compare", format!("{python}/EVIL.PY"), "EVIL.PY"),
        (
            "python/ct-compare",
            format!("{python}/data.json"),
            "data.json",
        ),
        (
            "python/ct-compare",
            format!("{python}/sub/notes.txt"),
            "notes.txt",
        ),
        (
            "python/ct-compare",
            format!("{runner_py}/blob.so"),
            "blob.so",
        ),
        (
            "typescript/ct-compare",
            format!("{ts}/addon.node"),
            "addon.node",
        ),
        ("typescript/ct-compare", format!("{ts}/lib.JS"), "lib.JS"),
        ("go/ct-compare", format!("{go}/asm_amd64.s"), "asm_amd64.s"),
        ("go/ct-compare", format!("{go}/blob.syso"), "blob.syso"),
        ("go/ct-compare", format!("{go}/shim.c"), "shim.c"),
        // A nested go.mod is a new module.
        ("go/ct-compare", format!("{go}/cmd/go.mod"), "go.mod"),
        ("go/ct-compare", format!("{go}/Evil.GO"), "Evil.GO"),
        // A go.sum would mean external dependencies no digest covers.
        ("go/ct-compare", format!("{go}/go.sum"), "go.sum"),
        // vendor/ and the TypeScript output and module directories are refused,
        // not skipped, in the source root and the runner root.
        ("go/ct-compare", format!("{go}/vendor/a.go"), "vendor"),
        (
            "go/ct-compare",
            format!("{}/vendor/a.go", runner_root("go").unwrap()),
            "vendor",
        ),
        (
            "typescript/ct-compare",
            format!("{ts}/node_modules/a.ts"),
            "node_modules",
        ),
        ("typescript/ct-compare", format!("{ts}/dist/a.ts"), "dist"),
        (
            "typescript/ct-compare",
            format!("{}/node_modules/a.ts", runner_root("typescript").unwrap()),
            "node_modules",
        ),
    ];
    for (package, rel, name) in probes {
        let repo = Repo::new();
        let path = repo.root.join(&rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"x").unwrap();
        expect_code(repo.load(package), "uncovered-source", name);
    }
    // The checked-in root go.mod is pinned (below) and still loads.
    assert!(real_root().join(format!("{go}/go.mod")).is_file());
    load_lane(&real_root(), "go/ct-compare").unwrap();
}

/// A pyc header: magic, then the PEP 552 flags word, then (for flags 0) mtime
/// and size or (for flags 1..3) an 8-byte source hash.
fn pyc(flags: u32) -> Vec<u8> {
    let mut bytes = vec![0xcb, 0x0d, 0x0d, 0x0a];
    bytes.extend_from_slice(&flags.to_le_bytes());
    bytes.extend_from_slice(&[0; 8]);
    bytes
}

#[test]
fn a_python_manifest_records_the_isolated_cache_and_the_others_do_not() {
    for package in PACKAGES {
        let loaded = load_lane(&real_root(), package).unwrap();
        assert_eq!(
            loaded.manifest.pycache_isolated,
            package.starts_with("python/"),
            "{package}"
        );
    }
}

#[test]
fn a_cache_already_in_the_tree_does_not_change_the_verdict() {
    // Order independence: the Python lane runs under a private bytecode cache
    // (sys.pycache_prefix), so whatever __pycache__ the checkout holds, including
    // a forged unchecked-hash pyc (PEP 552 flags 1), was never consulted and is
    // not part of the evidence.  The loader ignores it for a manifest that says
    // `pycache_isolated`.
    let python = lane_source_rel("python/ct-compare");
    let runner = runner_root("python").unwrap();
    let baseline = load_lane(&real_root(), "python/ct-compare").unwrap();
    for (root, flags, module) in [
        (python.as_str(), 0, "__init__"),
        (python.as_str(), 1, "__init__"),
        (python.as_str(), 3, "__init__"),
        (runner, 1, "cli"),
        (python.as_str(), 1, "no_such_module"),
    ] {
        let repo = Repo::new();
        let cache = repo.root.join(root).join("__pycache__");
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join(format!("{module}.cpython-312.pyc")), pyc(flags)).unwrap();
        fs::write(cache.join("notes.txt"), b"anything").unwrap();
        let loaded = repo.load("python/ct-compare");
        assert!(loaded.is_ok(), "flags {flags} in {root}: {loaded:?}");
    }
    assert_eq!(baseline.readiness.passed, READINESS_CHECKS.to_vec());
    // Only the Python lane gets this: a TypeScript or Go tree still refuses
    // content in a __pycache__ it never expected (uncovered file).
    let ts = lane_source_rel("typescript/ct-compare");
    let repo = Repo::new();
    let cache = repo.root.join(&ts).join("__pycache__");
    fs::create_dir_all(&cache).unwrap();
    fs::write(cache.join("x.pyc"), pyc(1)).unwrap();
    expect_code(
        repo.load("typescript/ct-compare"),
        "uncovered-source",
        "x.pyc",
    );
}

#[test]
fn without_the_isolation_record_the_python_lane_fails_closed() {
    let rel = manifest_rel("python/ct-compare");
    let repo = Repo::new();
    repo.edit_text(&rel, "  \"pycache_isolated\": true,\n", "");
    expect_code(
        repo.load("python/ct-compare"),
        "manifest",
        "pycache_isolated",
    );
    // A false, a non-boolean and a record on another lane are refused too.
    let repo = Repo::new();
    repo.edit_text(
        &rel,
        "\"pycache_isolated\": true",
        "\"pycache_isolated\": false",
    );
    expect_code(
        repo.load("python/ct-compare"),
        "manifest",
        "pycache_isolated",
    );
    let repo = Repo::new();
    repo.edit_text(
        &rel,
        "\"pycache_isolated\": true",
        "\"pycache_isolated\": \"yes\"",
    );
    expect_code(
        repo.load("python/ct-compare"),
        "manifest",
        "pycache_isolated",
    );
    for package in ["typescript/ct-compare", "go/ct-compare"] {
        let repo = Repo::new();
        repo.edit_text(
            &manifest_rel(package),
            "  \"faulted\": false,\n",
            "  \"faulted\": false,\n  \"pycache_isolated\": true,\n",
        );
        expect_code(repo.load(package), "manifest", "pycache_isolated");
    }
}

#[test]
fn the_go_module_files_are_pinned_exactly() {
    let go_mod = "code/packages/go/ct-compare/go.mod";
    let runner_mod = format!("{}/go.mod", runner_root("go").unwrap());
    let base = "github.com/adhithyan15/coding-adventures/code/packages/go";
    let ct = |from: &str, to: &str, needle: &'static str| {
        (go_mod.to_string(), from.to_string(), to.to_string(), needle)
    };
    let rn = |from: &str, to: &str, needle: &'static str| {
        (runner_mod.clone(), from.to_string(), to.to_string(), needle)
    };
    let probes: Vec<(String, String, String, &str)> = vec![
        // A replace that points the runner module at another directory.
        ct("=> ../warrant-corpus", "=> ../evil", "../warrant-corpus"),
        // An extra replace, require, exclude or toolchain directive.
        ct("\n\n", "\n\nreplace example.com/x => ../x\n", "replace"),
        ct("\n\n", "\n\nrequire example.com/x v1.0.0\n", "require"),
        ct("go 1.26", "go 1.26\ntoolchain go1.99", "toolchain"),
        ct(
            "go 1.26",
            "go 1.26\nexclude example.com/x v1.0.0",
            "exclude",
        ),
        // A block form hides directives from a line parser.
        ct("replace ", "replace (\n\t", "block"),
        // Another module path, or a missing directive.
        ct(
            &format!("module {base}/ct-compare"),
            &format!("module {base}/other"),
            "module path",
        ),
        ct("go 1.26\n", "", "go directive"),
        ct("require ", "// require ", "require"),
        // The runner's own go.mod may declare nothing but its module and go version.
        rn(
            "go 1.26",
            "go 1.26\nreplace example.com/x => ../x",
            "replace",
        ),
        rn(
            "go 1.26",
            "go 1.26\nrequire example.com/x v1.0.0",
            "require",
        ),
    ];
    for (file, from, to, needle) in probes {
        let repo = Repo::new();
        repo.edit_text(&file, &from, &to);
        expect_code(repo.load("go/ct-compare"), "go-mod", needle);
    }
    // An absent root go.mod cannot be pinned.
    let repo = Repo::new();
    fs::remove_file(repo.root.join(go_mod)).unwrap();
    assert!(repo.load("go/ct-compare").is_err());
}

#[test]
fn a_runner_edit_is_stale_runner_for_its_lane_only() {
    let repo = Repo::new();
    let file = format!("{}/zz_runner.py", runner_root("python").unwrap());
    repo.write(&file, b"x = 1\n");
    expect_code(
        repo.load("python/ct-compare"),
        "stale-runner",
        "runner.src_sha256",
    );
    repo.load("typescript/ct-compare").unwrap();
    repo.load("go/ct-compare").unwrap();

    // The Go runner digests its own directory's `*.go` only: a nested file is not
    // part of it, a top-level one is.
    let repo = Repo::new();
    let nested = format!("{}/zz/nested.go", runner_root("go").unwrap());
    let path = repo.root.join(&nested);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, b"package zz\n").unwrap();
    repo.load("go/ct-compare")
        .expect("a nested file is outside the Go runner rule");
    repo.write(
        &format!("{}/zz_added.go", runner_root("go").unwrap()),
        b"package main\n",
    );
    expect_code(
        repo.load("go/ct-compare"),
        "stale-runner",
        "runner.src_sha256",
    );
}

#[test]
fn a_missing_source_or_runner_root_is_refused() {
    let repo = Repo::new();
    fs::remove_dir_all(repo.root.join(lane_source_rel("python/ct-compare"))).unwrap();
    assert_eq!(repo.load("python/ct-compare").unwrap_err().code, "io");

    let repo = Repo::new();
    fs::remove_dir_all(repo.root.join(runner_root("typescript").unwrap())).unwrap();
    assert_eq!(repo.load("typescript/ct-compare").unwrap_err().code, "io");

    // A file where a directory must be.
    let repo = Repo::new();
    let root = repo.root.join(runner_root("typescript").unwrap());
    fs::remove_dir_all(&root).unwrap();
    fs::write(&root, b"file").unwrap();
    assert_eq!(
        repo.load("typescript/ct-compare").unwrap_err().code,
        "not-regular"
    );
}

#[test]
fn a_lane_without_a_source_rule_cannot_be_digested() {
    assert!(runner_root("ruby").is_none());
    expect_code(
        source_tree_digest(
            &real_root(),
            "code/packages/python/ct-compare",
            "ruby",
            SourceKind::Production,
            false,
        ),
        "source-tree",
        "ruby",
    );
}

#[test]
fn the_binding_source_line_is_read_strictly() {
    assert_eq!(binding_source(b"lane go\nsource .\n").unwrap(), ".");
    assert_eq!(
        binding_source(b"# c\nsource   src/pkg_a  \n").unwrap(),
        "src/pkg_a"
    );
    for (bad, why) in [
        (&b"lane go\n"[..], "no source line"),
        (b"source a\nsource b\n", "two source lines"),
        (b"source\n", "empty value"),
        (b"source a b\n", "extra token"),
        (b"source ../x\n", "dotdot"),
        (b"source a/../b\n", "inner dotdot"),
        (b"source /abs\n", "absolute"),
        (b"source a\\b\n", "backslash"),
        (b"source a//b\n", "empty component"),
        (b"source ./a\n", "dot component"),
        (b"source caf\xc3\xa9\n", "non ASCII"),
        (b"source a:b\n", "colon"),
        (b"\xff\n", "not UTF-8"),
    ] {
        let error = binding_source(bad).expect_err(why);
        assert_eq!(error.code, "source-tree", "{why}: {error}");
    }
}

#[test]
fn a_source_tree_cannot_be_too_deep_too_big_or_too_numerous() {
    let python = lane_source_rel("python/ct-compare");

    // Depth 33 under the root.
    let repo = Repo::new();
    let mut deep = repo.root.join(&python);
    for _ in 0..33 {
        deep.push("d");
    }
    fs::create_dir_all(&deep).unwrap();
    expect_code(repo.load("python/ct-compare"), "source-tree", "deeply");

    // One file over the 8 MiB per-file limit.
    let repo = Repo::new();
    repo.write(
        &format!("{python}/big.py"),
        &vec![b'a'; 8 * 1024 * 1024 + 1],
    );
    expect_code(repo.load("python/ct-compare"), "source-tree", "8388608");

    // Exactly the limit is accepted by the walk (the digest then differs).
    let repo = Repo::new();
    repo.write(&format!("{python}/big.py"), &vec![b'a'; 8 * 1024 * 1024]);
    expect_code(
        repo.load("python/ct-compare"),
        "stale-source",
        "source_sha256",
    );

    // More than 4096 selected files.
    let repo = Repo::new();
    let many = repo.root.join(&python).join("many");
    fs::create_dir_all(&many).unwrap();
    for i in 0..4097 {
        fs::write(many.join(format!("f{i}.py")), b"").unwrap();
    }
    expect_code(repo.load("python/ct-compare"), "source-tree", "4096");

    // More than 64 MiB of selected bytes in total.
    let repo = Repo::new();
    let heavy = repo.root.join(&python).join("heavy");
    fs::create_dir_all(&heavy).unwrap();
    for i in 0..9 {
        fs::write(heavy.join(format!("h{i}.py")), vec![b'a'; 8 * 1024 * 1024]).unwrap();
    }
    expect_code(repo.load("python/ct-compare"), "source-tree", "total");
}

#[cfg(unix)]
#[test]
fn a_link_anywhere_in_a_source_tree_is_refused_even_under_a_skipped_name() {
    use std::os::unix::fs::symlink;
    let python = lane_source_rel("python/ct-compare");
    let ts_runner = runner_root("typescript").unwrap();
    let go_runner = runner_root("go").unwrap();
    for (package, parent, name) in [
        // A file link whose name no rule selects.
        ("python/ct-compare", python.clone(), "notes.txt"),
        // A link that takes the name of a directory the rule skips: the link
        // check comes before the skip, as in the runners.
        ("python/ct-compare", python.clone(), "__pycache__"),
        // A directory link in the runner root.
        ("typescript/ct-compare", ts_runner.to_owned(), "linked"),
        // The Go runner digests only the top directory, and still refuses a link
        // there, whatever it is named.
        ("go/ct-compare", go_runner.to_owned(), "elsewhere"),
    ] {
        let repo = Repo::new();
        let outside = repo.root.join("outside");
        fs::create_dir_all(&outside).unwrap();
        let dir = repo.root.join(&parent);
        fs::create_dir_all(&dir).unwrap();
        symlink(&outside, dir.join(name)).unwrap();
        expect_code(repo.load(package), "symlink", name);
    }
}

#[cfg(unix)]
#[test]
fn a_symlinked_source_root_or_ancestor_is_refused() {
    use std::os::unix::fs::symlink;
    // The source root itself.
    let repo = Repo::new();
    let root = repo.root.join(lane_source_rel("python/ct-compare"));
    let moved = repo.root.join("moved-src");
    fs::rename(&root, &moved).unwrap();
    symlink(&moved, &root).unwrap();
    expect_code(
        repo.load("python/ct-compare"),
        "symlink",
        "coding_adventures_ct_compare",
    );

    // An ancestor of the runner root.
    let repo = Repo::new();
    let ancestor = repo.root.join("code/packages/typescript/warrant-corpus");
    let moved = repo.root.join("moved-runner");
    fs::rename(&ancestor, &moved).unwrap();
    symlink(&moved, &ancestor).unwrap();
    expect_code(
        repo.load("typescript/ct-compare"),
        "symlink",
        "warrant-corpus",
    );
}

#[cfg(unix)]
#[test]
fn a_fifo_that_looks_like_source_is_skipped_unopened() {
    use std::process::Command;
    let repo = Repo::new();
    let fifo = repo
        .root
        .join(lane_source_rel("python/ct-compare"))
        .join("pipe.py");
    let made = Command::new("mkfifo").arg(&fifo).status();
    if !matches!(made, Ok(status) if status.success()) {
        eprintln!("mkfifo unavailable; skipping");
        return;
    }
    // Opening it would block forever; the walk must step over it, as the runners
    // do, and the digest is unchanged.
    repo.load("python/ct-compare")
        .expect("a FIFO is not source");
}

#[cfg(unix)]
#[test]
fn a_non_utf8_file_name_is_refused() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    let repo = Repo::new();
    let dir = repo.root.join(lane_source_rel("python/ct-compare"));
    let name = OsString::from_vec(vec![b'b', b'a', b'd', 0xff, b'.', b'p', b'y']);
    if fs::write(dir.join(name), b"x").is_err() {
        return; // a filesystem that cannot hold the name cannot hold the attack
    }
    expect_code(repo.load("python/ct-compare"), "source-tree", "UTF-8");
}

#[test]
fn a_go_workspace_file_anywhere_above_the_lane_is_refused() {
    // `go.work` overrides every go.mod, so it may not exist in the package, the
    // runner, or any directory above either, up to the repository root.  Any
    // entry of that name counts (file, directory), and so does go.work.sum alone.
    let go_pkg = "code/packages/go/ct-compare";
    let runner = runner_root("go").unwrap();
    let places = [
        format!("{go_pkg}/go.work"),
        format!("{runner}/go.work"),
        "code/packages/go/go.work".to_string(),
        "code/packages/go/go.work.sum".to_string(),
        "code/packages/go.work".to_string(),
        "code/go.work".to_string(),
        "go.work".to_string(),
        "go.work.sum".to_string(),
    ];
    for rel in places {
        let repo = Repo::new();
        repo.write_deep(&rel, b"go 1.26\nreplace x => ../evil\n");
        expect_code(repo.load("go/ct-compare"), "go-mod", "go.work");
        // Only the Go lane looks: the other lanes do not run `go`.
        repo.load("python/ct-compare").unwrap();
        repo.load("typescript/ct-compare").unwrap();
    }
    // A directory with that name is still refused.
    let repo = Repo::new();
    fs::create_dir_all(repo.root.join("code/packages/go/go.work")).unwrap();
    expect_code(repo.load("go/ct-compare"), "go-mod", "go.work");
    // The clean case loads, and so does a sibling's unrelated file name.
    let repo = Repo::new();
    repo.write_deep("code/packages/go/go.work.txt", b"not a workspace\n");
    repo.load("go/ct-compare").unwrap();
    load_lane(&real_root(), "go/ct-compare").unwrap();
}

#[test]
fn sourceless_bytecode_outside_a_pycache_is_refused_in_a_python_package() {
    let py = "code/packages/python/ct-compare";
    let probes = [
        format!("{py}/tests/shutil.pyc"),
        format!("{py}/tests/shutil.pyo"),
        format!("{py}/tests/sub/deep/SHUTIL.PYC"),
        format!("{py}/conftest.pyc"),
    ];
    for rel in probes {
        let repo = Repo::new();
        repo.write_deep(&rel, &pyc(0));
        expect_code(
            repo.load("python/ct-compare"),
            "uncovered-source",
            "bytecode",
        );
        // Another lane's package is not scanned for Python bytecode.
        repo.load("typescript/ct-compare").unwrap();
    }
    // In the source root the digest walk refuses it first (same class).
    let repo = Repo::new();
    repo.write_deep(
        &format!("{}/x.pyc", lane_source_rel("python/ct-compare")),
        &pyc(0),
    );
    expect_code(repo.load("python/ct-compare"), "uncovered-source", "x.pyc");
    // Inside a __pycache__ (at any depth, tests/ included) it is neutralised by
    // the private cache prefix, and a build's own .venv is not scanned.
    let repo = Repo::new();
    repo.write_deep(
        &format!("{py}/tests/__pycache__/shutil.cpython-312.pyc"),
        &pyc(1),
    );
    repo.write_deep(&format!("{py}/.venv/lib/stray.pyc"), &pyc(1));
    repo.load("python/ct-compare").unwrap();
    // A pyc below a nested .venv (not the package-root one) is still refused.
    repo.write_deep(&format!("{py}/tests/.venv/stray.pyc"), &pyc(1));
    expect_code(
        repo.load("python/ct-compare"),
        "uncovered-source",
        "stray.pyc",
    );
    // The clean case.
    load_lane(&real_root(), "python/ct-compare").unwrap();
}

#[test]
fn the_runner_package_is_scanned_for_stray_bytecode_too() {
    // WD-004b3: python/warrant-corpus/tests is outside the digested runner root.
    let runner = "code/packages/python/warrant-corpus";
    for rel in [
        format!("{runner}/tests/shutil.pyc"),
        format!("{runner}/tests/shutil.pyo"),
        format!("{runner}/tests/sub/SHUTIL.PYC"),
        format!("{runner}/conftest.pyc"),
    ] {
        let repo = Repo::new();
        repo.write_deep(&rel, &pyc(0));
        expect_code(
            repo.load("python/ct-compare"),
            "uncovered-source",
            "bytecode",
        );
        // Only the Python lane is affected.
        repo.load("typescript/ct-compare").unwrap();
        repo.load("go/ct-compare").unwrap();
    }
    // Neutralised inside __pycache__; the package-root .venv is not scanned.
    let repo = Repo::new();
    repo.write_deep(
        &format!("{runner}/tests/__pycache__/shutil.cpython-312.pyc"),
        &pyc(1),
    );
    repo.write_deep(&format!("{runner}/.venv/lib/stray.pyc"), &pyc(1));
    repo.load("python/ct-compare").unwrap();
    // A nested .venv is still scanned, and a symlink is refused.
    repo.write_deep(&format!("{runner}/tests/.venv/stray.pyc"), &pyc(1));
    expect_code(
        repo.load("python/ct-compare"),
        "uncovered-source",
        "stray.pyc",
    );
    // The missing runner package fails closed (the loader cannot vouch for it).
    let repo = Repo::new();
    fs::remove_dir_all(repo.root.join(runner)).unwrap();
    assert!(repo.load("python/ct-compare").is_err());
}

// ---------------------------------------------------------------------------
// WD-004b2: the repository root arrives from `Path::canonicalize`, which on
// Windows is an extended-length `\\?\D:\...` path.  The rule refuses that as a
// device path, so the loader converts the OS-produced root first.
// ---------------------------------------------------------------------------

#[test]
fn a_canonicalised_windows_root_is_plain_before_the_containment_question() {
    use PathFlavor::{Posix, Win32};
    let verbatim = r"\\?\D:\a\coding-adventures\coding-adventures";
    let rel = "code/specs/fixtures/ct-compare-warrant-v1/consumers.json";
    let joined = |root: &str| format!("{}/{rel}", root.trim_end_matches(['/', '\\']));

    // The bug: the verbatim root is a device path, so the real file looked outside.
    assert_eq!(inside(Win32, verbatim, &joined(verbatim)), (false, false));

    // The fix: the loader's helper yields the plain spelling, and the question passes.
    let plain = plain_root_text(Win32, verbatim);
    assert_eq!(plain, r"D:\a\coding-adventures\coding-adventures");
    assert_eq!(inside(Win32, &plain, &joined(&plain)), (true, false));
    // A trailing separator and a lower-case drive letter are fine too.
    let with_slash = plain_root_text(Win32, r"\\?\d:\a\repo\");
    assert_eq!(
        inside(Win32, &with_slash, &joined(&with_slash)),
        (true, false)
    );

    // UNC verbatim form.
    let unc = plain_root_text(Win32, r"\\?\UNC\server\share\repo");
    assert_eq!(unc, r"\\server\share\repo");
    assert_eq!(inside(Win32, &unc, &joined(&unc)), (true, false));

    // Anything else stays as it was and is still refused.
    for odd in [
        r"\\?\D:\a\..\b",
        r"\\?\D:\a\.\b",
        r"\\?\D:/a/b",
        r"\\?\Volume{1234}\a",
        r"\\.\D:\a",
        r"\\?\D:",
    ] {
        let kept = plain_root_text(Win32, odd);
        assert_eq!(kept, odd, "{odd}");
        assert_eq!(
            inside(Win32, &kept, &joined(&kept)),
            (false, false),
            "{odd}"
        );
    }
    // Already-plain text and the POSIX flavour are untouched.
    assert_eq!(plain_root_text(Win32, r"D:\a\repo"), r"D:\a\repo");
    assert_eq!(plain_root_text(Posix, verbatim), verbatim);

    // Stripping the prefix does not loosen anything: device names and `..`
    // beneath a converted root are still refused.
    assert_eq!(
        inside(Win32, &plain, &format!("{plain}/code/CON.txt")),
        (false, false)
    );
    assert_eq!(
        inside(Win32, &plain, &format!("{plain}/../x")),
        (false, false)
    );
}

#[test]
fn a_verbatim_unc_root_with_no_share_is_still_refused() {
    let plain = plain_root_text(PathFlavor::Win32, r"\\?\UNC\server");
    assert_eq!(plain, r"\\server");
    assert_eq!(
        inside(PathFlavor::Win32, &plain, r"\\server/x"),
        (false, false)
    );
}
