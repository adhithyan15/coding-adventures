//! Fixed runner and local verifier for the two bounded SafeX test targets.
//!
//! This is intentionally a small evidence tool, not a general build or
//! attestation framework. Receipt values never select commands or input paths.

#[allow(dead_code)]
#[path = "../tests/support/safex_model.rs"]
mod safex_model;
#[allow(dead_code)]
#[path = "../tests/support/safex_receipt.rs"]
mod safex_receipt;
#[allow(dead_code)]
#[path = "../tests/support/safex_source.rs"]
mod safex_source;

use coding_adventures_sha256::{Sha256Hasher, sha256_hex};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
#[cfg(target_os = "linux")]
use std::process::Stdio;
use std::process::{Command, ExitStatus};
#[cfg(target_os = "linux")]
use std::time::Instant;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const PROFILE_ID: &str = "safex-v0";
const MAX_INPUT_FILE: u64 = 4 * 1024 * 1024;
const MAX_INPUT_TOTAL: u64 = 32 * 1024 * 1024;
const MAX_FILES: usize = 4096;
const MAX_REPORT: usize = 1024 * 1024;
const MAX_CARGO_JSON: usize = 4 * 1024 * 1024;
const MAX_CARGO_LINE: usize = 64 * 1024;
const MAX_ARTIFACT: u64 = 64 * 1024 * 1024;

const SOURCE_TARGET: &str = "safex_source_language";
const MITER_TARGET: &str = "safex_language_conformance";
const SOURCE_TEST: &str = "independent_grammar_agrees_on_every_token_sequence";
const MITER_TEST: &str = "checked_api_matches_the_pinned_bounded_domain";
const CONTROL_TEST: &str = "fixed_semantic_mutants_have_public_api_discriminators";
const MUTANT_PATH: &str = "code/packages/rust/regex-engine/src/checked/runtime.rs";
const MUTANT_ANCHOR: &str = "        self.program\n            .is_match_checked(text, mode, limits, &mut decode_meter, &mut work_meter)";
const MUTANT_REPLACEMENT: &str = "        self.program\n            .is_match_checked(text, mode, limits, &mut decode_meter, &mut work_meter)\n            .map(|matched| !matched)";
const MUTANT_ID: &str = "public-api-invert-result-source-mutant-v1";
const MUTANT_DISCRIMINATOR: &str = "SafeX miter mismatches were observed";

const FIXED_PATHS: &[&str] = &[
    "code/packages/rust/Cargo.lock",
    "code/packages/rust/Cargo.toml",
    "code/packages/rust/.cargo",
    "code/packages/rust/regex-engine/Cargo.toml",
    "code/packages/rust/regex-engine/BUILD",
    "code/packages/rust/regex-engine/src",
    "code/packages/rust/regex-engine/tests",
    "code/packages/rust/regex-engine/examples/safex_receipts.rs",
    "code/packages/rust/sha256/Cargo.toml",
    "code/packages/rust/sha256/src",
    "code/packages/rust/zeroize/Cargo.toml",
    "code/packages/rust/zeroize/src",
    "code/specs/SAFEX00-checked-pattern-language.md",
    "code/specs/SAFEX05-rust-language-evidence.md",
    "code/specs/SAFEX10-independent-source-language-oracle.md",
    "code/specs/fixtures/safex-v0/source_tokens.json",
    "code/specs/SAFEX12-bounded-conformance-run-receipts.md",
];
const OPTIONAL_GIT_PATHS: &[&str] = &[".cargo", "code/.cargo", "code/packages/.cargo"];

#[derive(Clone)]
struct Pins {
    commit: String,
    profile: String,
    cargo: PathBuf,
    cargo_sha: String,
    cargo_version_sha: String,
    rustc: PathBuf,
    rustc_sha: String,
    rustc_version_sha: String,
    external: BTreeMap<PathBuf, String>,
}

#[derive(Default)]
struct Captured {
    bytes: Vec<u8>,
    prefix_bytes: usize,
    suffix_bytes: usize,
    total: u64,
    digest: String,
    over_cap: bool,
}

struct TestRun {
    fragment: Value,
    exit_code: u64,
    stdout: Captured,
    stderr: Captured,
}

struct ControlRun {
    record: Value,
    stdout: Captured,
    stderr: Captured,
}

struct PublicationPaths<'a> {
    pending: &'a Path,
    candidate: &'a Path,
    final_path: &'a Path,
}

struct PublicationBytes<'a> {
    pending: &'a [u8],
    verified: &'a [u8],
}

struct ExpectedDomain {
    row_count: u64,
    identity_digest: String,
    counters: BTreeMap<String, u64>,
}

fn main() {
    if let Err(error) = dispatch() {
        eprintln!("safex_receipts: {error}");
        std::process::exit(2);
    }
}

fn dispatch() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let operation = args.next().ok_or("expected `run` or `verify`")?;
    let mut values = BTreeMap::<String, String>::new();
    let mut externals = Vec::new();
    for arg in args {
        let (key, value) = arg
            .split_once('=')
            .ok_or("arguments must use --key=value")?;
        let key = key
            .strip_prefix("--")
            .ok_or("arguments must use --key=value")?;
        if key == "external-pin" {
            externals.push(value.to_owned());
        } else if values.insert(key.to_owned(), value.to_owned()).is_some() {
            return Err(format!("duplicate argument --{key}"));
        }
    }
    let pins = Pins {
        commit: required(&values, "commit")?,
        profile: required(&values, "profile")?,
        // Keep the dispatch path: rustup uses argv[0] (`cargo`/`rustc`) to
        // choose the proxy command. Hash and record its resolved target too.
        cargo: PathBuf::from(required(&values, "cargo")?),
        cargo_sha: required(&values, "cargo-sha256")?,
        cargo_version_sha: required(&values, "cargo-version-sha256")?,
        rustc: PathBuf::from(required(&values, "rustc")?),
        rustc_sha: required(&values, "rustc-sha256")?,
        rustc_version_sha: required(&values, "rustc-version-sha256")?,
        external: parse_external_pins(externals)?,
    };
    validate_pins(&pins)?;
    match operation.as_str() {
        "run" => run(&pins, Path::new(&required(&values, "output")?)),
        "verify" => verify(&pins, Path::new(&required(&values, "receipt")?)),
        _ => Err("operation must be `run` or `verify`".into()),
    }
}

fn required(values: &BTreeMap<String, String>, key: &str) -> Result<String, String> {
    values
        .get(key)
        .cloned()
        .ok_or_else(|| format!("missing caller-trusted --{key} pin"))
}

fn parse_external_pins(values: Vec<String>) -> Result<BTreeMap<PathBuf, String>, String> {
    if values.len() > 256 {
        return Err("external pin count exceeds 256".into());
    }
    let mut pins = BTreeMap::new();
    for value in values {
        let (path, digest) = value
            .rsplit_once('=')
            .ok_or("--external-pin requires PATH=SHA256")?;
        if !is_digest(digest) {
            return Err("external pin digest must be 64 lowercase hex digits".into());
        }
        let path = PathBuf::from(path)
            .canonicalize()
            .map_err(|_| "external pin path cannot be resolved")?;
        if pins.insert(path, digest.to_owned()).is_some() {
            return Err("duplicate external pin path".into());
        }
    }
    Ok(pins)
}

fn validate_pins(pins: &Pins) -> Result<(), String> {
    if pins.profile != PROFILE_ID {
        return Err("profile must be safex-v0".into());
    }
    if !matches!(pins.commit.len(), 40 | 64) || !pins.commit.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("commit must be a full 40- or 64-character hex SHA".into());
    }
    for digest in [
        &pins.cargo_sha,
        &pins.cargo_version_sha,
        &pins.rustc_sha,
        &pins.rustc_version_sha,
    ] {
        if !is_digest(digest) {
            return Err("caller pins must be 64 lowercase hex digits".into());
        }
    }
    for path in [&pins.cargo, &pins.rustc] {
        if !path.is_absolute() || !path.is_file() {
            return Err("caller-pinned tool paths must be absolute existing files".into());
        }
    }
    Ok(())
}

fn repo_root() -> Result<PathBuf, String> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../..")
        .canonicalize()
        .map_err(|error| format!("repository root unavailable: {error}"))
}

fn run(pins: &Pins, receipt_path: &Path) -> Result<(), String> {
    ensure_output_paths_free(receipt_path)?;
    let root = repo_root()?;
    let input_ids = input_inventory(&root, &pins.external)?;
    git_clean_check(&root, &pins.commit)?;
    verify_binary_pin(&pins.cargo, &pins.cargo_sha)?;
    verify_binary_pin(&pins.rustc, &pins.rustc_sha)?;
    let cargo_version = query_version(&pins.cargo, &["--version"], &pins.cargo_version_sha)?;
    let rustc_version = query_version(&pins.rustc, &["-Vv"], &pins.rustc_version_sha)?;

    let temp = fresh_dir("safex12-run")?;
    let target_dir = temp.join("target");
    create_private_dir(&target_dir).map_err(|error| error.to_string())?;
    let (cargo_json, build_output) = cargo_build(pins, &root, &target_dir)?;
    let artifacts = parse_cargo_artifacts(&cargo_json, &target_dir, &root)?;
    let source_run = run_test(
        &artifacts[SOURCE_TARGET],
        SOURCE_TEST,
        "source-oracle-v1",
        &temp.join("source.json"),
    )?;
    let miter_run = run_test(
        &artifacts[MITER_TARGET],
        MITER_TEST,
        "semantic-miter-v1",
        &temp.join("miter.json"),
    )?;
    let semantic_control = run_control(&artifacts[MITER_TARGET], CONTROL_TEST)?;
    let source_control = run_source_mutant_control(pins, &root, &temp)?;
    let source_expected = expected_source_identity(root.join(FIXED_PATHS[15]))?;
    let miter_expected = expected_miter_identity()?;
    validate_fragment(
        &source_run.fragment,
        "source-oracle-v1",
        pins,
        &source_expected,
    )?;
    validate_fragment(
        &miter_run.fragment,
        "semantic-miter-v1",
        pins,
        &miter_expected,
    )?;
    let source_bytes = fs::read(temp.join("source.json")).map_err(|error| error.to_string())?;
    let miter_bytes = fs::read(temp.join("miter.json")).map_err(|error| error.to_string())?;
    let staging_dir = fresh_sibling_dir(receipt_path)?;
    let staging_receipt = staging_dir.join(
        receipt_path
            .file_name()
            .ok_or("receipt path has no filename")?,
    );
    let candidate_dir = staging_dir.join("verified-candidate");
    create_private_dir(&candidate_dir).map_err(|error| error.to_string())?;
    let candidate_receipt = candidate_dir.join(
        receipt_path
            .file_name()
            .ok_or("receipt path has no filename")?,
    );
    let captures_result = (|| -> Result<Value, String> {
        Ok(json!({
            "source_stdout":write_capture_artifact(&staging_receipt,"source","stdout",&source_run.stdout)?,
            "source_stderr":write_capture_artifact(&staging_receipt,"source","stderr",&source_run.stderr)?,
            "miter_stdout":write_capture_artifact(&staging_receipt,"miter","stdout",&miter_run.stdout)?,
            "miter_stderr":write_capture_artifact(&staging_receipt,"miter","stderr",&miter_run.stderr)?,
            "semantic_control_stdout":write_capture_artifact(&staging_receipt,"semantic-control","stdout",&semantic_control.stdout)?,
            "semantic_control_stderr":write_capture_artifact(&staging_receipt,"semantic-control","stderr",&semantic_control.stderr)?,
            "source_mutant_stdout":write_capture_artifact(&staging_receipt,"source-mutant-control","stdout",&source_control.stdout)?,
            "source_mutant_stderr":write_capture_artifact(&staging_receipt,"source-mutant-control","stderr",&source_control.stderr)?
        }))
    })();
    let captures = match captures_result {
        Ok(captures) => captures,
        Err(error) => {
            let _ = fs::remove_dir_all(&staging_dir);
            let _ = fs::remove_dir_all(&temp);
            return Err(error);
        }
    };
    let controls = json!({"semantic_oracle_mutants":semantic_control.record,"production_source_mutant":source_control.record});
    let artifact_ids = artifact_identities(&artifacts, &target_dir)?;
    let receipt = json!({
        "schema": "safex-run-receipt-v1",
        "commit": pins.commit,
        "profile_id": pins.profile,
        "input_sha256": input_ids,
        "cargo_version": cargo_version,
        "rustc_version": rustc_version,
        "cargo_binary_sha256": pins.cargo_sha,
        "rustc_binary_sha256": pins.rustc_sha,
        "cargo_binary_path": pins.cargo.display().to_string(),
        "rustc_binary_path": pins.rustc.display().to_string(),
        "cargo_binary_realpath": pins.cargo.canonicalize().map_err(|_|"Cargo binary pin path unresolved")?.display().to_string(),
        "rustc_binary_realpath": pins.rustc.canonicalize().map_err(|_|"rustc binary pin path unresolved")?.display().to_string(),
        "build_environment": build_environment(pins,&target_dir)?,
        "external_pins": pins.external.iter().map(|(p,h)| (p.to_string_lossy().to_string(), json!(h))).collect::<Map<String,Value>>(),
        "build_argv": cargo_args(),
        "build_output": build_output,
        "source_argv": ["--exact", SOURCE_TEST, "--nocapture"],
        "artifacts": artifact_ids,
        "source_fragment": source_run.fragment,
        "source_fragment_sha256": sha256_hex(&source_bytes),
        "source_exit_code": source_run.exit_code,
        "source_stdout": capture_metadata(&source_run.stdout),
        "source_stderr": capture_metadata(&source_run.stderr),
        "miter_argv": ["--exact", MITER_TEST, "--nocapture"],
        "miter_fragment": miter_run.fragment,
        "miter_fragment_sha256": sha256_hex(&miter_bytes),
        "miter_exit_code": miter_run.exit_code,
        "miter_stdout": capture_metadata(&miter_run.stdout),
        "miter_stderr": capture_metadata(&miter_run.stderr),
        "capture_artifacts": captures,
        "controls": controls,
        "status": "verification-pending",
        "omissions": ["unsigned-local-runner", "build-script-and-host-state-not-hermetic", "no-semantic-proof-beyond-named-finite-domains"]
    });
    let mut pending = receipt;
    pending["status"] = json!("verification-pending");
    let pending_bytes = serde_json::to_vec_pretty(&pending).map_err(|error| error.to_string())?;
    let mut verified = pending;
    verified["status"] = json!("verified-bounded");
    let verified_bytes = serde_json::to_vec_pretty(&verified).map_err(|error| error.to_string())?;
    if pending_bytes.len() > MAX_REPORT || verified_bytes.len() > MAX_REPORT {
        let _ = fs::remove_dir_all(&staging_dir);
        let _ = fs::remove_dir_all(&temp);
        return Err("receipt exceeds 1 MiB cap".into());
    }
    let publication = verify_then_publish_receipt(
        PublicationPaths {
            pending: &staging_receipt,
            candidate: &candidate_receipt,
            final_path: receipt_path,
        },
        PublicationBytes {
            pending: &pending_bytes,
            verified: &verified_bytes,
        },
        |path| verify_with_status(pins, path, "verification-pending"),
        |path| {
            copy_capture_sidecars(&staging_receipt, path)?;
            verify_with_status(pins, path, "verified-bounded")
        },
        || publish_capture_sidecars(&candidate_receipt, receipt_path),
    );
    match publication {
        Ok(()) => {
            fs::remove_dir_all(&staging_dir)
                .map_err(|error| format!("receipt staging cleanup failed: {error}"))?;
            fs::remove_dir_all(&temp)
                .map_err(|error| format!("runner temp cleanup failed: {error}"))?;
            println!(
                "verified-bounded: two SafeX finite targets, fixed controls, selected input identities and caller pins match"
            );
            Ok(())
        }
        Err(error) => {
            let _ = fs::remove_dir_all(&staging_dir);
            let _ = fs::remove_dir_all(&temp);
            Err(error)
        }
    }
}

fn ensure_output_paths_free(receipt: &Path) -> Result<(), String> {
    if receipt.exists() {
        return Err("receipt output already exists".into());
    }
    for (target, stream) in capture_sidecar_names() {
        if capture_sidecar_path(receipt, target, stream)?.exists() {
            return Err("receipt capture output already exists".into());
        }
    }
    Ok(())
}

fn capture_sidecar_names() -> [(&'static str, &'static str); 8] {
    [
        ("source", "stdout"),
        ("source", "stderr"),
        ("miter", "stdout"),
        ("miter", "stderr"),
        ("semantic-control", "stdout"),
        ("semantic-control", "stderr"),
        ("source-mutant-control", "stdout"),
        ("source-mutant-control", "stderr"),
    ]
}

fn fresh_sibling_dir(receipt: &Path) -> Result<PathBuf, String> {
    let parent = receipt
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if !parent.is_dir() {
        return Err("receipt output parent directory is unavailable".into());
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "system clock before epoch")?
        .as_nanos();
    for attempt in 0..32u8 {
        let candidate = parent.join(format!(
            ".safex12-stage-{}-{stamp}-{attempt}",
            std::process::id()
        ));
        match create_private_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(format!(
                    "could not create receipt staging directory: {error}"
                ));
            }
        }
    }
    Err("could not allocate unique receipt staging directory".into())
}

fn copy_capture_sidecars(source_receipt: &Path, destination_receipt: &Path) -> Result<(), String> {
    let mut created = Vec::new();
    for (target, stream) in capture_sidecar_names() {
        let source = capture_sidecar_path(source_receipt, target, stream)?;
        let destination = capture_sidecar_path(destination_receipt, target, stream)?;
        let bytes = match read_bounded(&source, 128 * 1024) {
            Ok(bytes) => bytes,
            Err(error) => {
                for path in created {
                    let _ = fs::remove_file(path);
                }
                return Err(error);
            }
        };
        if let Err(error) = write_create_new(&destination, &bytes) {
            for path in created {
                let _ = fs::remove_file(path);
            }
            return Err(error);
        }
        created.push(destination);
    }
    Ok(())
}

fn publish_capture_sidecars(candidate_receipt: &Path, final_receipt: &Path) -> Result<(), String> {
    publish_capture_sidecars_with_hook(candidate_receipt, final_receipt, |_| {})
}

fn publish_capture_sidecars_with_hook(
    candidate_receipt: &Path,
    final_receipt: &Path,
    mut before_publish: impl FnMut(usize),
) -> Result<(), String> {
    // Do not roll back by unlinking names: after create_new succeeds, another
    // process could replace that directory entry before cleanup. A failed
    // publication can leave orphan sidecars, but never a positive receipt.
    for (index, (target, stream)) in capture_sidecar_names().into_iter().enumerate() {
        let source = capture_sidecar_path(candidate_receipt, target, stream)?;
        let destination = capture_sidecar_path(final_receipt, target, stream)?;
        let bytes = read_bounded(&source, 128 * 1024)?;
        before_publish(index);
        write_create_new(&destination, &bytes)?;
    }
    Ok(())
}

fn write_create_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| error.to_string())?;
    if let Err(error) = output.write_all(bytes).and_then(|()| output.sync_all()) {
        return Err(error.to_string());
    }
    Ok(())
}

fn verify_then_publish_receipt(
    paths: PublicationPaths<'_>,
    bytes: PublicationBytes<'_>,
    validate_pending: impl FnOnce(&Path) -> Result<(), String>,
    prepare_validate_candidate: impl FnOnce(&Path) -> Result<(), String>,
    publish_sidecars: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    write_create_new(paths.pending, bytes.pending)?;
    validate_pending(paths.pending)?;
    write_create_new(paths.candidate, bytes.verified)?;
    prepare_validate_candidate(paths.candidate)?;
    publish_sidecars()?;
    write_create_new(paths.final_path, bytes.verified)
}

fn verify(pins: &Pins, receipt_path: &Path) -> Result<(), String> {
    verify_inner(pins, receipt_path, "verified-bounded", true)
}

fn verify_with_status(
    pins: &Pins,
    receipt_path: &Path,
    expected_status: &str,
) -> Result<(), String> {
    verify_inner(pins, receipt_path, expected_status, false)
}

fn verify_inner(
    pins: &Pins,
    receipt_path: &Path,
    expected_status: &str,
    announce: bool,
) -> Result<(), String> {
    let root = repo_root()?;
    git_clean_check(&root, &pins.commit)?;
    let input_ids = input_inventory(&root, &pins.external)?;
    verify_binary_pin(&pins.cargo, &pins.cargo_sha)?;
    verify_binary_pin(&pins.rustc, &pins.rustc_sha)?;
    let bytes = read_bounded(receipt_path, MAX_REPORT as u64)?;
    safex_receipt::strict_json_preflight(&bytes, MAX_REPORT)?;
    let receipt: Value = serde_json::from_slice(&bytes).map_err(|_| "invalid receipt JSON")?;
    check_keys(
        &receipt,
        &[
            "schema",
            "commit",
            "profile_id",
            "input_sha256",
            "cargo_version",
            "rustc_version",
            "cargo_binary_sha256",
            "rustc_binary_sha256",
            "cargo_binary_path",
            "rustc_binary_path",
            "cargo_binary_realpath",
            "rustc_binary_realpath",
            "build_environment",
            "external_pins",
            "build_argv",
            "build_output",
            "source_argv",
            "artifacts",
            "source_fragment",
            "source_fragment_sha256",
            "source_exit_code",
            "source_stdout",
            "source_stderr",
            "miter_argv",
            "miter_fragment",
            "miter_fragment_sha256",
            "miter_exit_code",
            "miter_stdout",
            "miter_stderr",
            "capture_artifacts",
            "controls",
            "status",
            "omissions",
        ],
    )?;
    if str_field(&receipt, "schema")? != "safex-run-receipt-v1"
        || str_field(&receipt, "commit")? != pins.commit
        || str_field(&receipt, "profile_id")? != pins.profile
    {
        return Err("receipt schema/commit/profile does not match caller pins".into());
    }
    if receipt.get("input_sha256") != Some(&json!(input_ids)) {
        return Err("input inventory differs from trusted local inputs".into());
    }
    let external_pins = pins
        .external
        .iter()
        .map(|(path, digest)| (path.to_string_lossy().to_string(), json!(digest)))
        .collect::<Map<String, Value>>();
    if receipt.get("external_pins") != Some(&Value::Object(external_pins)) {
        return Err("external config pins differ from caller-provided pins".into());
    }
    if receipt.get("build_argv") != Some(&json!(cargo_args()))
        || receipt.get("source_argv") != Some(&json!(["--exact", SOURCE_TEST, "--nocapture"]))
        || receipt.get("miter_argv") != Some(&json!(["--exact", MITER_TEST, "--nocapture"]))
    {
        return Err("receipt command arguments differ from fixed registry".into());
    }
    if str_field(&receipt, "cargo_binary_sha256")? != pins.cargo_sha
        || str_field(&receipt, "rustc_binary_sha256")? != pins.rustc_sha
    {
        return Err("tool binary hashes differ from caller pins".into());
    }
    if str_field(&receipt, "cargo_binary_path")? != pins.cargo.to_string_lossy()
        || str_field(&receipt, "rustc_binary_path")? != pins.rustc.to_string_lossy()
        || str_field(&receipt, "cargo_binary_realpath")?
            != pins
                .cargo
                .canonicalize()
                .map_err(|_| "Cargo binary pin path unresolved")?
                .to_string_lossy()
        || str_field(&receipt, "rustc_binary_realpath")?
            != pins
                .rustc
                .canonicalize()
                .map_err(|_| "rustc binary pin path unresolved")?
                .to_string_lossy()
        || receipt
            .get("build_environment")
            .and_then(Value::as_object)
            .is_none_or(|env| {
                env.get("HOME").and_then(Value::as_str) != std::env::var("HOME").ok().as_deref()
                    || env.get("CARGO_HOME").and_then(Value::as_str)
                        != std::env::var("CARGO_HOME").ok().as_deref()
                    || env.get("RUSTUP_HOME").and_then(Value::as_str)
                        != std::env::var("RUSTUP_HOME").ok().as_deref()
                    || env.get("RUSTC").and_then(Value::as_str) != pins.rustc.to_str()
                    || env.get("PATH").and_then(Value::as_str)
                        != controlled_path(pins).ok().as_deref()
                    || env
                        .get("CARGO_TARGET_DIR")
                        .and_then(Value::as_str)
                        .is_none_or(|p| {
                            !Path::new(p).is_absolute() || Path::new(p).starts_with(&root)
                        })
                    || env.get("CARGO_TERM_COLOR").and_then(Value::as_str) != Some("never")
            })
    {
        return Err(
            "toolchain paths or controlled build environment differ from caller inputs".into(),
        );
    }
    if !version_record_matches(receipt.get("cargo_version"), &pins.cargo_version_sha)
        || !version_record_matches(receipt.get("rustc_version"), &pins.rustc_version_sha)
    {
        return Err("toolchain metadata digest differs from caller pins".into());
    }
    check_keys(
        receipt
            .get("cargo_version")
            .ok_or("Cargo version record missing")?,
        &["text", "sha256"],
    )?;
    check_keys(
        receipt
            .get("rustc_version")
            .ok_or("rustc version record missing")?,
        &["text", "sha256"],
    )?;
    check_keys(
        receipt
            .get("build_output")
            .ok_or("build output record missing")?,
        &[
            "stdout_bytes",
            "stdout_sha256",
            "stderr_bytes",
            "stderr_sha256",
        ],
    )?;
    for key in ["stdout_sha256", "stderr_sha256"] {
        if !is_digest(str_field(receipt.get("build_output").unwrap(), key)?) {
            return Err("build output digest invalid".into());
        }
    }
    if receipt.get("source_exit_code").and_then(Value::as_u64) != Some(0)
        || receipt.get("miter_exit_code").and_then(Value::as_u64) != Some(0)
    {
        return Err("child process did not exit zero".into());
    }
    if str_field(&receipt, "status")? != expected_status {
        return Err("receipt is not verified-bounded".into());
    }
    if receipt.get("omissions")
        != Some(&json!([
            "unsigned-local-runner",
            "build-script-and-host-state-not-hermetic",
            "no-semantic-proof-beyond-named-finite-domains"
        ]))
    {
        return Err("receipt omissions differ from fixed profile".into());
    }
    for (fragment_key, digest_key) in [
        ("source_fragment", "source_fragment_sha256"),
        ("miter_fragment", "miter_fragment_sha256"),
    ] {
        let canonical =
            serde_json::to_vec(receipt.get(fragment_key).ok_or("missing child fragment")?)
                .map_err(|_| "cannot encode child fragment")?;
        if sha256_hex(&canonical) != str_field(&receipt, digest_key)? {
            return Err("child fragment digest mismatch".into());
        }
    }
    let artifacts = receipt
        .get("artifacts")
        .and_then(Value::as_object)
        .ok_or("artifact inventory is not an object")?;
    if artifacts.len() != 2
        || !artifacts.contains_key(SOURCE_TARGET)
        || !artifacts.contains_key(MITER_TARGET)
    {
        return Err("artifact inventory differs from fixed two-target registry".into());
    }
    for artifact in artifacts.values() {
        check_keys(artifact, &["bytes", "sha256", "target_relative_path"])?;
        let bytes = artifact
            .get("bytes")
            .and_then(Value::as_u64)
            .ok_or("artifact byte count invalid")?;
        let path = str_field(artifact, "target_relative_path")?;
        if bytes == 0
            || bytes > MAX_ARTIFACT
            || !is_digest(str_field(artifact, "sha256")?)
            || path.len() > 1024
            || Path::new(path).is_absolute()
            || Path::new(path).components().any(|c| {
                matches!(
                    c,
                    std::path::Component::ParentDir
                        | std::path::Component::RootDir
                        | std::path::Component::Prefix(_)
                )
            })
        {
            return Err("artifact identity invalid".into());
        }
    }
    let controls = receipt
        .get("controls")
        .and_then(Value::as_object)
        .ok_or("control registry missing")?;
    let semantic_control = controls
        .get("semantic_oracle_mutants")
        .and_then(Value::as_object)
        .ok_or("semantic mutant control missing")?;
    let source_control = controls
        .get("production_source_mutant")
        .and_then(Value::as_object)
        .ok_or("production source mutant missing")?;
    if controls.len() != 2
        || semantic_control.get("id").and_then(Value::as_str) != Some("semantic-oracle-mutants-v1")
        || semantic_control.get("status").and_then(Value::as_str) != Some("detected")
        || source_control.get("id").and_then(Value::as_str)
            != Some("public-api-invert-result-source-mutant-v1")
        || source_control.get("status").and_then(Value::as_str) != Some("detected")
    {
        return Err("fixed mutation control was missing or not detected".into());
    }
    check_keys(
        &Value::Object(controls.clone()),
        &["semantic_oracle_mutants", "production_source_mutant"],
    )?;
    check_keys(
        &Value::Object(semantic_control.clone()),
        &["id", "argv", "exit_code", "status", "stdout", "stderr"],
    )?;
    if semantic_control.get("argv") != Some(&json!(["--exact", CONTROL_TEST, "--nocapture"]))
        || semantic_control.get("exit_code").and_then(Value::as_u64) != Some(0)
    {
        return Err("semantic control command or exit status differs".into());
    }
    check_keys(
        &Value::Object(source_control.clone()),
        &[
            "id",
            "status",
            "base_source_sha256",
            "mutated_source_sha256",
            "test_binary_sha256",
            "argv",
            "exit_code",
            "discriminator",
            "stdout_bytes",
            "stdout_sha256",
            "stderr_bytes",
            "stderr_sha256",
            "stderr_witness",
            "stdout",
            "stderr",
        ],
    )?;
    let runtime_key = "code/packages/rust/regex-engine/src/checked/runtime.rs";
    let expected_mutated_sha = expected_mutated_source_sha256(&root, &input_ids)?;
    if source_control
        .get("base_source_sha256")
        .and_then(Value::as_str)
        != input_ids.get(runtime_key).map(String::as_str)
        || str_field(
            &Value::Object(source_control.clone()),
            "mutated_source_sha256",
        )? != expected_mutated_sha
        || !is_digest(str_field(
            &Value::Object(source_control.clone()),
            "test_binary_sha256",
        )?)
        || source_control.get("exit_code").and_then(Value::as_i64) != Some(101)
        || source_control.get("argv") != Some(&json!(["--exact", MITER_TEST, "--nocapture"]))
        || source_control.get("discriminator").and_then(Value::as_str) != Some(MUTANT_DISCRIMINATOR)
        || source_control.get("stderr_witness").and_then(Value::as_str)
            != Some(MUTANT_DISCRIMINATOR)
    {
        return Err("production source mutant evidence invalid".into());
    }
    for key in ["stdout", "stderr"] {
        check_capture_metadata(
            semantic_control
                .get(key)
                .ok_or("control output metadata missing")?,
        )?;
    }
    for key in ["stdout", "stderr"] {
        let metadata = source_control
            .get(key)
            .ok_or("source-mutant output metadata missing")?;
        check_capture_metadata(metadata)?;
        if metadata
            .get("total_bytes")
            .and_then(Value::as_u64)
            .is_none_or(|n| n > 128 * 1024)
            || !is_digest(str_field(metadata, "sha256")?)
        {
            return Err("source-mutant output exceeds bounds or digest invalid".into());
        }
    }
    for key in ["stdout_bytes", "stderr_bytes"] {
        if source_control
            .get(key)
            .and_then(Value::as_u64)
            .is_none_or(|n| n > 128 * 1024)
        {
            return Err("source-mutant output byte count exceeds bounds".into());
        }
    }
    for key in ["stdout_sha256", "stderr_sha256"] {
        if !is_digest(str_field(&Value::Object(source_control.clone()), key)?) {
            return Err("source-mutant output digest invalid".into());
        }
    }
    if source_control.get("stdout_bytes")
        != source_control
            .get("stdout")
            .and_then(|v| v.get("total_bytes"))
        || source_control.get("stderr_bytes")
            != source_control
                .get("stderr")
                .and_then(|v| v.get("total_bytes"))
        || source_control.get("stdout_sha256")
            != source_control.get("stdout").and_then(|v| v.get("sha256"))
        || source_control.get("stderr_sha256")
            != source_control.get("stderr").and_then(|v| v.get("sha256"))
    {
        return Err("source-mutant output summaries disagree".into());
    }
    for key in [
        "source_stdout",
        "source_stderr",
        "miter_stdout",
        "miter_stderr",
    ] {
        check_capture_metadata(receipt.get(key).ok_or("target output metadata missing")?)?;
    }
    let capture_artifacts = receipt
        .get("capture_artifacts")
        .and_then(Value::as_object)
        .ok_or("capture artifact inventory missing")?;
    if capture_artifacts.len() != 8 {
        return Err("capture artifact inventory differs from fixed registry".into());
    }
    for (key, target, stream, metadata_key) in [
        ("source_stdout", "source", "stdout", "source_stdout"),
        ("source_stderr", "source", "stderr", "source_stderr"),
        ("miter_stdout", "miter", "stdout", "miter_stdout"),
        ("miter_stderr", "miter", "stderr", "miter_stderr"),
    ] {
        let artifact = capture_artifacts
            .get(key)
            .ok_or("capture artifact missing")?;
        check_keys(artifact, &["bytes", "sha256"])?;
        let sidecar = capture_sidecar_path(receipt_path, target, stream)?;
        let bytes = read_bounded(&sidecar, 128 * 1024)?;
        if artifact.get("bytes").and_then(Value::as_u64) != Some(bytes.len() as u64)
            || sha256_hex(&bytes) != str_field(artifact, "sha256")?
        {
            return Err("captured child output sidecar differs".into());
        }
        let metadata = receipt.get(metadata_key).ok_or("output metadata missing")?;
        if metadata.get("retained_bytes").and_then(Value::as_u64) != Some(bytes.len() as u64)
            || metadata.get("sha256").and_then(Value::as_str)
                != Some(str_field(artifact, "sha256")?)
        {
            return Err("captured child output metadata differs".into());
        }
    }
    for (artifact_key, target, stream, control_key, output_key) in [
        (
            "semantic_control_stdout",
            "semantic-control",
            "stdout",
            "semantic_oracle_mutants",
            "stdout",
        ),
        (
            "semantic_control_stderr",
            "semantic-control",
            "stderr",
            "semantic_oracle_mutants",
            "stderr",
        ),
        (
            "source_mutant_stdout",
            "source-mutant-control",
            "stdout",
            "production_source_mutant",
            "stdout",
        ),
        (
            "source_mutant_stderr",
            "source-mutant-control",
            "stderr",
            "production_source_mutant",
            "stderr",
        ),
    ] {
        let artifact = capture_artifacts
            .get(artifact_key)
            .ok_or("control capture artifact missing")?;
        check_keys(artifact, &["bytes", "sha256"])?;
        let sidecar = capture_sidecar_path(receipt_path, target, stream)?;
        let bytes = read_bounded(&sidecar, 128 * 1024)?;
        if artifact.get("bytes").and_then(Value::as_u64) != Some(bytes.len() as u64)
            || sha256_hex(&bytes) != str_field(artifact, "sha256")?
        {
            return Err("captured control output sidecar differs".into());
        }
        if artifact_key == "source_mutant_stderr"
            && !bytes
                .windows(MUTANT_DISCRIMINATOR.len())
                .any(|window| window == MUTANT_DISCRIMINATOR.as_bytes())
        {
            return Err("source-mutant captured stderr lacks its expected witness".into());
        }
        let output = controls
            .get(control_key)
            .and_then(|control| control.get(output_key))
            .ok_or("control output metadata missing")?;
        check_capture_metadata(output)?;
        if output.get("total_bytes").and_then(Value::as_u64) != Some(bytes.len() as u64)
            || output.get("retained_bytes").and_then(Value::as_u64) != Some(bytes.len() as u64)
            || output.get("sha256").and_then(Value::as_str) != Some(str_field(artifact, "sha256")?)
        {
            return Err("control output digest/count differs from captured bytes".into());
        }
    }
    let source_expected = expected_source_identity(root.join(FIXED_PATHS[15]))?;
    let miter_expected = expected_miter_identity()?;
    validate_fragment(
        receipt
            .get("source_fragment")
            .ok_or("missing source fragment")?,
        "source-oracle-v1",
        pins,
        &source_expected,
    )?;
    validate_fragment(
        receipt
            .get("miter_fragment")
            .ok_or("missing miter fragment")?,
        "semantic-miter-v1",
        pins,
        &miter_expected,
    )?;
    if announce && expected_status == "verified-bounded" {
        println!(
            "verified-bounded: two SafeX finite targets, fixed controls, selected input identities and caller pins match"
        );
    }
    Ok(())
}

fn cargo_args() -> Vec<String> {
    let mut args = vec![
        "test".into(),
        "--locked".into(),
        "-p".into(),
        "regex-engine".into(),
        "--no-run".into(),
        "--message-format=json".into(),
        "--test".into(),
        SOURCE_TARGET.into(),
        "--test".into(),
        MITER_TARGET.into(),
    ];
    for package in [
        "regex-engine",
        "regex",
        "regex-automata",
        "regex-syntax",
        "aho-corasick",
        "memchr",
    ] {
        for (key, value) in [
            ("opt-level", "2"),
            ("debug-assertions", "true"),
            ("overflow-checks", "true"),
        ] {
            args.extend([
                "--config".into(),
                format!("profile.test.package.{package}.{key}={value}"),
            ]);
        }
    }
    args
}

fn build_environment(pins: &Pins, target: &Path) -> Result<Value, String> {
    let home = std::env::var_os("HOME").ok_or("HOME must be supplied by caller")?;
    let cargo_home =
        std::env::var_os("CARGO_HOME").ok_or("CARGO_HOME must be supplied by caller")?;
    let rustup_home =
        std::env::var_os("RUSTUP_HOME").ok_or("RUSTUP_HOME must be supplied by caller")?;
    let rustc = pins.rustc.clone();
    let path = controlled_path(pins)?;
    Ok(
        json!({"HOME":home.to_string_lossy(),"CARGO_HOME":cargo_home.to_string_lossy(),"RUSTUP_HOME":rustup_home.to_string_lossy(),"RUSTC":rustc.display().to_string(),"PATH":path,"CARGO_TARGET_DIR":target.canonicalize().unwrap_or_else(|_|target.to_path_buf()).display().to_string(),"CARGO_TERM_COLOR":"never"}),
    )
}

fn controlled_path(pins: &Pins) -> Result<String, String> {
    let rustc = pins.rustc.clone();
    let parent = rustc
        .parent()
        .ok_or("pinned rustc has no parent directory")?;
    let value = std::env::join_paths([
        parent.as_os_str(),
        std::ffi::OsStr::new("/usr/bin"),
        std::ffi::OsStr::new("/bin"),
    ])
    .map_err(|_| "could not form controlled PATH")?;
    Ok(value.to_string_lossy().to_string())
}

fn cargo_build(pins: &Pins, root: &Path, target: &Path) -> Result<(Vec<u8>, Value), String> {
    let cargo_home = std::env::var_os("CARGO_HOME").ok_or("CARGO_HOME must be set by caller")?;
    let rustup_home = std::env::var_os("RUSTUP_HOME").ok_or("RUSTUP_HOME must be set by caller")?;
    let home = std::env::var_os("HOME").ok_or("HOME must be set by caller")?;
    let rust_bin = pins.rustc.clone();
    let rust_bin = rust_bin
        .parent()
        .ok_or("pinned rustc has no parent directory")?;
    let path = std::env::join_paths([
        rust_bin.as_os_str(),
        std::ffi::OsStr::new("/usr/bin"),
        std::ffi::OsStr::new("/bin"),
    ])
    .map_err(|_| "could not form controlled PATH")?;
    let mut command = Command::new(&pins.cargo);
    command
        .args(cargo_args())
        .current_dir(root.join("code/packages/rust"))
        .env_clear()
        .env("HOME", home)
        .env("PATH", path)
        .env("RUSTUP_HOME", rustup_home)
        .env("CARGO_TARGET_DIR", target)
        .env("RUSTC", &pins.rustc)
        .env("CARGO_HOME", cargo_home)
        .env("CARGO_TERM_COLOR", "never");
    let result = run_bounded(command, Duration::from_secs(300), MAX_CARGO_JSON, 64 * 1024)?;
    if !result.status.success() {
        return Err("fixed Cargo build failed".into());
    }
    if result.stdout.over_cap || result.stderr.over_cap {
        return Err("Cargo output cap exceeded".into());
    }
    let output = json!({
        "stdout_bytes": result.stdout.total,
        "stdout_sha256": result.stdout.digest,
        "stderr_bytes": result.stderr.total,
        "stderr_sha256": result.stderr.digest
    });
    Ok((result.stdout.bytes, output))
}

fn parse_cargo_artifacts(
    output: &[u8],
    target_dir: &Path,
    root: &Path,
) -> Result<BTreeMap<&'static str, PathBuf>, String> {
    let mut found = BTreeMap::new();
    let mut records = 0usize;
    let mut finished = false;
    for line in output
        .split(|b| *b == b'\n')
        .filter(|line| !line.is_empty())
    {
        records += 1;
        if records > 4096 || line.len() > MAX_CARGO_LINE {
            return Err("Cargo JSONL record cap exceeded".into());
        }
        safex_receipt::strict_json_preflight(line, MAX_CARGO_LINE)?;
        let value: Value = serde_json::from_slice(line).map_err(|_| "invalid Cargo JSON record")?;
        match value.get("reason").and_then(Value::as_str) {
            Some("build-finished") => {
                finished = value.get("success").and_then(Value::as_bool) == Some(true)
            }
            Some("compiler-artifact") => {
                let Some(target) = value.get("target") else {
                    continue;
                };
                let name = target.get("name").and_then(Value::as_str).unwrap_or("");
                let selected = match name {
                    SOURCE_TARGET => Some(SOURCE_TARGET),
                    MITER_TARGET => Some(MITER_TARGET),
                    _ => None,
                };
                if let Some(selected) = selected {
                    let package_path = root
                        .join("code/packages/rust/regex-engine")
                        .canonicalize()
                        .map_err(|_| "regex-engine package root unavailable")?;
                    let expected_package_id =
                        format!("path+file://{}#0.6.0", package_path.display());
                    if value.get("package_id").and_then(Value::as_str)
                        != Some(expected_package_id.as_str())
                    {
                        return Err("selected Cargo artifact package ID mismatch".into());
                    }
                    if !target
                        .get("kind")
                        .and_then(Value::as_array)
                        .is_some_and(|k| k.iter().any(|v| v.as_str() == Some("test")))
                    {
                        return Err("selected Cargo artifact kind mismatch".into());
                    }
                    if !value
                        .get("features")
                        .and_then(Value::as_array)
                        .is_some_and(|f| f.is_empty())
                    {
                        return Err("unexpected feature on selected Cargo artifact".into());
                    }
                    let executable = PathBuf::from(
                        value
                            .get("executable")
                            .and_then(Value::as_str)
                            .ok_or("selected test executable missing")?,
                    );
                    let metadata = fs::symlink_metadata(&executable)
                        .map_err(|_| "Cargo artifact metadata unavailable")?;
                    if metadata.file_type().is_symlink()
                        || !metadata.is_file()
                        || metadata.len() > MAX_ARTIFACT
                    {
                        return Err("Cargo artifact type/size invalid".into());
                    }
                    let canonical = executable
                        .canonicalize()
                        .map_err(|_| "Cargo artifact path cannot be resolved")?;
                    let target_root = target_dir
                        .canonicalize()
                        .map_err(|_| "unique target directory missing")?;
                    if !canonical.starts_with(&target_root) {
                        return Err("Cargo artifact escapes unique target directory".into());
                    }
                    if found.insert(selected, canonical).is_some() {
                        return Err("duplicate selected Cargo artifact".into());
                    }
                }
            }
            _ => {}
        }
    }
    if !finished || found.len() != 2 {
        return Err("Cargo JSON did not yield exactly the two fixed targets".into());
    }
    Ok(found)
}

fn run_test(
    binary: &Path,
    test: &str,
    target_id: &str,
    fragment_path: &Path,
) -> Result<TestRun, String> {
    let mut command = Command::new(binary);
    command
        .args(["--exact", test, "--nocapture"])
        .env("SAFEX12_FRAGMENT_PATH", fragment_path)
        .env_clear()
        .env("SAFEX12_FRAGMENT_PATH", fragment_path);
    let result = run_bounded(command, Duration::from_secs(120), 128 * 1024, 128 * 1024)?;
    if !result.status.success() {
        return Err(format!("fixed target {target_id} exited nonzero"));
    }
    if result.stdout.over_cap || result.stderr.over_cap {
        return Err(format!("fixed target {target_id} exceeded output cap"));
    }
    let bytes = read_bounded(fragment_path, 256 * 1024)?;
    safex_receipt::strict_json_preflight(&bytes, 256 * 1024)?;
    let fragment =
        serde_json::from_slice(&bytes).map_err(|_| format!("{target_id} fragment malformed"))?;
    Ok(TestRun {
        fragment,
        exit_code: result
            .status
            .code()
            .ok_or("child exit status unavailable")? as u64,
        stdout: result.stdout,
        stderr: result.stderr,
    })
}

fn run_control(binary: &Path, test: &str) -> Result<ControlRun, String> {
    let mut command = Command::new(binary);
    command.args(["--exact", test, "--nocapture"]).env_clear();
    let result = run_bounded(command, Duration::from_secs(120), 128 * 1024, 128 * 1024)?;
    if !result.status.success() {
        return Err("fixed semantic mutation control failed".into());
    }
    if result.stdout.over_cap || result.stderr.over_cap {
        return Err("control output cap exceeded".into());
    }
    let record = json!({"id":"semantic-oracle-mutants-v1","argv":["--exact",test,"--nocapture"],"exit_code":0,"status":"detected","stdout":capture_metadata(&result.stdout),"stderr":capture_metadata(&result.stderr)});
    Ok(ControlRun {
        record,
        stdout: result.stdout,
        stderr: result.stderr,
    })
}

fn run_source_mutant_control(pins: &Pins, root: &Path, temp: &Path) -> Result<ControlRun, String> {
    let worktree = temp.join("source-mutant-worktree");
    let target = temp.join("source-mutant-target");
    create_private_dir(&target).map_err(|error| error.to_string())?;
    git_worktree(pins, root, &worktree, "add")?;
    let mut restoration: Option<(PathBuf, Vec<u8>, String)> = None;
    let setup = (|| -> Result<ControlRun, String> {
        git_worktree(pins, &worktree, &worktree, "sparse-init")?;
        git_worktree(pins, &worktree, &worktree, "checkout")?;
        let file = worktree.join(MUTANT_PATH);
        let original = read_bounded(&file, MAX_INPUT_FILE)?;
        let original_sha = sha256_hex(&original);
        restoration = Some((file.clone(), original.clone(), original_sha.clone()));
        let source =
            String::from_utf8(original.clone()).map_err(|_| "mutation source not UTF-8")?;
        if source.matches(MUTANT_ANCHOR).count() != 1 {
            return Err("registered production mutant anchor changed".into());
        }
        let mutated = source
            .replacen(MUTANT_ANCHOR, MUTANT_REPLACEMENT, 1)
            .into_bytes();
        fs::write(&file, &mutated).map_err(|error| error.to_string())?;
        let mutant_sha = sha256_hex(&mutated);
        let (cargo_json, _) = cargo_build(pins, &worktree, &target)?;
        let artifacts = parse_cargo_artifacts(&cargo_json, &target, &worktree)?;
        let result = run_bounded(
            {
                let mut command = Command::new(&artifacts[MITER_TARGET]);
                command
                    .args(["--exact", MITER_TEST, "--nocapture"])
                    .env_clear();
                command
            },
            Duration::from_secs(180),
            128 * 1024,
            128 * 1024,
        )?;
        let diagnostic = String::from_utf8_lossy(&result.stderr.bytes);
        if result.status.success() || !diagnostic.contains(MUTANT_DISCRIMINATOR) {
            return Err(
                "registered public-API source mutant was not detected at its discriminator".into(),
            );
        }
        let artifact_sha = hash_file(&artifacts[MITER_TARGET], MAX_ARTIFACT)?;
        let record = json!({
            "id":MUTANT_ID,
            "status":"detected",
            "base_source_sha256":original_sha,
            "mutated_source_sha256":mutant_sha,
            "test_binary_sha256":artifact_sha,
            "argv":["--exact",MITER_TEST,"--nocapture"],
            "exit_code":result.status.code(),
            "discriminator":MUTANT_DISCRIMINATOR,
            "stderr_witness":MUTANT_DISCRIMINATOR,
            "stdout_bytes":result.stdout.total,
            "stdout_sha256":result.stdout.digest,
            "stderr_bytes":result.stderr.total,
            "stderr_sha256":result.stderr.digest,
            "stdout":capture_metadata(&result.stdout),
            "stderr":capture_metadata(&result.stderr)
        });
        Ok(ControlRun {
            record,
            stdout: result.stdout,
            stderr: result.stderr,
        })
    })();
    let restoration_result = restoration.map_or(Ok(()), |(file, original, expected_sha)| {
        restore_mutant_source(&file, &original, &expected_sha)
    });
    let cleanup_result = git_worktree(pins, root, &worktree, "remove");
    finish_mutant_control(setup, restoration_result, cleanup_result)
}

fn restore_mutant_source(file: &Path, original: &[u8], expected_sha: &str) -> Result<(), String> {
    fs::write(file, original)
        .map_err(|error| format!("mutant source restoration failed: {error}"))?;
    if hash_file(file, MAX_INPUT_FILE)? != expected_sha {
        return Err("mutant source restoration failed: restored hash mismatch".into());
    }
    Ok(())
}

fn finish_mutant_control<T>(
    setup: Result<T, String>,
    restoration: Result<(), String>,
    cleanup: Result<(), String>,
) -> Result<T, String> {
    let mut errors = Vec::new();
    if let Err(error) = &setup {
        errors.push(format!("mutant control failed: {error}"));
    }
    if let Err(error) = restoration {
        errors.push(error);
    }
    if let Err(error) = cleanup {
        errors.push(format!("mutant control cleanup failed: {error}"));
    }
    if errors.is_empty() {
        setup
    } else {
        Err(errors.join("; "))
    }
}

fn expected_mutated_source_sha256(
    root: &Path,
    input_ids: &BTreeMap<String, String>,
) -> Result<String, String> {
    let path = root.join(MUTANT_PATH);
    let bytes = read_bounded(&path, MAX_INPUT_FILE)?;
    let base_digest = sha256_hex(&bytes);
    if input_ids.get(MUTANT_PATH) != Some(&base_digest) {
        return Err("trusted runtime source identity unavailable for mutant derivation".into());
    }
    let source = std::str::from_utf8(&bytes).map_err(|_| "trusted runtime source is not UTF-8")?;
    if source.matches(MUTANT_ANCHOR).count() != 1 {
        return Err("registered source mutant does not uniquely apply".into());
    }
    Ok(sha256_hex(
        source
            .replacen(MUTANT_ANCHOR, MUTANT_REPLACEMENT, 1)
            .as_bytes(),
    ))
}

fn git_worktree(pins: &Pins, repo: &Path, path: &Path, operation: &str) -> Result<(), String> {
    let empty = fresh_dir("safex12-hooks")?;
    let mut command = Command::new("git");
    match operation {
        "add" => {
            command
                .args(["-c", "core.fsmonitor=false"])
                .arg("-c")
                .arg(format!("core.hooksPath={}", empty.display()))
                .args(["worktree", "add", "--detach", "--no-checkout"])
                .arg(path)
                .arg(&pins.commit)
                .current_dir(repo);
        }
        "sparse-init" => {
            command
                .arg("-C")
                .arg(repo)
                .args(["sparse-checkout", "init", "--cone"]);
        }
        "checkout" => {
            command.arg("-C").arg(repo).args([
                "sparse-checkout",
                "set",
                "code/packages/rust",
                "code/specs",
            ]);
            let output = run_git(command)?;
            if !output.status.success() {
                return Err("mutant worktree sparse-checkout failed".into());
            }
            let mut command = Command::new("git");
            command
                .args(["-c", "core.fsmonitor=false"])
                .arg("-c")
                .arg(format!("core.hooksPath={}", empty.display()))
                .arg("-C")
                .arg(repo)
                .args(["checkout", "--detach"])
                .arg(&pins.commit);
            let result = finish_git(command);
            let _ = fs::remove_dir(empty);
            return result;
        }
        "remove" => {
            command
                .args(["-c", "core.fsmonitor=false"])
                .arg("-c")
                .arg(format!("core.hooksPath={}", empty.display()))
                .args(["worktree", "remove"])
                .arg(path)
                .current_dir(repo);
        }
        _ => return Err("unknown fixed worktree operation".into()),
    }
    let result = finish_git(command);
    let _ = fs::remove_dir(empty);
    result
}

fn run_git(mut command: Command) -> Result<ProcessResult, String> {
    command
        .env_clear()
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null");
    if let Some(value) = std::env::var_os("PATH") {
        command.env("PATH", value);
    }
    run_bounded(command, Duration::from_secs(30), 1024 * 1024, 1024 * 1024)
}

fn finish_git(command: Command) -> Result<(), String> {
    let result = run_git(command)?;
    if result.status.success() {
        Ok(())
    } else {
        Err("fixed Git worktree command failed".into())
    }
}

fn capture_metadata(capture: &Captured) -> Value {
    json!({"total_bytes":capture.total,"sha256":capture.digest,"retained_prefix_bytes":capture.prefix_bytes,"retained_suffix_bytes":capture.suffix_bytes,"retained_bytes":capture.bytes.len(),"over_cap":capture.over_cap})
}

fn check_capture_metadata(value: &Value) -> Result<(), String> {
    check_keys(
        value,
        &[
            "total_bytes",
            "sha256",
            "retained_prefix_bytes",
            "retained_suffix_bytes",
            "retained_bytes",
            "over_cap",
        ],
    )?;
    let total = value
        .get("total_bytes")
        .and_then(Value::as_u64)
        .ok_or("captured output total invalid")?;
    let prefix = value
        .get("retained_prefix_bytes")
        .and_then(Value::as_u64)
        .ok_or("captured prefix count invalid")?;
    let suffix = value
        .get("retained_suffix_bytes")
        .and_then(Value::as_u64)
        .ok_or("captured suffix count invalid")?;
    let retained = value
        .get("retained_bytes")
        .and_then(Value::as_u64)
        .ok_or("captured byte count invalid")?;
    if total > 128 * 1024
        || prefix > 64 * 1024
        || suffix > 64 * 1024
        || prefix + suffix != retained
        || retained != total
        || value.get("over_cap").and_then(Value::as_bool) != Some(false)
        || !is_digest(str_field(value, "sha256")?)
    {
        return Err("captured output exceeds bounds or is inconsistent".into());
    }
    Ok(())
}

fn capture_sidecar_path(receipt: &Path, target: &str, stream: &str) -> Result<PathBuf, String> {
    let mut name = receipt
        .file_name()
        .ok_or("receipt path has no filename")?
        .to_os_string();
    name.push(format!(".{target}.{stream}.capture"));
    Ok(receipt
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(name))
}

fn write_capture_artifact(
    receipt: &Path,
    target: &str,
    stream: &str,
    capture: &Captured,
) -> Result<Value, String> {
    let path = capture_sidecar_path(receipt, target, stream)?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    output
        .write_all(&capture.bytes)
        .map_err(|e| e.to_string())?;
    output.sync_all().map_err(|e| e.to_string())?;
    Ok(json!({"bytes":capture.bytes.len(),"sha256":sha256_hex(&capture.bytes)}))
}

fn validate_fragment(
    value: &Value,
    target: &str,
    pins: &Pins,
    expected: &ExpectedDomain,
) -> Result<(), String> {
    check_keys(
        value,
        &[
            "schema",
            "target_id",
            "profile_id",
            "profile_sha256",
            "row_count",
            "counters",
            "row_identity_digest",
            "row_identity_encoding",
            "outcome_digest",
            "outcome_encoding",
            "witnesses",
            "witness_truncation_count",
            "loop_state",
            "omissions",
        ],
    )?;
    if str_field(value, "schema")? != "safex-target-report-v1"
        || str_field(value, "target_id")? != target
        || str_field(value, "profile_id")? != pins.profile
    {
        return Err("fragment identity mismatch".into());
    }
    if str_field(value, "profile_sha256")? != expected_profile_sha()? {
        return Err("fragment profile digest mismatch".into());
    }
    if value.get("row_count").and_then(Value::as_u64) != Some(expected.row_count)
        || str_field(value, "row_identity_digest")? != expected.identity_digest
    {
        return Err("fragment row domain mismatch".into());
    }
    if !is_digest(str_field(value, "outcome_digest")?)
        || str_field(value, "outcome_encoding")? != "length-prefixed-utf8-v1"
        || str_field(value, "row_identity_encoding")? != "length-prefixed-utf8-v1"
    {
        return Err("fragment digest encoding invalid".into());
    }
    if str_field(value, "loop_state")? != "finished" {
        return Err("fragment loop incomplete".into());
    }
    let observed = value
        .get("counters")
        .and_then(Value::as_object)
        .ok_or("fragment counters are not an object")?;
    if observed.len() != expected.counters.len()
        || observed
            .iter()
            .any(|(key, value)| value.as_u64() != expected.counters.get(key).copied())
    {
        return Err("fragment counters differ from trusted finite domain".into());
    }
    let witnesses = value
        .get("witnesses")
        .and_then(Value::as_array)
        .ok_or("fragment witnesses invalid")?;
    if witnesses.len() > 16
        || witnesses
            .iter()
            .any(|w| w.as_str().is_none_or(|s| s.len() > 4096))
        || value
            .get("witness_truncation_count")
            .and_then(Value::as_u64)
            .is_none()
    {
        return Err("fragment witness/omission schema invalid".into());
    }
    let omissions = if target == "source-oracle-v1" {
        json!([
            "outcome-digest-is-trusted-harness-observation",
            "bounded-token-sequences-only"
        ])
    } else {
        json!([
            "outcome-digest-is-trusted-harness-observation",
            "bounded-ast-and-input-domain-only"
        ])
    };
    if value.get("omissions") != Some(&omissions) {
        return Err("fragment omissions differ from required profile".into());
    }
    Ok(())
}

fn expected_profile_sha() -> Result<String, String> {
    let root = repo_root()?;
    let bytes = read_bounded(&root.join(FIXED_PATHS[12]), MAX_INPUT_FILE)?;
    Ok(sha256_hex(&bytes))
}

fn expected_source_identity(fixture_path: PathBuf) -> Result<ExpectedDomain, String> {
    let fixture = read_bounded(&fixture_path, MAX_INPUT_FILE)?;
    let text = std::str::from_utf8(&fixture).map_err(|_| "fixture is not UTF-8")?;
    let domain = safex_source::load_domain(text);
    let mut builder = safex_receipt::FragmentBuilder::new(
        "source-oracle-v1",
        PROFILE_ID,
        expected_profile_sha()?,
    );
    for case in &domain.cases {
        let indices = case
            .token_indices
            .iter()
            .flat_map(|index| (*index as u64).to_le_bytes())
            .collect::<Vec<_>>();
        builder.row(&[indices.as_slice(), case.source.as_bytes()], b"");
    }
    let mut recognized = 0u64;
    let mut unsupported = 0u64;
    let mut invalid = 0u64;
    for case in &domain.cases {
        match safex_source::recognize(&case.source) {
            Ok(_) => recognized += 1,
            Err(safex_source::ParseError::Rejected(safex_source::Reject::UnsupportedConstruct)) => {
                unsupported += 1
            }
            Err(safex_source::ParseError::Rejected(safex_source::Reject::InvalidSyntax)) => {
                invalid += 1
            }
            Err(safex_source::ParseError::ResourceLimit(_)) => {
                return Err("trusted source recognizer hit its limit".into());
            }
        }
    }
    let counters = BTreeMap::from([
        ("unique_sources".to_owned(), domain.distinct_sources as u64),
        ("recognized".to_owned(), recognized),
        ("compile_accepted".to_owned(), recognized),
        ("compile_resource_refusal".to_owned(), 0),
        ("unsupported".to_owned(), unsupported),
        ("invalid_syntax".to_owned(), invalid),
        ("recognizer_resource_refusal".to_owned(), 0),
        ("sequence_attempts".to_owned(), domain.cases.len() as u64),
        ("compiler_comparisons".to_owned(), domain.cases.len() as u64),
        (
            "semantic_comparisons".to_owned(),
            recognized * safex_model::input_domain().len() as u64 * 2,
        ),
        ("mismatches".to_owned(), 0),
    ]);
    Ok(ExpectedDomain {
        row_count: domain.cases.len() as u64,
        identity_digest: builder.row_identity_digest(),
        counters,
    })
}

fn expected_miter_identity() -> Result<ExpectedDomain, String> {
    let asts = safex_model::ast_domain();
    let inputs = safex_model::input_domain();
    let mut builder = safex_receipt::FragmentBuilder::new(
        "semantic-miter-v1",
        PROFILE_ID,
        expected_profile_sha()?,
    );
    for (index, ast) in asts.iter().enumerate() {
        let source = ast.source();
        for input in &inputs {
            let text = input.iter().collect::<String>();
            for mode in [safex_model::Mode::FullMatch, safex_model::Mode::Search] {
                let index = (index as u64).to_le_bytes();
                let mode = match mode {
                    safex_model::Mode::FullMatch => b"full".as_slice(),
                    safex_model::Mode::Search => b"search".as_slice(),
                };
                builder.row(&[&index, source.as_bytes(), text.as_bytes(), mode], b"");
            }
        }
    }
    let mut counters = BTreeMap::new();
    counters.insert("compile_attempts".to_owned(), asts.len() as u64);
    for (id, count) in safex_model::per_id_counts(&asts) {
        counters.insert(format!("construct:{id}"), count as u64);
    }
    let comparisons = (asts.len() * inputs.len() * 2) as u64;
    counters.insert("agreements".to_owned(), comparisons);
    counters.insert("model_evaluations".to_owned(), comparisons);
    counters.insert("match_calls".to_owned(), comparisons);
    counters.insert("comparisons".to_owned(), comparisons);
    counters.insert("unique_ast_count".to_owned(), asts.len() as u64);
    counters.insert("input_domain_count".to_owned(), inputs.len() as u64);
    let model_work = asts
        .iter()
        .map(|ast| {
            inputs
                .iter()
                .map(|input| {
                    ast.evaluate(input, safex_model::Mode::FullMatch).work
                        + ast.evaluate(input, safex_model::Mode::Search).work
                })
                .sum::<u64>()
        })
        .sum::<u64>();
    counters.insert("model_work".to_owned(), model_work);
    counters.insert("mismatches".to_owned(), 0);
    Ok(ExpectedDomain {
        row_count: comparisons,
        identity_digest: builder.row_identity_digest(),
        counters,
    })
}

fn input_inventory(
    root: &Path,
    external_pins: &BTreeMap<PathBuf, String>,
) -> Result<BTreeMap<String, String>, String> {
    let mut paths = BTreeSet::new();
    for item in FIXED_PATHS {
        let path = root.join(item);
        if path.is_file() {
            paths.insert(path);
        } else if path.is_dir() {
            collect_files(&path, &mut paths, 0)?;
        } else {
            return Err(format!("required input missing: {item}"));
        }
    }
    let mut total = 0u64;
    let mut result = BTreeMap::new();
    for path in paths {
        let rel = path
            .strip_prefix(root)
            .map_err(|_| "selected input outside repository")?
            .to_string_lossy()
            .replace('\\', "/");
        let bytes = read_bounded(&path, MAX_INPUT_FILE)?;
        total = total
            .checked_add(bytes.len() as u64)
            .ok_or("input total overflow")?;
        if total > MAX_INPUT_TOTAL || result.len() >= MAX_FILES {
            return Err("input inventory cap exceeded".into());
        }
        result.insert(rel, sha256_hex(&bytes));
    }
    let cargo_home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .ok_or("CARGO_HOME must be explicitly set by caller")?;
    let rustup_home = std::env::var_os("RUSTUP_HOME")
        .map(PathBuf::from)
        .ok_or("RUSTUP_HOME must be explicitly set by caller")?;
    result.insert(
        "environment:CARGO_HOME".into(),
        cargo_home.display().to_string(),
    );
    result.insert(
        "environment:RUSTUP_HOME".into(),
        rustup_home.display().to_string(),
    );
    let home = std::env::var_os("HOME").ok_or("HOME must be explicitly set by caller")?;
    result.insert(
        "environment:HOME".into(),
        PathBuf::from(home).display().to_string(),
    );
    let args = cargo_args();
    let mut cli_origin = 0usize;
    for pair in args.windows(2) {
        if pair[0] == "--config" {
            result.insert(format!("cargo-cli-config:{cli_origin}"), pair[1].clone());
            cli_origin += 1;
        }
    }
    let mut external_seen = 0usize;
    let mut external_used = BTreeSet::new();
    for origin in config_candidates(root, &cargo_home) {
        external_seen += 1;
        if external_seen > 256 {
            return Err("external origin cap exceeded".into());
        }
        if !origin.exists() {
            result.insert(
                format!("cargo-config-origin:{}", origin.display()),
                "absent".into(),
            );
            continue;
        }
        let origin_meta = fs::symlink_metadata(&origin)
            .map_err(|_| "Cargo config origin metadata unavailable")?;
        if origin_meta.file_type().is_symlink() || !origin_meta.is_file() {
            return Err("Cargo config origin is not a regular non-symlink file".into());
        }
        let canonical = origin
            .canonicalize()
            .map_err(|_| "Cargo config origin unresolved")?;
        let bytes = read_bounded(&canonical, MAX_INPUT_FILE)?;
        let observed = sha256_hex(&bytes);
        total = total
            .checked_add(bytes.len() as u64)
            .ok_or("input total overflow")?;
        if total > MAX_INPUT_TOTAL {
            return Err("source/config input byte cap exceeded".into());
        }
        let identity = if canonical.starts_with(root) {
            let rel = canonical
                .strip_prefix(root)
                .map_err(|_| "in-repository config path invalid")?
                .to_string_lossy()
                .replace('\\', "/");
            if !result.contains_key(&rel) {
                result.insert(rel.clone(), observed.clone());
            }
            format!("cargo-config-origin:{rel}")
        } else {
            let expected = external_pins
                .get(&canonical)
                .ok_or("present external Cargo config lacks caller SHA-256 pin")?;
            if *expected != observed {
                return Err("external Cargo config pin mismatch".into());
            }
            external_used.insert(canonical.clone());
            format!("cargo-config-origin:{}", canonical.display())
        };
        result.insert(identity, format!("sha256:{observed}"));
    }
    if external_used.len() != external_pins.len() {
        return Err("external pin path is not a discovered present Cargo config origin".into());
    }
    if result.len() > MAX_FILES + 256 {
        return Err("input identity entry cap exceeded".into());
    }
    Ok(result)
}

fn collect_files(dir: &Path, files: &mut BTreeSet<PathBuf>, depth: usize) -> Result<(), String> {
    if depth > 32 {
        return Err("source tree nesting cap exceeded".into());
    }
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        if files.len() > MAX_FILES {
            return Err("source file cap exceeded".into());
        }
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if meta.file_type().is_symlink() {
            return Err("symlink in selected input tree".into());
        }
        if meta.is_dir() {
            collect_files(&path, files, depth + 1)?;
        } else if meta.is_file() {
            files.insert(path);
        }
    }
    Ok(())
}

fn config_candidates(root: &Path, cargo_home: &Path) -> Vec<PathBuf> {
    let cwd = root.join("code/packages/rust");
    let mut dirs = Vec::new();
    let mut current = Some(cwd.as_path());
    while let Some(dir) = current {
        dirs.push(dir.to_path_buf());
        if dir == Path::new("/") {
            break;
        }
        current = dir.parent();
    }
    let mut result = Vec::new();
    for dir in dirs {
        result.push(dir.join(".cargo/config"));
        result.push(dir.join(".cargo/config.toml"));
    }
    result.push(cargo_home.join("config"));
    result.push(cargo_home.join("config.toml"));
    result
}

fn git_clean_check(root: &Path, commit: &str) -> Result<(), String> {
    let sandbox = fresh_dir("safex12-git-config")?;
    let global = sandbox.join("empty-global-config");
    let hooks = sandbox.join("empty-hooks");
    File::create(&global).map_err(|e| e.to_string())?;
    create_private_dir(&hooks).map_err(|e| e.to_string())?;
    let result = (|| -> Result<(), String> {
        let mut env = std::env::vars_os()
            .filter(|(key, _)| !key.to_string_lossy().starts_with("GIT_"))
            .collect::<Vec<_>>();
        env.push((OsString::from("GIT_CONFIG_NOSYSTEM"), OsString::from("1")));
        env.push((
            OsString::from("GIT_CONFIG_GLOBAL"),
            global.as_os_str().to_owned(),
        ));
        let hooks_config = format!("core.hooksPath={}", hooks.display());
        let common = ["-c", "core.fsmonitor=false", "-c", "diff.external=", "-c"];
        let mut rev = Command::new("git");
        rev.env_clear()
            .args(["--no-pager"])
            .args(common)
            .arg(&hooks_config)
            .args(["rev-parse", "--verify", "--end-of-options"])
            .arg(format!("{commit}^{{commit}}"))
            .current_dir(root);
        for (k, v) in &env {
            rev.env(k, v);
        }
        let result = run_bounded(rev, Duration::from_secs(5), 1024 * 1024, 1024 * 1024)?;
        if !result.status.success()
            || String::from_utf8_lossy(&result.stdout.bytes).trim() != commit
        {
            return Err("caller commit is not the exact resolved full SHA".into());
        }
        let mut diff = Command::new("git");
        diff.env_clear()
            .args(["--no-pager"])
            .args(common)
            .arg(&hooks_config)
            .args([
                "diff",
                "--quiet",
                "--no-ext-diff",
                "--no-textconv",
                commit,
                "--",
            ])
            .args(FIXED_PATHS)
            .args(OPTIONAL_GIT_PATHS)
            .current_dir(root);
        for (k, v) in &env {
            diff.env(k, v);
        }
        let result = run_bounded(diff, Duration::from_secs(5), 1024 * 1024, 1024 * 1024)?;
        if !result.status.success() {
            return Err("selected tracked inputs are dirty or Git diff failed".into());
        }
        let mut untracked = Command::new("git");
        untracked
            .env_clear()
            .args(["--no-pager"])
            .args(common)
            .arg(&hooks_config)
            .args(["ls-files", "--others", "--"])
            .args(FIXED_PATHS)
            .args(OPTIONAL_GIT_PATHS)
            .current_dir(root);
        for (k, v) in &env {
            untracked.env(k, v);
        }
        let result = run_bounded(untracked, Duration::from_secs(5), 1024 * 1024, 1024 * 1024)?;
        if !result.status.success() || !result.stdout.bytes.is_empty() {
            return Err("selected inputs include untracked files or Git query failed".into());
        }
        Ok(())
    })();
    fs::remove_dir_all(&sandbox).map_err(|error| format!("Git sandbox cleanup failed: {error}"))?;
    result
}

fn verify_binary_pin(path: &Path, expected: &str) -> Result<(), String> {
    let canonical = path
        .canonicalize()
        .map_err(|_| "pinned tool binary path unresolved")?;
    let actual = hash_file(&canonical, MAX_ARTIFACT)?;
    if actual != expected {
        return Err("tool binary does not match caller SHA-256 pin".into());
    }
    Ok(())
}

fn query_version(path: &Path, args: &[&str], expected: &str) -> Result<Value, String> {
    let mut command = Command::new(path);
    command.args(args).env_clear();
    if let Some(home) = std::env::var_os("HOME") {
        command.env("HOME", home);
    }
    if let Some(rustup) = std::env::var_os("RUSTUP_HOME") {
        command.env("RUSTUP_HOME", rustup);
    }
    if let Some(cargo_home) = std::env::var_os("CARGO_HOME") {
        command.env("CARGO_HOME", cargo_home);
    }
    if let Some(path) = std::env::var_os("PATH") {
        command.env("PATH", path);
    }
    let result = run_bounded(command, Duration::from_secs(10), 64 * 1024, 64 * 1024)?;
    if !result.status.success() || result.stdout.over_cap || result.stderr.over_cap {
        return Err("tool version query failed".into());
    }
    let text =
        String::from_utf8(result.stdout.bytes).map_err(|_| "tool version output is not UTF-8")?;
    let digest = sha256_hex(text.trim().as_bytes());
    if digest != expected {
        return Err("tool version output differs from caller pin".into());
    }
    Ok(json!({"text":text.trim(),"sha256":digest}))
}

fn version_record_matches(value: Option<&Value>, expected: &str) -> bool {
    let Some(value) = value else {
        return false;
    };
    let Ok(text) = str_field(value, "text") else {
        return false;
    };
    let Ok(digest) = str_field(value, "sha256") else {
        return false;
    };
    text.len() <= 4096
        && is_digest(digest)
        && digest == expected
        && sha256_hex(text.as_bytes()) == expected
}

fn fresh_dir(prefix: &str) -> Result<PathBuf, String> {
    let path = std::env::temp_dir().join(format!(
        "{prefix}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos()
    ));
    create_private_dir(&path).map_err(|e| e.to_string())?;
    Ok(path)
}

fn create_private_dir(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700);
        builder.create(path)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Err(std::io::Error::new(
            ErrorKind::Unsupported,
            "private directory creation is unsupported on this platform",
        ))
    }
}

fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > limit {
        return Err("bounded file type/size check failed".into());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    File::open(path)
        .map_err(|e| e.to_string())?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit {
        return Err("bounded file grew beyond limit".into());
    }
    Ok(bytes)
}

struct ProcessResult {
    status: ExitStatus,
    stdout: Captured,
    stderr: Captured,
}
fn run_bounded(
    command: Command,
    timeout: Duration,
    stdout_cap: usize,
    stderr_cap: usize,
) -> Result<ProcessResult, String> {
    #[cfg(target_os = "linux")]
    {
        run_bounded_linux(command, timeout, stdout_cap, stderr_cap)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (command, timeout, stdout_cap, stderr_cap);
        Err("Unknown: bounded process-group pipe handling is supported only on Linux".into())
    }
}

#[cfg(target_os = "linux")]
fn run_bounded_linux(
    mut command: Command,
    timeout: Duration,
    stdout_cap: usize,
    stderr_cap: usize,
) -> Result<ProcessResult, String> {
    use std::os::fd::AsRawFd;
    use std::os::unix::process::CommandExt;

    const POLLIN: i16 = 0x001;
    const POLLERR: i16 = 0x008;
    const POLLHUP: i16 = 0x010;
    const POST_EXIT_GRACE: Duration = Duration::from_millis(250);
    const CLEANUP_GRACE: Duration = Duration::from_secs(2);

    #[repr(C)]
    struct PollFd {
        fd: i32,
        events: i16,
        revents: i16,
    }
    unsafe extern "C" {
        fn poll(fds: *mut PollFd, nfds: usize, timeout: i32) -> i32;
        fn fcntl(fd: i32, command: i32, ...) -> i32;
        fn kill(pid: i32, signal: i32) -> i32;
    }
    const F_GETFL: i32 = 3;
    const F_SETFL: i32 = 4;
    const O_NONBLOCK: i32 = 0o4000;
    const SIGKILL: i32 = 9;

    fn nonblocking(fd: i32) -> Result<(), String> {
        // SAFETY: fcntl is called with a valid pipe fd and scalar Linux flags.
        let flags = unsafe { fcntl(fd, F_GETFL) };
        if flags < 0 {
            return Err("could not inspect child pipe flags".into());
        }
        // SAFETY: fcntl is called with a valid pipe fd and integer flag value.
        if unsafe { fcntl(fd, F_SETFL, flags | O_NONBLOCK) } < 0 {
            return Err("could not make child pipe nonblocking".into());
        }
        Ok(())
    }

    fn kill_group(pid: i32) {
        // SAFETY: negative pid selects only the process group assigned to this child.
        let _ = unsafe { kill(-pid, SIGKILL) };
    }

    command.process_group(0);
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|e| format!("could not spawn fixed command: {e}"))?;
    let pid = i32::try_from(child.id()).map_err(|_| "child PID does not fit Linux pid_t")?;
    let mut out = child.stdout.take().ok_or("stdout pipe missing")?;
    let mut err = child.stderr.take().ok_or("stderr pipe missing")?;
    if let Err(error) = nonblocking(out.as_raw_fd()).and_then(|_| nonblocking(err.as_raw_fd())) {
        kill_group(pid);
        let _ = child.wait();
        return Err(error);
    }
    let mut out_capture = CaptureBuilder::new(stdout_cap);
    let mut err_capture = CaptureBuilder::new(stderr_cap);
    let mut out_open = true;
    let mut err_open = true;
    let started = Instant::now();
    let mut status = None;
    let mut parent_exit_at = None;
    let mut cleanup_at = None;
    let mut timed_out = false;
    loop {
        if status.is_none() {
            match child.try_wait() {
                Ok(Some(exit)) => {
                    status = Some(exit);
                    parent_exit_at = Some(Instant::now());
                }
                Ok(None) => {}
                Err(error) => {
                    kill_group(pid);
                    let _ = child.wait();
                    return Err(error.to_string());
                }
            }
        }
        if status.is_none() && started.elapsed() >= timeout && !timed_out {
            timed_out = true;
            kill_group(pid);
            cleanup_at = Some(Instant::now() + CLEANUP_GRACE);
        } else if status.is_some()
            && (out_open || err_open)
            && !timed_out
            && parent_exit_at.is_some_and(|at| at.elapsed() >= POST_EXIT_GRACE)
        {
            // A descendant retained an inherited pipe after the direct child
            // exited. Kill only the process group created for this command.
            kill_group(pid);
            timed_out = true;
            cleanup_at = Some(Instant::now() + CLEANUP_GRACE);
        }

        if let Some(deadline) = cleanup_at {
            if Instant::now() >= deadline && (out_open || err_open || status.is_none()) {
                return Err("Unknown: child process group or inherited pipe did not close".into());
            }
        }

        let mut fds = [
            PollFd {
                fd: if out_open { out.as_raw_fd() } else { -1 },
                events: POLLIN | POLLHUP | POLLERR,
                revents: 0,
            },
            PollFd {
                fd: if err_open { err.as_raw_fd() } else { -1 },
                events: POLLIN | POLLHUP | POLLERR,
                revents: 0,
            },
        ];
        // SAFETY: fds is a valid array of two pollfd structs for this call.
        let poll_result = unsafe { poll(fds.as_mut_ptr(), fds.len(), 10) };
        if poll_result < 0 {
            kill_group(pid);
            let _ = child.wait();
            return Err("polling bounded child pipes failed".into());
        }
        if out_open && (fds[0].revents != 0 || status.is_some()) {
            match drain_pipe(&mut out, &mut out_capture) {
                Ok(open) => out_open = open,
                Err(error) => {
                    kill_group(pid);
                    let _ = child.wait();
                    return Err(error);
                }
            }
        }
        if err_open && (fds[1].revents != 0 || status.is_some()) {
            match drain_pipe(&mut err, &mut err_capture) {
                Ok(open) => err_open = open,
                Err(error) => {
                    kill_group(pid);
                    let _ = child.wait();
                    return Err(error);
                }
            }
        }
        if status.is_some() && !out_open && !err_open {
            if timed_out {
                return Err("fixed command timed out or retained output pipes after exit".into());
            }
            return Ok(ProcessResult {
                status: status.ok_or("child status missing after wait")?,
                stdout: out_capture.finish(),
                stderr: err_capture.finish(),
            });
        }
    }
}

#[cfg(target_os = "linux")]
struct CaptureBuilder {
    cap: usize,
    prefix_cap: usize,
    suffix_cap: usize,
    prefix: Vec<u8>,
    suffix: std::collections::VecDeque<u8>,
    hasher: Sha256Hasher,
    total: u64,
    over: bool,
}

#[cfg(target_os = "linux")]
impl CaptureBuilder {
    fn new(cap: usize) -> Self {
        let full_capture = cap > 128 * 1024;
        let prefix_cap = if full_capture { cap } else { cap / 2 };
        let suffix_cap = if full_capture { 0 } else { cap - prefix_cap };
        Self {
            cap,
            prefix_cap,
            suffix_cap,
            prefix: Vec::new(),
            suffix: std::collections::VecDeque::with_capacity(suffix_cap),
            hasher: Sha256Hasher::new(),
            total: 0,
            over: false,
        }
    }

    fn push(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.total = self.total.saturating_add(bytes.len() as u64);
        self.hasher.try_update(bytes).map_err(|e| e.to_string())?;
        let prefix_take = self
            .prefix_cap
            .saturating_sub(self.prefix.len())
            .min(bytes.len());
        self.prefix.extend_from_slice(&bytes[..prefix_take]);
        if self.suffix_cap > 0 && prefix_take < bytes.len() {
            for byte in &bytes[prefix_take..] {
                if self.suffix.len() == self.suffix_cap {
                    self.suffix.pop_front();
                }
                self.suffix.push_back(*byte);
            }
        }
        if self.total > self.cap as u64 {
            self.over = true;
        }
        Ok(())
    }

    fn finish(self) -> Captured {
        let prefix_bytes = self.prefix.len();
        let suffix_bytes = self.suffix.len();
        let mut data = self.prefix;
        data.extend(self.suffix);
        Captured {
            bytes: data,
            prefix_bytes,
            suffix_bytes,
            total: self.total,
            digest: self.hasher.hex_digest(),
            over_cap: self.over,
        }
    }
}

#[cfg(target_os = "linux")]
fn drain_pipe<R: Read>(reader: &mut R, capture: &mut CaptureBuilder) -> Result<bool, String> {
    loop {
        let mut chunk = [0u8; 8192];
        match reader.read(&mut chunk) {
            Ok(0) => return Ok(false),
            Ok(n) => capture.push(&chunk[..n])?,
            Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(true),
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.to_string()),
        }
    }
}

fn artifact_identities(
    artifacts: &BTreeMap<&'static str, PathBuf>,
    target: &Path,
) -> Result<Value, String> {
    let mut result = Map::new();
    for (name, path) in artifacts {
        let digest = hash_file(path, MAX_ARTIFACT)?;
        let meta = fs::metadata(path).map_err(|e| e.to_string())?;
        let relative = path
            .strip_prefix(
                target
                    .canonicalize()
                    .map_err(|_| "target root unavailable")?,
            )
            .map_err(|_| "artifact escaped target directory")?
            .to_string_lossy()
            .replace('\\', "/");
        result.insert(
            (*name).to_owned(),
            json!({"bytes":meta.len(),"sha256":digest,"target_relative_path":relative}),
        );
    }
    Ok(Value::Object(result))
}
fn hash_file(path: &Path, limit: u64) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut h = Sha256Hasher::new();
    let mut total = 0u64;
    let mut chunk = [0u8; 65536];
    loop {
        let n = file.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        total = total
            .checked_add(n as u64)
            .ok_or("artifact length overflow")?;
        if total > limit {
            return Err("artifact cap exceeded".into());
        }
        h.try_update(&chunk[..n]).map_err(|e| e.to_string())?;
    }
    Ok(h.hex_digest())
}

fn check_keys(value: &Value, allowed: &[&str]) -> Result<(), String> {
    let obj = value.as_object().ok_or("expected JSON object")?;
    if obj.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err("unknown JSON field".into());
    }
    if obj.keys().count() != allowed.len() {
        return Err("missing required JSON field".into());
    }
    Ok(())
}
fn str_field<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("invalid string field {key}"))
}
fn is_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn private_directories_are_created_owner_only() {
        use std::os::unix::fs::PermissionsExt;

        let directory = fresh_dir("safex12-private-dir-test").unwrap();
        let mode = fs::metadata(&directory).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode & 0o077, 0);
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn mutant_cleanup_runs_and_aggregates_restore_errors() {
        let result = finish_mutant_control::<()>(
            Err("setup failed".into()),
            Err("restoration failed".into()),
            Err("remove failed".into()),
        );
        let error = result.unwrap_err();
        assert!(error.contains("setup failed"));
        assert!(error.contains("restoration failed"));
        assert!(error.contains("remove failed"));
        assert_eq!(finish_mutant_control(Ok(7), Ok(()), Ok(())).unwrap(), 7);
    }

    #[test]
    fn fixed_registry_keeps_commands_and_domains_closed() {
        let args = cargo_args();
        assert!(
            args.windows(2)
                .any(|pair| pair[0] == "--test" && pair[1] == SOURCE_TARGET)
        );
        assert!(
            args.windows(2)
                .any(|pair| pair[0] == "--test" && pair[1] == MITER_TARGET)
        );
        assert!(
            !args
                .iter()
                .any(|arg| arg.contains("shell") || arg.contains("filter"))
        );
        assert_eq!(
            expected_source_identity(repo_root().unwrap().join(FIXED_PATHS[15]))
                .unwrap()
                .row_count,
            65_641
        );
        assert_eq!(expected_miter_identity().unwrap().row_count, 493_506);
    }

    #[test]
    fn receipt_objects_reject_missing_and_unknown_fields() {
        let accepted: Value = serde_json::from_str(r#"{"schema":"v1","count":1}"#).unwrap();
        assert!(check_keys(&accepted, &["schema", "count"]).is_ok());
        assert!(check_keys(&accepted, &["schema", "count", "status"]).is_err());
        let unknown: Value =
            serde_json::from_str(r#"{"schema":"v1","count":1,"debug":true}"#).unwrap();
        assert!(check_keys(&unknown, &["schema", "count"]).is_err());
    }

    #[test]
    fn missing_or_untrusted_caller_pins_fail_closed() {
        let pins = Pins {
            commit: "abcd".into(),
            profile: "other".into(),
            cargo: "/missing/cargo".into(),
            cargo_sha: "x".into(),
            cargo_version_sha: "x".into(),
            rustc: "/missing/rustc".into(),
            rustc_sha: "x".into(),
            rustc_version_sha: "x".into(),
            external: BTreeMap::new(),
        };
        assert!(validate_pins(&pins).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn bounded_process_runner_drains_caps_times_out_and_cleans_pipe_holders() {
        let mut output = Command::new("/bin/sh");
        output.args(["-c", "printf 123456789"]);
        let result = run_bounded(output, Duration::from_secs(2), 4, 4).unwrap();
        assert!(result.status.success());
        assert!(result.stdout.over_cap);
        assert_eq!(result.stdout.total, 9);

        let start = Instant::now();
        let mut timeout = Command::new("/bin/sh");
        timeout.args(["-c", "sleep 1 & wait"]);
        assert!(
            run_bounded(timeout, Duration::from_millis(50), 64, 64)
                .err()
                .unwrap()
                .contains("timed out")
        );
        assert!(start.elapsed() < Duration::from_secs(4));

        let start = Instant::now();
        let mut held = Command::new("/bin/sh");
        held.args(["-c", "sleep 1 & exit 0"]);
        assert!(
            run_bounded(held, Duration::from_secs(2), 64, 64)
                .err()
                .unwrap()
                .contains("retained output pipes")
        );
        assert!(start.elapsed() < Duration::from_secs(4));
    }

    #[test]
    fn failed_pending_verification_never_publishes_success_receipt() {
        let directory = fresh_dir("safex12-publish-test").unwrap();
        let pending = directory.join("pending.json");
        let candidate = directory.join("candidate.json");
        let final_path = directory.join("receipt.json");
        let candidate_setup_called = std::cell::Cell::new(false);
        let result = verify_then_publish_receipt(
            PublicationPaths {
                pending: &pending,
                candidate: &candidate,
                final_path: &final_path,
            },
            PublicationBytes {
                pending: br#"{"status":"verification-pending"}"#,
                verified: br#"{"status":"verified-bounded"}"#,
            },
            |_| Err("forced verifier rejection".into()),
            |_| {
                candidate_setup_called.set(true);
                Ok(())
            },
            || Ok(()),
        );
        assert!(result.is_err());
        assert!(pending.is_file());
        assert!(!candidate.exists());
        assert!(!final_path.exists());
        assert!(!candidate_setup_called.get());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn final_path_stays_absent_during_candidate_verification_failure() {
        let directory = fresh_dir("safex12-final-verify-test").unwrap();
        let pending = directory.join("pending.json");
        let candidate_dir = directory.join("candidate");
        fs::create_dir(&candidate_dir).unwrap();
        let candidate = candidate_dir.join("receipt.json");
        let final_path = directory.join("receipt.json");
        let sidecar = capture_sidecar_path(&final_path, "source", "stdout").unwrap();
        let result = verify_then_publish_receipt(
            PublicationPaths {
                pending: &pending,
                candidate: &candidate,
                final_path: &final_path,
            },
            PublicationBytes {
                pending: br#"{"status":"verification-pending"}"#,
                verified: br#"{"status":"verified-bounded"}"#,
            },
            |_| Ok(()),
            |candidate_path| {
                let candidate_sidecar = capture_sidecar_path(candidate_path, "source", "stdout")?;
                write_create_new(&candidate_sidecar, b"captured")?;
                assert!(!final_path.exists());
                assert!(!sidecar.exists());
                Err("forced candidate verifier rejection".into())
            },
            || Ok(()),
        );
        assert!(result.is_err());
        assert!(!final_path.exists());
        assert!(!sidecar.exists());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn sidecar_publication_never_replaces_or_removes_preexisting_files() {
        let directory = fresh_dir("safex12-sidecar-noreplace-test").unwrap();
        let candidate = directory.join("candidate.json");
        let final_path = directory.join("receipt.json");
        let source_stdout = capture_sidecar_path(&candidate, "source", "stdout").unwrap();
        let source_stderr = capture_sidecar_path(&candidate, "source", "stderr").unwrap();
        let final_stdout = capture_sidecar_path(&final_path, "source", "stdout").unwrap();
        let final_stderr = capture_sidecar_path(&final_path, "source", "stderr").unwrap();
        fs::write(&source_stdout, b"new stdout").unwrap();
        fs::write(&source_stderr, b"new stderr").unwrap();
        fs::write(&final_stderr, b"preexisting stderr").unwrap();

        assert!(publish_capture_sidecars(&candidate, &final_path).is_err());
        assert!(!final_path.exists());
        assert_eq!(fs::read(&final_stdout).unwrap(), b"new stdout");
        assert_eq!(fs::read(&final_stderr).unwrap(), b"preexisting stderr");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn sidecar_publication_never_replaces_or_removes_raced_in_files() {
        let directory = fresh_dir("safex12-sidecar-race-test").unwrap();
        let candidate = directory.join("candidate.json");
        let final_path = directory.join("receipt.json");
        let source_stdout = capture_sidecar_path(&candidate, "source", "stdout").unwrap();
        let source_stderr = capture_sidecar_path(&candidate, "source", "stderr").unwrap();
        let final_stdout = capture_sidecar_path(&final_path, "source", "stdout").unwrap();
        let final_stderr = capture_sidecar_path(&final_path, "source", "stderr").unwrap();
        fs::write(&source_stdout, b"new stdout").unwrap();
        fs::write(&source_stderr, b"new stderr").unwrap();

        assert!(
            publish_capture_sidecars_with_hook(&candidate, &final_path, |index| {
                if index == 1 {
                    fs::write(&final_stderr, b"raced stderr").unwrap();
                }
            })
            .is_err()
        );
        assert!(!final_path.exists());
        assert_eq!(fs::read(&final_stdout).unwrap(), b"new stdout");
        assert_eq!(fs::read(&final_stderr).unwrap(), b"raced stderr");
        fs::remove_dir_all(directory).unwrap();
    }
}
