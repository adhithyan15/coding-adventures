//! Shared only by the isolated B1 integration-test binaries. The generated
//! harnesses each install one process-global observer allocator, so each
//! including test target contains one harness and one runner.

use std::path::{Path, PathBuf};

use coding_adventures_test_bootstrap::run::{Options, Outcome, Suite, Summary};

pub struct Run {
    pub summary: Summary,
    pub outcomes: Vec<Outcome>,
    pub manifest: String,
    pub manifest_path: PathBuf,
}

fn canonical_temp_dir() -> PathBuf {
    std::env::temp_dir()
        .canonicalize()
        .expect("canonical temporary directory")
}

fn manifest_path(temp_root: &Path, module: &str) -> PathBuf {
    temp_root
        .join("vos-d005b1-fixtures")
        .join(module)
        .join("evidence/test-manifest.json")
}

/// Run one generated suite. The writer is called only for the fault-free
/// accepted artifact; a deliberate fault run intentionally leaves no manifest.
pub fn run_suite(
    module: &str,
    spec: &str,
    bindings: &str,
    subject_source: &[u8],
    set_source_digest: impl FnOnce(&str),
    build_suite: impl FnOnce() -> Suite,
    write_manifest: impl FnOnce(&[Outcome]) -> std::io::Result<()>,
) -> Run {
    let package_dir = prepare_fixture_package(module, spec, bindings, subject_source);
    let path = package_dir.join("evidence/test-manifest.json");
    let parent = path.parent().expect("manifest parent");
    std::fs::create_dir_all(parent).expect("create task-owned artifact directory");
    let _ = std::fs::remove_file(&path);
    std::env::remove_var("WARRANT_EVIDENCE_FAULT");
    std::env::remove_var("WARRANT_EVIDENCE_FILTER");
    std::env::remove_var("WARRANT_EVIDENCE_ATTACK");
    std::env::remove_var("WARRANT_EVIDENCE_OUT");

    let src_dir = package_dir.join("src");
    let framed = coding_adventures_test_bootstrap::manifest::source_tree_framing(&src_dir)
        .expect("frame fixture source before suite construction");
    let source_sha256 = coding_adventures_sha256::sha256_hex(&framed);
    assert!(
        !source_sha256.is_empty(),
        "the source tree has a framed digest"
    );
    set_source_digest(&source_sha256);

    // Ticket creation happens only after the owner-specific digest is installed.
    let suite = build_suite();
    let mut tap = Vec::new();
    let (summary, outcomes) = suite
        .run_recorded(&Options::default(), &mut tap)
        .expect("generated suite runs");
    std::env::set_var("WARRANT_EVIDENCE_OUT", &path);
    write_manifest(&outcomes).expect("write evidence manifest");
    std::env::remove_var("WARRANT_EVIDENCE_OUT");
    let manifest = std::fs::read_to_string(&path).expect("writer produced the real manifest");
    assert!(manifest.contains(&format!("\"source_sha256\": \"{source_sha256}\"")));
    let spec_sha256 = coding_adventures_sha256::sha256_hex(spec.as_bytes());
    assert!(manifest.contains(&format!("\"spec_sha256\": \"{spec_sha256}\"")));
    Run {
        summary,
        outcomes,
        manifest,
        manifest_path: path,
    }
}

/// Assemble a complete, task-owned package-shaped fixture before the generated
/// writer runs. The proof/profile/effect files are explicit report-loader test
/// fixtures; they are not analyzer results or compiled-proof claims.
pub fn prepare_fixture_package(
    module: &str,
    spec: &str,
    bindings: &str,
    subject_source: &[u8],
) -> PathBuf {
    let root = canonical_temp_dir()
        .join("vos-d005b1-packages")
        .join(module);
    let _ = std::fs::remove_dir_all(&root);
    let package_dir = root.join("code/packages/rust").join(module);
    let source_dir = package_dir.join("src");
    let evidence_dir = package_dir.join("evidence");
    std::fs::create_dir_all(&source_dir).expect("create fixture src");
    std::fs::create_dir_all(&evidence_dir).expect("create fixture evidence");
    std::fs::write(source_dir.join("lib.rs"), subject_source)
        .expect("write exact compiled subject bytes");
    std::fs::write(package_dir.join("evidence.bindings"), bindings).expect("write exact bindings");
    std::fs::write(
        package_dir.join("Cargo.toml"),
        format!("[package]\nname = \"{module}\"\nversion = \"0.0.0\"\nedition = \"2021\"\n"),
    )
    .expect("write package fixture metadata");
    std::fs::write(
        package_dir.join("effect_certificate.json"),
        r#"{
  "label": "fixture-only",
  "declared_effects": [],
  "banned_construct_exceptions": []
}"#,
    )
    .expect("write effect fixture");
    std::fs::write(package_dir.join("assurance-profile.json"), format!(r#"{{
  "schema": "warrant-assurance-profile-v1",
  "name": "{module}",
  "kind": "transform",
  "rows": {{
    "326": {{"applicability":"excluded","reason":"fixture package contains no key material"}},
    "327": {{"applicability":"excluded","reason":"fixture package contains no cipher, hash, or MAC"}},
    "407": {{"applicability":"excluded","reason":"fixture workload has bounded generated domains"}}
  }}
}}"#)).expect("write profile fixture");
    let specs = root.join("code/specs");
    std::fs::create_dir_all(&specs).expect("create fixture specs");
    let spec_path = specs.join(format!("{module}.warrant"));
    std::fs::write(&spec_path, spec).expect("write exact fixture spec");
    assert_eq!(
        std::fs::read(&spec_path).expect("read exact fixture spec"),
        spec.as_bytes()
    );
    let repo_assumptions = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../assumptions");
    let assumptions = root.join("code/assumptions");
    std::fs::create_dir_all(&assumptions).expect("create fixture assumptions");
    for file in [
        "catalogue-v1.json",
        "evidence-kinds.json",
        "non-claims.json",
    ] {
        std::fs::copy(repo_assumptions.join(file), assumptions.join(file))
            .expect("copy reviewed catalog input");
    }
    // The vector table is part of the exact fixture spec's relative inputs.
    let table = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/b1_panic.tfv");
    if table.is_file() {
        std::fs::copy(table, root.join("code/specs/b1_panic.tfv"))
            .expect("copy pinned fixture table");
    }
    let source_frame = coding_adventures_test_bootstrap::manifest::source_tree_framing(&source_dir)
        .expect("frame source fixture");
    let source_sha256 = coding_adventures_sha256::sha256_hex(&source_frame);
    let spec_sha256 = coding_adventures_sha256::sha256_hex(spec.as_bytes());
    let proof = format!(
        r#"{{
  "schema": "warrant-proof-evidence-v1",
  "module": "{module}",
  "spec": "code/specs/{module}.warrant",
  "spec_sha256": "{spec_sha256}",
  "source_sha256": "{source_sha256}",
  "proofs": []
}}"#
    );
    std::fs::write(evidence_dir.join("proof-manifest.json"), proof)
        .expect("write pinned fixture proof input");
    package_dir
}

/// Execute one exact registered positive point without producing an artifact.
/// The filter is installed before `build` because generated registration reads
/// it while constructing the Suite; filtered runs are never accepted evidence.
pub fn run_filtered_suite(
    filter: &str,
    module: &str,
    subject_source: &[u8],
    set_source_digest: impl FnOnce(&str),
    build: impl FnOnce() -> Suite,
) -> Run {
    let temp_root = canonical_temp_dir();
    let path = manifest_path(&temp_root, module);
    let _ = std::fs::remove_file(&path);
    std::env::remove_var("WARRANT_EVIDENCE_FAULT");
    std::env::remove_var("WARRANT_EVIDENCE_ATTACK");
    std::env::set_var("WARRANT_EVIDENCE_FILTER", filter);
    std::env::remove_var("WARRANT_EVIDENCE_OUT");

    // A filtered diagnostic still needs a valid per-suite provenance ticket.
    // The isolated source tree contains the exact subject bytes compiled into
    // this integration-test binary; it is never published as accepted evidence.
    let source_dir = temp_root
        .join("vos-d005b1-filtered-src")
        .join(module)
        .join("src");
    let source_root = source_dir.parent().expect("source root");
    let _ = std::fs::remove_dir_all(source_root);
    std::fs::create_dir_all(&source_dir).expect("create filtered source fixture");
    std::fs::write(source_dir.join("lib.rs"), subject_source)
        .expect("write exact compiled subject bytes");
    let framed = coding_adventures_test_bootstrap::manifest::source_tree_framing(&source_dir)
        .expect("frame filtered source fixture");
    let source_sha256 = coding_adventures_sha256::sha256_hex(&framed);
    set_source_digest(&source_sha256);

    let suite = build();
    let mut tap = Vec::new();
    let (summary, outcomes) = suite
        .run_recorded(&Options::default(), &mut tap)
        .expect("filtered generated suite runs");
    std::env::remove_var("WARRANT_EVIDENCE_FILTER");
    Run {
        summary,
        outcomes,
        manifest: String::new(),
        manifest_path: path,
    }
}

/// Return the outer test objects in the generated JSON without adding a parser
/// dependency to this fixture crate. Braces inside quoted strings are ignored.
pub fn objects_in_array<'a>(text: &'a str, key: &str) -> Vec<&'a str> {
    let needle = format!("\"{key}\": [");
    let start = text
        .find(&needle)
        .unwrap_or_else(|| panic!("missing array {key}"))
        + needle.len();
    let bytes = text.as_bytes();
    let mut objects = Vec::new();
    let mut index = start;
    while index < bytes.len() {
        match bytes[index] {
            b']' => break,
            b'{' => {
                let object_start = index;
                let mut depth = 0usize;
                let mut quoted = false;
                let mut escaped = false;
                while index < bytes.len() {
                    let byte = bytes[index];
                    if quoted {
                        if escaped {
                            escaped = false;
                        } else if byte == b'\\' {
                            escaped = true;
                        } else if byte == b'"' {
                            quoted = false;
                        }
                    } else {
                        match byte {
                            b'"' => quoted = true,
                            b'{' => depth += 1,
                            b'}' => {
                                depth -= 1;
                                if depth == 0 {
                                    objects.push(&text[object_start..=index]);
                                    index += 1;
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    index += 1;
                }
            }
            _ => index += 1,
        }
    }
    objects
}

pub fn object_with_string<'a>(objects: &[&'a str], key: &str, value: &str) -> &'a str {
    let needle = format!("\"{key}\": \"{value}\"");
    objects
        .iter()
        .copied()
        .find(|object| object.contains(&needle))
        .unwrap_or_else(|| panic!("no object with {needle}"))
}

pub fn number(object: &str, key: &str) -> u64 {
    let needle = format!("\"{key}\": ");
    let rest = object
        .split_once(&needle)
        .unwrap_or_else(|| panic!("missing number {key}: {object}"))
        .1;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits
        .parse()
        .unwrap_or_else(|_| panic!("invalid number {key}: {rest}"))
}

pub fn has_null(object: &str, key: &str) -> bool {
    object.contains(&format!("\"{key}\": null"))
}

pub fn operation<'a>(entry: &'a str, name: &str) -> &'a str {
    let needle = format!("\"op\": \"{name}\"");
    objects_in_array(entry, "operation_observations")
        .into_iter()
        .find(|observation| observation.contains(&needle))
        .unwrap_or_else(|| panic!("no observation for {name}: {entry}"))
}
