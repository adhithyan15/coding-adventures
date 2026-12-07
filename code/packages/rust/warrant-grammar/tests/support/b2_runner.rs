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

pub struct FixturePackage<'a> {
    module: &'a str,
    package: &'a str,
    artifact_key: &'a str,
    spec: &'a str,
    bindings: &'a str,
    subject_source: &'a [u8],
    proof_rows: &'a [(&'a str, &'a str, &'a str)],
    capability_module: Option<&'a [u8]>,
}

impl<'a> FixturePackage<'a> {
    pub fn new(
        module: &'a str,
        package: &'a str,
        artifact_key: &'a str,
        spec: &'a str,
        bindings: &'a str,
        subject_source: &'a [u8],
    ) -> Self {
        Self {
            module,
            package,
            artifact_key,
            spec,
            bindings,
            subject_source,
            proof_rows: &[],
            capability_module: None,
        }
    }

    pub fn with_proof_rows(mut self, proof_rows: &'a [(&'a str, &'a str, &'a str)]) -> Self {
        self.proof_rows = proof_rows;
        self
    }

    pub fn with_capability_module(mut self, capability_module: &'a [u8]) -> Self {
        self.capability_module = Some(capability_module);
        self
    }
}

pub fn run_suite(
    fixture: FixturePackage<'_>,
    set_source_digest: impl FnOnce(&str),
    build_suite: impl FnOnce() -> Suite,
    write_manifest: impl FnOnce(&[Outcome]) -> std::io::Result<()>,
) -> Run {
    let package_dir = prepare_fixture_package(&fixture);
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
    write_manifest(&outcomes).expect("write evidence manifest");
    std::env::remove_var("WARRANT_EVIDENCE_OUT");
    let manifest =
        std::fs::read_to_string(&manifest_path).expect("the actual writer produced the manifest");
    let spec_relative = format!("code/specs/{}.warrant", fixture.package);
    assert_eq!(
        package_dir.file_name().and_then(|name| name.to_str()),
        Some(fixture.package),
        "package directory and Cargo/binding package names agree"
    );
    assert_eq!(
        fixture
            .bindings
            .lines()
            .find(|line| line.starts_with("spec ")),
        Some(format!("spec {spec_relative}").as_str()),
        "binding selects the package-basename Warrant spec"
    );
    assert!(manifest.contains(&format!("\"spec\": \"{spec_relative}\"")));
    assert!(manifest.contains(&format!("\"source_sha256\": \"{source_sha256}\"")));
    assert!(manifest.contains(&format!(
        "\"spec_sha256\": \"{}\"",
        coding_adventures_sha256::sha256_hex(fixture.spec.as_bytes())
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
/// ticket is created. Optional proof rows are refusal-only, explicitly `not-live`
/// fixture records; they claim no analyzer result or assurance strength.
pub fn prepare_fixture_package(fixture: &FixturePackage<'_>) -> PathBuf {
    let root = std::env::temp_dir()
        .canonicalize()
        .expect("canonical task temporary directory")
        .join("vos-d005b2-packages")
        .join(fixture.artifact_key);
    let _ = std::fs::remove_dir_all(&root);
    let package_dir = root.join("code/packages/rust").join(fixture.package);
    let source_dir = package_dir.join("src");
    let evidence_dir = package_dir.join("evidence");
    std::fs::create_dir_all(&source_dir).expect("create fixture source directory");
    std::fs::create_dir_all(&evidence_dir).expect("create fixture evidence directory");
    std::fs::write(source_dir.join("lib.rs"), fixture.subject_source)
        .expect("write exact compiled subject source bytes");
    assert_eq!(
        std::fs::read(source_dir.join("lib.rs")).expect("read fixture subject source"),
        fixture.subject_source,
        "package source equals the support module compiled into this test binary"
    );
    if let Some(module) = fixture.capability_module {
        std::fs::write(source_dir.join("capabilities.rs"), module)
            .expect("write analyzer-generated capabilities module");
        assert_eq!(
            std::fs::read(source_dir.join("capabilities.rs")).expect("read capability module"),
            module,
            "package contains the exact analyzer-generated capabilities source"
        );
    }
    std::fs::write(package_dir.join("evidence.bindings"), fixture.bindings)
        .expect("write exact binding source bytes");
    std::fs::write(
        package_dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"{}\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
            fixture.package
        ),
    )
    .expect("write package metadata");
    std::fs::write(
        package_dir.join("required_capabilities.json"),
        format!(
            r#"{{
  "$schema": "https://raw.githubusercontent.com/adhithyan15/coding-adventures/main/code/specs/schemas/required_capabilities.schema.json",
  "version": 1,
  "package": "rust/{package}",
  "capabilities": [],
  "justification": "Pure fixture computations use no OS capabilities; atomics are process-local call counters."
}}"#,
            package = fixture.package
        ),
    )
    .expect("write capability analyzer input");
    let profile_name = fixture.module.replace('_', "-");
    std::fs::write(
        package_dir.join("assurance-profile.json"),
        format!(
            r#"{{
  "schema": "warrant-assurance-profile-v1",
  "name": "{profile_name}",
  "kind": "transform",
  "rows": {{
    "326": {{"applicability":"excluded","reason":"fixture package has no key material"}},
    "327": {{"applicability":"excluded","reason":"fixture package has no cipher, hash, or MAC"}},
    "407": {{"applicability":"applicable","reason":"fixture Warrant operations have no declared steps bounds"}}
  }}
}}"#
        ),
    )
    .expect("write fixture profile metadata");
    let specs = root.join("code/specs");
    std::fs::create_dir_all(&specs).expect("create fixture specs directory");
    let spec_path = specs.join(format!("{}.warrant", fixture.package));
    assert_eq!(
        spec_path.file_stem().and_then(|name| name.to_str()),
        package_dir.file_name().and_then(|name| name.to_str()),
        "Warrant spec stem follows package directory"
    );
    std::fs::write(&spec_path, fixture.spec).expect("write exact Warrant source bytes");
    assert_eq!(
        std::fs::read(&spec_path).expect("read exact Warrant source"),
        fixture.spec.as_bytes()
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
    let spec_sha256 = coding_adventures_sha256::sha256_hex(fixture.spec.as_bytes());
    let proof_records = fixture
        .proof_rows
        .iter()
        .map(|(op, function, refusal)| {
            format!(
                r#"{{"certificates":[],"function":"{function}","id":"warrant/{module}/source-equivalence/{op}","kind":"source-equivalence","label":"not-live","max_len":0,"note":"isolated export attempt: {refusal}; fixture-only: no source-to-Warrant equivalence proof is claimed.","op":"{op}","verdict":"not-live"}}"#,
                module = fixture.module
            )
        })
        .collect::<Vec<_>>()
        .join(",\n    ");
    let proof = format!(
        r#"{{
  "schema": "warrant-proof-evidence-v1",
  "module": "{module}",
  "spec": "code/specs/{package}.warrant",
  "source": "code/packages/rust/{package}/src/lib.rs",
  "spec_sha256": "{spec_sha256}",
  "source_sha256": "{source_sha256}",
  "proofs": [{proof_records}]
}}"#,
        module = fixture.module,
        package = fixture.package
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
