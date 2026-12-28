//! Run the committed papers rulebook through both Adj binaries. Every answer
//! must keep its own section and quotes, so swapping two valid citations also
//! fails this test.

use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn papers() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../specs/data/papers")
}

fn verify(program: &Path) -> (bool, Value) {
    let output = Command::new(env!("CARGO_BIN_EXE_adj-verify"))
        .arg("--snapshots")
        .arg(papers().join("cas/objects/sha256"))
        .arg(program)
        .output()
        .expect("run adj-verify");
    (
        output.status.success(),
        serde_json::from_slice(&output.stdout).expect("read verification report"),
    )
}

#[test]
fn turing_answers_keep_every_claim_and_its_own_source_spans() {
    let data = papers();
    let mut expected = BTreeMap::new();
    for sections in ["1-2", "3-5", "6-8", "9-11"] {
        let path = data.join(format!("claims/1936-01-turing-ss{sections}.json"));
        let raw = fs::read(&path).expect("read source claims");
        let group: Value = serde_json::from_slice(&raw).expect("parse source claims");
        for claim in group["claims"].as_array().unwrap() {
            let id = claim["id"].as_str().unwrap().replace('-', "_");
            assert!(expected.insert(id, claim.clone()).is_none());
        }
    }

    let query = data.join("turing-1936.query.adj");
    let output = Command::new(env!("CARGO_BIN_EXE_adj-lang-cli"))
        .arg(&query)
        .output()
        .expect("run adj-lang-cli");
    let report: Value = serde_json::from_slice(&output.stdout).expect("read CLI answers");
    assert!(output.status.success(), "{report}");
    let answers = report["recall"][0]["answers"].as_array().unwrap();
    assert_eq!(answers.len(), 26);
    let metadata: Value = serde_json::from_slice(
        &fs::read(data.join("1936-01-turing-computable-numbers.provenance.json")).unwrap(),
    )
    .unwrap();
    let sha256 = metadata["sha256"].as_str().unwrap();
    let blob = fs::read(data.join("cas/objects/sha256").join(sha256)).unwrap();

    for answer in answers {
        let id = answer["bindings"]["Claim"].as_str().unwrap();
        let claim = expected.remove(id).expect("known, distinct claim");
        assert_eq!(answer["bindings"]["Section"], claim["section"].to_string());
        // A proof's ordered steps carry the rule's warrant as well as the
        // fact citations summarized by the CLI's `citations` field.
        let steps = answer["steps"].as_array().unwrap();
        let quotes = claim["quotes"].as_array().unwrap();
        assert_eq!(steps.len(), quotes.len(), "{id}");
        for (step, quote) in steps.iter().zip(quotes) {
            assert_eq!(step["snapshot"], sha256, "{id}");
            assert_eq!(step["quote"]["text"], *quote, "{id}");
            let start = step["quote"]["byte_offset"].as_u64().unwrap() as usize;
            let bytes = quote.as_str().unwrap().as_bytes();
            assert_eq!(&blob[start..start + bytes.len()], bytes, "{id}");
        }
    }
    assert!(expected.is_empty(), "missing claims: {expected:?}");

    let (success, report) = verify(&query);
    assert!(success, "{report}");
    assert_eq!(report["fully_verified"], true);
    assert_eq!(report["totals"]["proofs"], 26);
    assert_eq!(report["totals"]["quotes_verified"], 38);
}

#[test]
fn a_wrong_supporting_offset_invalidates_the_turing_proof() {
    let data = papers();
    let sandbox = tempfile::tempdir().expect("temporary program directory");
    for file in ["dictionary.adj", "turing-1936.query.adj"] {
        fs::copy(data.join(file), sandbox.path().join(file)).unwrap();
    }
    let file = "turing-1936.rulebook.adj";
    let rulebook = fs::read_to_string(data.join(file)).unwrap();
    let drifted = rulebook.replace(" at 4516 snapshot ", " at 4517 snapshot ");
    assert_ne!(drifted, rulebook, "fixture must move a supporting pin");
    fs::write(sandbox.path().join(file), drifted).unwrap();

    let (success, report) = verify(&sandbox.path().join("turing-1936.query.adj"));
    assert!(!success, "{report}");
    assert_eq!(report["verified"], false);
    assert_eq!(report["first_failure"]["quote"]["why"], "text_differs");
}
