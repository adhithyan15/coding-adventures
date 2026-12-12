//! End-to-end regressions for the amended VOS30 9.12.1 boundary-note policy.
//!
//! The fixture rows below are synthesized from the public plan identities. They are intentionally
//! not copied from the committed results or from any historical verify artifact, and this suite
//! never launches a solver. A `wall`/`killed` pair is enough to exercise a tolerated boundary
//! observation while keeping every row non-green on both sides.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use vos_capacity_probe::cli::{dispatch, Failure};
use vos_capacity_probe::exp::{plan, Tier};
use vos_capacity_probe::meta::REVISION_CRATES;
use vos_capacity_probe::results::{
    amended_verify_recording_eligibility, Meta, Recording, Results,
    AMENDED_VERIFY_RECORDING_VERSION, MIN_SEEDS, TREE_NAMES,
};
use vos_capacity_probe::row::Row;
use vos_capacity_probe::sign::{sign, SignRequest};

const HEAD: &str = "0123456789abcdef0123456789abcdef01234567";
const VERIFY_HEAD: &str = "fedcba9876543210fedcba9876543210fedcba98";
static NEXT_TEMP: AtomicUsize = AtomicUsize::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Self {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("vos-boundary-{}-{label}-{id}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, name: &str, text: &str) -> String {
        let path = self.0.join(name);
        std::fs::write(&path, text).unwrap();
        path.to_string_lossy().into_owned()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn trees() -> Vec<(String, String)> {
    TREE_NAMES
        .iter()
        .enumerate()
        .map(|(i, name)| (name.to_string(), format!("{:040x}", i + 1)))
        .collect()
}

fn metadata(recording: Recording, tree_ids: Vec<(String, String)>, revision: &str) -> Meta {
    let mut revisions: Vec<_> = REVISION_CRATES
        .iter()
        .map(|name| (name.to_string(), "a".repeat(40)))
        .collect();
    revisions.push(("repo".into(), revision.into()));
    Meta {
        name: "vos-capacity-probe".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        binary_sha256: "b".repeat(64),
        dirty_tree: false,
        triple: "x86_64-unknown-linux-gnu".into(),
        rustc: "rustc 1.100.0".into(),
        os: "Linux test".into(),
        revisions,
        regeneration: None,
        merges: Vec::new(),
        recording: Some(recording),
        trees: tree_ids,
    }
}

/// Build valid planned identities with synthetic wall-stop measurements. The 20-row variant
/// selects four complete planned knobs; the full variant covers the entire registered plan for
/// the sign integration checks.
fn synthetic_record(full_plan: bool) -> Results {
    let specs = plan(Tier::Full, &[], MIN_SEEDS);
    let selected: Vec<_> = if full_plan {
        specs
    } else {
        let mut groups = BTreeSet::new();
        let wanted: BTreeSet<_> = specs
            .iter()
            .filter_map(|s| {
                let key = (s.experiment.clone(), s.mode.clone(), s.knob.key());
                if groups.len() < 4 || groups.contains(&key) {
                    groups.insert(key.clone());
                    Some(key)
                } else {
                    None
                }
            })
            .collect();
        specs
            .into_iter()
            .filter(|s| wanted.contains(&(s.experiment.clone(), s.mode.clone(), s.knob.key())))
            .collect()
    };
    let rows = selected
        .into_iter()
        .map(|spec| {
            let mut row = Row::new(
                &spec.experiment,
                spec.knob,
                &spec.mode,
                spec.seed,
                spec.seeds,
            );
            row.tier = spec.tier;
            row.result = "unknown".into();
            row.cap = "wall".into();
            row.peak_rss_kb = 100_000;
            row.solve_ms = 120_000.0;
            row.worst_step_solve_ms = 120_000.0;
            row.green = false;
            row
        })
        .collect();
    Results {
        meta: metadata(
            Recording {
                mode: "record".into(),
                run_id: Some("123".into()),
                run_attempt: Some("1".into()),
                shard: None,
                shards: Some(5),
                jobs: 2,
                verifies_sha256: None,
            },
            trees(),
            HEAD,
        ),
        rows,
    }
}

fn joined_verify(recorded: &Results) -> Results {
    let mut joined = recorded.clone();
    joined.meta.recording = Some(Recording {
        mode: "verify".into(),
        run_id: Some("456".into()),
        run_attempt: Some("1".into()),
        shard: None,
        shards: Some(5),
        jobs: 2,
        verifies_sha256: Some(recorded.unsigned_sha256()),
    });
    joined
        .meta
        .revisions
        .iter_mut()
        .find(|(name, _)| name == "repo")
        .unwrap()
        .1 = VERIFY_HEAD.into();
    joined
}

fn notes(joined: &mut Results, count: usize) {
    for row in joined.rows.iter_mut().take(count) {
        // VOS30 9.12.1 item 3: a wall stop against a killed row carries a boundary note.
        row.result = "killed".into();
        row.cap = "wall".into();
    }
}

fn run(args: &[&str]) -> (Result<(), Failure>, String, String) {
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let result = dispatch(&args, &mut out, &mut err);
    (
        result,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

fn sign_synthetic(
    record: &Results,
    verify: &Results,
    current: &[(String, String)],
) -> Result<Results, String> {
    let input = record.to_text();
    let verify_text = verify.to_text();
    let digest = |text: &str| coding_adventures_sha256::sha256_hex(text.as_bytes());
    let recording = record.meta.recording.as_ref().unwrap();
    let req = SignRequest {
        reviewer: "A. Reviewer".into(),
        host: "ci-host 1".into(),
        run_id: recording.run_id.clone().unwrap(),
        run_attempt: recording.run_attempt.clone().unwrap(),
        head_sha: HEAD.into(),
        expect_sha256: Some(digest(&input)),
        verify_text: Some(verify_text.clone()),
        expect_verify_sha256: Some(digest(&verify_text)),
    };
    let at_head = current.to_vec();
    let verify_trees = verify.meta.trees.clone();
    let at_commit = move |revision: &str| -> Result<Vec<(String, String)>, String> {
        Ok(if revision == VERIFY_HEAD {
            verify_trees.clone()
        } else {
            at_head.clone()
        })
    };
    sign(&input, &req, current, &at_commit)
}

#[test]
fn decision_diff_reports_boundary_notes_at_exactly_five_percent_without_finding() {
    let scratch = Scratch::new("exact-five");
    let recorded = synthetic_record(false);
    assert_eq!(recorded.rows.len(), 20, "four complete planned knobs");
    let recorded_path = scratch.write("recorded.json", &recorded.to_text());
    let mut verify = joined_verify(&recorded);
    notes(&mut verify, 1);
    let verify_path = scratch.write("joined.json", &verify.to_text());

    let (result, stdout, stderr) = run(&[
        "decision-diff",
        "--recorded",
        &recorded_path,
        "--rerun",
        &verify_path,
    ]);
    assert!(result.is_ok(), "{result:?}\n{stdout}\n{stderr}");
    assert!(stdout.contains("decision-diff: ok (20 rows"), "{stdout}");
    assert!(
        stderr.contains("boundary notes (1; not findings)"),
        "{stderr}"
    );
    assert!(stderr.contains("decision-diff:   boundary: "), "{stderr}");
    assert!(!stderr.contains("boundary finding"), "{stderr}");
}

#[test]
fn only_a_fresh_unmerged_recording_from_the_exact_rule_version_is_eligible() {
    let mut current = synthetic_record(true);
    assert_eq!(current.meta.version, AMENDED_VERIFY_RECORDING_VERSION);
    assert!(amended_verify_recording_eligibility(&current).is_ok());

    current.meta.version = "0.2.0".into();
    let mut old = joined_verify(&current);
    old.meta.version = AMENDED_VERIFY_RECORDING_VERSION.into();
    let scratch = Scratch::new("old-version");
    let recorded_path = scratch.write("recorded.json", &current.to_text());
    let verify_path = scratch.write("verify.json", &old.to_text());
    let (result, stdout, stderr) = run(&[
        "decision-diff",
        "--recorded",
        &recorded_path,
        "--rerun",
        &verify_path,
    ]);
    assert!(
        matches!(result, Err(Failure::Usage(ref message)) if message.contains("not registered for the amended 9.12.1 rule")),
        "{result:?}\n{stdout}\n{stderr}"
    );

    let error = sign_synthetic(&current, &old, &trees()).unwrap_err();
    assert!(
        error.contains("not registered for the amended 9.12.1 rule"),
        "{error}"
    );
}

#[test]
fn the_superseded_run_is_permanently_ineligible_including_zero_padded_ids() {
    for run_id in ["45486250172", "00045486250172"] {
        for attempt in ["1", "2"] {
            let mut record = synthetic_record(true);
            record.meta.version = AMENDED_VERIFY_RECORDING_VERSION.into();
            let record_block = record.meta.recording.as_mut().unwrap();
            record_block.run_id = Some(run_id.into());
            record_block.run_attempt = Some(attempt.into());
            let verify = joined_verify(&record);
            assert!(amended_verify_recording_eligibility(&record)
                .unwrap_err()
                .contains("superseded unsigned"));
            let error = sign_synthetic(&record, &verify, &trees()).unwrap_err();
            assert!(error.contains("superseded unsigned"), "{error}");
        }
    }
}

#[test]
fn check_full_refuses_an_old_record_before_rerunning_or_writing_a_verify_file() {
    let scratch = Scratch::new("check-old-version");
    let mut record = synthetic_record(true);
    record.meta.version = "0.2.0".into();
    let recorded_path = scratch.write("recorded.json", &record.to_text());
    let output = PathBuf::from(&scratch.0).join("verify.json");
    let out_path = output.to_string_lossy().into_owned();
    let (result, stdout, stderr) = run(&[
        "check",
        &recorded_path,
        "--full",
        "--shard",
        "0/5",
        "--rerun-out",
        &out_path,
        "--run-id",
        "789",
        "--run-attempt",
        "1",
        "--jobs",
        "1",
    ]);
    assert!(
        matches!(result, Err(Failure::Usage(ref message)) if message.contains("not registered for the amended 9.12.1 rule")),
        "{result:?}\n{stdout}\n{stderr}"
    );
    assert!(stdout.is_empty(), "{stdout}");
    assert!(
        !output.exists(),
        "old recording must be rejected before publishing verify data"
    );
}

#[test]
fn merged_results_are_not_eligible_even_with_the_current_version() {
    let mut record = synthetic_record(false);
    record.meta.merges.push(vos_capacity_probe::results::Merge {
        rev: HEAD.into(),
        binary_sha256: "0".repeat(64),
        dirty_tree: false,
        experiment: "A1".into(),
        where_: String::new(),
        kind: None,
        trees: Vec::new(),
        rows: Vec::new(),
        at: "2026-11-29T00:00:00Z".into(),
    });
    assert!(amended_verify_recording_eligibility(&record)
        .unwrap_err()
        .contains("merged results are not eligible"));
}

#[test]
fn decision_diff_makes_more_than_five_percent_a_boundary_finding() {
    let scratch = Scratch::new("above-five");
    let recorded = synthetic_record(false);
    let recorded_path = scratch.write("recorded.json", &recorded.to_text());
    let mut verify = joined_verify(&recorded);
    notes(&mut verify, 2);
    let verify_path = scratch.write("joined.json", &verify.to_text());

    let (result, stdout, stderr) = run(&[
        "decision-diff",
        "--recorded",
        &recorded_path,
        "--rerun",
        &verify_path,
    ]);
    assert!(
        matches!(result, Err(Failure::Violations(1))),
        "{result:?}\n{stdout}\n{stderr}"
    );
    assert!(
        stderr.contains("boundary notes (2; not findings)"),
        "{stderr}"
    );
    assert!(
        stderr.contains("boundary finding (1): boundary notes exceed 5%: 2 of 20"),
        "{stderr}"
    );
    assert!(!stderr.contains("row differences ("), "{stderr}");
    assert!(!stderr.contains("decision differences ("), "{stderr}");
}

#[test]
fn signer_refuses_only_the_boundary_ceiling_and_accepts_the_largest_under_ceiling_full_plan() {
    let recorded = synthetic_record(true);
    let total = recorded.rows.len();
    assert_eq!(
        total, 2_225,
        "full synthetic plan population is the policy denominator"
    );
    let allowed = total / 20;
    assert_eq!(allowed, 111);

    let current = trees();
    let mut under = joined_verify(&recorded);
    notes(&mut under, allowed);
    let signed = sign_synthetic(&recorded, &under, &current);
    assert!(
        signed.is_ok(),
        "the tolerated under-ceiling verify should sign: {:?}",
        signed.err()
    );

    let mut over = joined_verify(&recorded);
    notes(&mut over, allowed + 1);
    let refusal = sign_synthetic(&recorded, &over, &current)
        .expect_err("the boundary ceiling is a signing finding");
    assert!(
        refusal.contains(
            "0 row difference(s), 0 decision difference(s), and 1 boundary-ceiling finding(s)"
        ),
        "{refusal}"
    );
    assert!(
        refusal.contains("boundary notes exceed 5%: 112 of 2225"),
        "{refusal}"
    );
}
