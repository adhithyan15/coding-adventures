//! No label, message, id, source line, README or receipt carries a forbidden word (VER18 8.6).

mod common;
use common::wrong::AluFlipsCarry;

use hw_proof::labels::{forbidden_word_in, forbidden_word_in_id, FORBIDDEN_WORDS};
use hw_proof::{Claim, Failure, Limits};
use ingot4_proofs::alu_spec::AluSpec;
use ingot4_proofs::{generate, Blocks, Specs, ALU_ID, CHIP, DECODER_ID, JCN_ID};
use std::fs;
use std::path::Path;

const COMMITTED: &str = include_str!("../receipts/blocks.txt");

#[test]
fn the_receipt_carries_no_forbidden_word() {
    assert_eq!(forbidden_word_in(COMMITTED), None);
    // Not even case-folded or with the label's underscores read as spaces.
    let spaced = COMMITTED.replace(['_', '-'], " ");
    assert_eq!(forbidden_word_in(&spaced), None);
    assert!(COMMITTED.is_ascii());
}

#[test]
fn every_label_and_id_is_clean() {
    let g = generate(&Blocks::build().unwrap(), &Specs::default()).unwrap();
    for r in g.reports.iter().flat_map(|r| &r.rows) {
        assert_eq!(forbidden_word_in(&r.label), None, "{}", r.label);
        assert_eq!(forbidden_word_in_id(&r.id), None, "{}", r.id);
        assert_eq!(forbidden_word_in_id(&r.module), None);
    }
    for id in [ALU_ID, DECODER_ID, JCN_ID, CHIP] {
        assert_eq!(forbidden_word_in_id(id), None, "{id}");
    }
    // The only statuses a row can reach are the two this program reports.
    // (A row stated under an invariant is `tested` read alone and ranked through its closure:
    // see `tests/reset_inv.rs`.)
    for r in g.reports.iter().flat_map(|r| &r.rows) {
        assert!(
            matches!(
                hw_proof::rung_of(r),
                hw_proof::Rung::Checked | hw_proof::Rung::Exhaustive
            ) || (r.inv.is_some() && hw_proof::rung_of(r) == hw_proof::Rung::Tested)
        );
    }
}

#[test]
fn every_failure_message_is_clean() {
    let b = Blocks::build().unwrap();
    let mut messages: Vec<String> = Vec::new();
    // A counterexample, a stale receipt, a refused id.
    let wrong = AluFlipsCarry { op: 2 };
    let claim =
        Claim::comb(ALU_ID, "wrong", &wrong).with_native(ingot4_proofs::alu_spec::alu_native);
    let e = hw_proof::prove(&claim, &b.alu, &Limits::default()).unwrap_err();
    assert!(matches!(e, Failure::Counterexample(_)));
    messages.push(e.to_string());
    messages.push(
        ingot4_proofs::check_bytes(&b, &Specs::default(), b"stale")
            .unwrap_err()
            .to_string(),
    );
    messages.push(
        ingot4_proofs::check_bytes(&b, &Specs::default(), &[0xFF])
            .unwrap_err()
            .to_string(),
    );
    let spec = AluSpec;
    let bad_id = Claim::comb("gate/ingot4/proved", "x", &spec);
    messages.push(
        hw_proof::prove(&bad_id, &b.alu, &Limits::default())
            .unwrap_err()
            .to_string(),
    );
    for m in messages {
        assert_eq!(forbidden_word_in(&m), None, "{m}");
    }
}

#[test]
fn the_sources_and_the_documents_carry_no_forbidden_word() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files: Vec<_> = fs::read_dir(root.join("src"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.extend(
        [
            "README.md",
            "CHANGELOG.md",
            "BUILD",
            "BUILD_windows",
            "Cargo.toml",
            "required_capabilities.json",
        ]
        .map(|f| root.join(f)),
    );
    // The tests, except this file (which has to name the words it checks).
    for e in fs::read_dir(root.join("tests")).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "rs") && p.file_name().unwrap() != "words.rs" {
            files.push(p);
        }
    }
    assert!(files.len() >= 18, "{} files", files.len());
    for f in files {
        let text = fs::read_to_string(&f).unwrap();
        assert_eq!(forbidden_word_in(&text), None, "{}", f.display());
    }
    assert!(FORBIDDEN_WORDS.contains(&"proved"));
}
