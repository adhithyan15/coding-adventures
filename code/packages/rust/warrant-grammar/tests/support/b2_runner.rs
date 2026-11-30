//! D005b2 writer fixtures use a dedicated task-owned package root. Each
//! integration-test target includes exactly one generated observer harness.

use std::path::PathBuf;

use coding_adventures_test_bootstrap::run::{Options, Outcome, Suite, Summary};

pub struct Run {
    pub summary: Summary,
    pub outcomes: Vec<Outcome>,
    pub manifest: String,
    pub package_dir: PathBuf,
    pub manifest_path: PathBuf,
}

pub fn run_suite(
    module: &str,
    package: &str,
    artifact_key: &str,
    spec: &str,
    bindings: &str,
    subject_source: &[u8],
    set_source_digest: impl FnOnce(&str),
    build_suite: impl FnOnce() -> Suite,
    write_manifest: impl FnOnce(&[Outcome]),
) -> Run {
    let package_dir = prepare_fixture_package(
        module,
        package,
        artifact_key,
        spec,
        bindings,
        subject_source,
    );
    let manifest_path = package_dir.join("evidence/test-manifest.json");
    std::fs::create_dir_all(manifest_path.parent().expect("manifest parent"))
        .expect("create evidence directory");
    let _ = std::fs::remove_file(&manifest_path);
    for variable in [
        "WARRANT_EVIDENCE_FAULT",
        "WARRANT_EVIDENCE_FILTER",
        "WARRANT_EVIDENCE_ATTACK",
        "WARRANT_EVIDENCE_OUT",
    ] {
        std::env::remove_var(variable);
    }

    let source_dir = package_dir.join("src");
    let framed = coding_adventures_test_bootstrap::manifest::source_tree_framing(&source_dir)
        .expect("frame exact fixture source before suite construction");
    let source_sha256 = coding_adventures_sha256::sha256_hex(&framed);
    assert!(!source_sha256.is_empty());
    set_source_digest(&source_sha256);

    // A generated mixed suite has a single publication ticket. Construct it
    // once in this test process, after the source identity is installed.
    let suite = build_suite();
    let mut tap = Vec::new();
    let (summary, outcomes) = suite
        .run_recorded(&Options::default(), &mut tap)
        .expect("generated suite runs");
    std::env::set_var("WARRANT_EVIDENCE_OUT", &manifest_path);
    write_manifest(&outcomes);
    std::env::remove_var("WARRANT_EVIDENCE_OUT");
    let manifest =
        std::fs::read_to_string(&manifest_path).expect("the actual writer produced the manifest");
    assert!(manifest.contains(&format!("\"source_sha256\": \"{source_sha256}\"")));
    assert!(manifest.contains(&format!(
        "\"spec_sha256\": \"{}\"",
        coding_adventures_sha256::sha256_hex(spec.as_bytes())
    )));

    Run {
        summary,
        outcomes,
        manifest,
        package_dir,
        manifest_path,
    }
}

/// Build the complete package-shaped source context before the generated suite
/// ticket is created. Proof/profile/effect files are explicitly fixture-only
/// report inputs; they do not claim analyzer-produced proofs.
pub fn prepare_fixture_package(
    module: &str,
    package: &str,
    artifact_key: &str,
    spec: &str,
    bindings: &str,
    subject_source: &[u8],
) -> PathBuf {
    let root = std::env::temp_dir()
        .canonicalize()
        .expect("canonical task temporary directory")
        .join("vos-d005b2-packages")
        .join(artifact_key);
    let _ = std::fs::remove_dir_all(&root);
    let package_dir = root.join("code/packages/rust").join(package);
    let source_dir = package_dir.join("src");
    let evidence_dir = package_dir.join("evidence");
    std::fs::create_dir_all(&source_dir).expect("create fixture source directory");
    std::fs::create_dir_all(&evidence_dir).expect("create fixture evidence directory");
    std::fs::write(source_dir.join("lib.rs"), subject_source)
        .expect("write exact compiled subject source bytes");
    assert_eq!(
        std::fs::read(source_dir.join("lib.rs")).expect("read fixture subject source"),
        subject_source,
        "package source equals the support module compiled into this test binary"
    );
    std::fs::write(package_dir.join("evidence.bindings"), bindings)
        .expect("write exact binding source bytes");
    std::fs::write(
        package_dir.join("Cargo.toml"),
        format!("[package]\nname = \"{package}\"\nversion = \"0.0.0\"\nedition = \"2021\"\n"),
    )
    .expect("write package metadata");
    std::fs::write(
        package_dir.join("effect_certificate.json"),
        r#"{
  "label": "fixture-only",
  "declared_effects": [],
  "banned_construct_exceptions": []
}"#,
    )
    .expect("write fixture-only effect metadata");
    std::fs::write(
        package_dir.join("assurance-profile.json"),
        format!(
            r#"{{
  "schema": "warrant-assurance-profile-v1",
  "name": "{module}",
  "kind": "transform",
  "rows": {{
    "326": {{"applicability":"excluded","reason":"fixture package has no key material"}},
    "327": {{"applicability":"excluded","reason":"fixture package has no cipher, hash, or MAC"}},
    "407": {{"applicability":"excluded","reason":"fixture workload has bounded generated domains"}}
  }}
}}"#
        ),
    )
    .expect("write fixture profile metadata");
    let specs = root.join("code/specs");
    std::fs::create_dir_all(&specs).expect("create fixture specs directory");
    let spec_path = specs.join(format!("{module}.warrant"));
    std::fs::write(&spec_path, spec).expect("write exact Warrant source bytes");
    assert_eq!(
        std::fs::read(&spec_path).expect("read exact Warrant source"),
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

    let source_frame = coding_adventures_test_bootstrap::manifest::source_tree_framing(&source_dir)
        .expect("frame exact fixture source");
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
        .expect("write explicitly empty fixture proof context");
    package_dir
}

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

pub fn state_role<'a>(entry: &'a str, op: &str) -> Option<&'a str> {
    let needle = format!("\"op\": \"{op}\"");
    objects_in_array(entry, "state_role_observations")
        .into_iter()
        .find(|observation| observation.contains(&needle))
}

pub fn operation_observation<'a>(entry: &'a str, op: &str) -> Option<&'a str> {
    let needle = format!("\"op\": \"{op}\"");
    objects_in_array(entry, "operation_observations")
        .into_iter()
        .find(|observation| observation.contains(&needle))
}
