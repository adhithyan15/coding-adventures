//! `gen` writes the receipt and `check` reproduces it byte for byte (VER04y 7.1, 9.1), over a
//! store held in memory.

mod common;

use common::*;
use std::cell::RefCell;
use std::collections::BTreeMap;
use warrant_machine::cli::{receipt_path, run, DocumentStore, Outcome};
use warrant_machine::receipt::{check_stem, generate, verify_receipt, HEADER};
use warrant_machine::DischargeLimits;

#[derive(Default)]
struct Memory {
    files: RefCell<BTreeMap<String, Vec<u8>>>,
    /// Paths that fail, as a symlink would.
    refused: Vec<String>,
    /// Whether writing fails.
    read_only: bool,
}

impl Memory {
    fn with(path: &str, text: &str) -> Memory {
        let m = Memory::default();
        m.put(path, text.as_bytes());
        m
    }
    fn put(&self, path: &str, bytes: &[u8]) {
        self.files
            .borrow_mut()
            .insert(path.to_string(), bytes.to_vec());
    }
    fn get(&self, path: &str) -> Vec<u8> {
        self.files.borrow()[path].clone()
    }
}

impl DocumentStore for Memory {
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        if self.refused.iter().any(|p| p == path) {
            return Err(format!("{path}: not a regular file"));
        }
        Ok(self.files.borrow().get(path).cloned())
    }
    fn replace(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        if self.read_only {
            return Err(format!("{path}: read only"));
        }
        self.put(path, bytes);
        Ok(())
    }
}

const DOC: &str = "dir/two.warrant";
const RECEIPT: &str = "dir/two.receipt";

fn call(store: &Memory, args: &[&str]) -> Outcome {
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let outcome = run(&args, store);
    for text in [&outcome.out, &outcome.err] {
        assert_eq!(hw_proof::labels::forbidden_word_in(text), None, "{text}");
    }
    outcome
}

#[test]
fn gen_writes_a_receipt_that_check_reproduces_byte_for_byte() {
    let store = Memory::with(DOC, TWO_CLOCK);
    let out = call(&store, &["gen", DOC]);
    assert_eq!((out.code, out.err.as_str()), (0, ""));
    assert!(out
        .out
        .contains("claim acc_two_clock: rung checked, rows 2"));
    assert!(out.out.ends_with("wrote dir/two.receipt\n"));
    let first = store.get(RECEIPT);
    let text = String::from_utf8(first.clone()).unwrap();
    assert!(text.starts_with(&format!("{HEADER}\nchip two\ndocument warrant:")));
    assert!(text.contains("assumes tcb.drat.checker-correct"));
    assert_eq!(text.lines().count(), 7);
    assert_eq!(hw_proof::labels::forbidden_word_in(&text), None);

    // Deterministic: a second gen (over the first) writes the same bytes.
    assert_eq!(call(&store, &["gen", DOC]).code, 0);
    assert_eq!(store.get(RECEIPT), first);
    let out = call(&store, &["check", DOC]);
    assert_eq!((out.code, out.err.as_str()), (0, ""));
    assert!(out.out.ends_with("checked against dir/two.receipt\n"));
}

#[test]
fn check_fails_closed_on_any_difference() {
    let store = Memory::with(DOC, TWO_CLOCK);
    assert_eq!(call(&store, &["gen", DOC]).code, 0);
    let good = String::from_utf8(store.get(RECEIPT)).unwrap();
    let lines: Vec<&str> = good.lines().collect();
    let missing = format!("{}\n", lines[..6].join("\n"));
    let extra = format!("{good}{}\n", lines[6]);
    let changed = good.replacen("verdict unsat", "verdict sat", 1);
    let short = good.trim_end().to_string();
    for (bad, needle) in [
        (missing, "line 7 differs"),
        (extra, "line 8"),
        (changed, "line 6 differs"),
        (short, "line 8 is missing"),
    ] {
        store.put(RECEIPT, bad.as_bytes());
        let out = call(&store, &["check", DOC]);
        assert_eq!(out.code, 1, "{}", out.err);
        assert!(out.err.contains(needle), "{} lacks {needle}", out.err);
    }
    // The document changed: the receipt is stale.
    store.put(RECEIPT, good.as_bytes());
    store.put(DOC, format!("{TWO_CLOCK}\n-- note\n").as_bytes());
    let out = call(&store, &["check", DOC]);
    assert!(out.err.contains("line 3 differs"), "{}", out.err);
    // No receipt at all.
    let store = Memory::with(DOC, TWO_CLOCK);
    let out = call(&store, &["check", DOC]);
    assert!(out.err.contains("is missing"), "{}", out.err);
}

#[test]
fn a_refused_claim_writes_no_receipt_and_a_foreign_file_is_not_overwritten() {
    let wrong = edit(
        TWO_CLOCK,
        "zext<3>(s.hib) + (if s.c2 then bits<3>(1) else bits<3>(0)))",
        "zext<3>(s.hib))",
    );
    let store = Memory::with(DOC, &wrong);
    let out = call(&store, &["gen", DOC]);
    assert_eq!(out.code, 1);
    assert!(out.err.starts_with("W0818: "), "{}", out.err);
    assert!(!store.files.borrow().contains_key(RECEIPT));

    let store = Memory::with(DOC, TWO_CLOCK);
    store.put(RECEIPT, b"my notes\n");
    let out = call(&store, &["gen", DOC]);
    assert!(out.err.contains("refusing to overwrite"), "{}", out.err);
    assert_eq!(store.get(RECEIPT), b"my notes\n");
}

#[test]
fn a_bad_command_line_or_store_is_reported() {
    let store = Memory::with(DOC, TWO_CLOCK);
    for args in [
        &[][..],
        &["gen"],
        &["prove", DOC],
        &["gen", "dir/two.txt"],
        &["gen", "dir/a b.warrant"],
        &["gen", DOC, "extra"],
    ] {
        assert_eq!(call(&store, args).code, 2, "{args:?}");
    }
    let out = call(&store, &["gen", "no.warrant"]);
    assert!(out.err.contains("no such file"), "{}", out.err);
    for refused in [DOC, RECEIPT] {
        let mut store = Memory::with(DOC, TWO_CLOCK);
        store.refused.push(refused.to_string());
        let out = call(&store, &["gen", DOC]);
        assert!(out.err.starts_with("io: "), "{}", out.err);
    }
    let mut store = Memory::with(DOC, TWO_CLOCK);
    store.read_only = true;
    assert!(call(&store, &["gen", DOC]).err.contains("read only"));
}

#[test]
fn the_receipt_sits_beside_the_document_under_its_stem() {
    for (doc, receipt, stem) in [
        ("a.warrant", "a.receipt", "a"),
        ("x/y/b-1.warrant", "x/y/b-1.receipt", "b-1"),
        ("x\\c_d.warrant", "x\\c_d.receipt", "c_d"),
    ] {
        assert_eq!(receipt_path(doc).unwrap(), (receipt.to_string(), stem));
    }
    assert!(receipt_path("x/.warrant").is_err());
    assert!(check_stem(&"a".repeat(65)).is_err());
    assert!(check_stem("a.b").is_err());
}

#[test]
fn a_document_with_no_claim_or_a_bad_one_has_no_receipt() {
    let limits = DischargeLimits::default();
    let none = "warrant none v1 profile machine\n  model t(a: Bool) -> Bool = a\n";
    let d = generate(none.as_bytes(), "none", &limits).unwrap_err();
    expect(&d, "receipt", &["no `refines` claim"]);
    let d = generate(b"nonsense", "x", &limits).unwrap_err();
    expect(&d, "syntax", &[]);
    assert!(generate(b"", "bad stem", &limits).is_err());
    assert!(verify_receipt(b"nonsense", "x", b"", &limits).is_err());
    // Two claims, in name order.
    let two = format!(
        "{COUNTER}\n  refines again:\n    impl Impl\n    spec Spec\n    abs wire\n    steps 1\n"
    );
    let g = generate(two.as_bytes(), "counter", &limits).unwrap();
    let names: Vec<&str> = g.claims.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["again", "same"]);
    verify_receipt(two.as_bytes(), "counter", g.text.as_bytes(), &limits).unwrap();
}

/// The header and every row name the same document: the bytes that were given.
#[test]
fn every_row_of_a_receipt_names_the_digest_of_the_bytes() {
    for source in [TWO_CLOCK, COUNTER] {
        let sha = coding_adventures_sha256::sha256_hex(source.as_bytes());
        let id = format!("warrant:{sha}");
        let text = generate(source.as_bytes(), "doc", &DischargeLimits::default())
            .unwrap()
            .text;
        // Five header lines, then the rows.
        let rows: Vec<&str> = text.lines().skip(5).collect();
        assert!(rows.len() >= 2, "{text}");
        for row in rows {
            assert!(row.contains(&id), "{row}");
        }
        // No other document is named anywhere.
        for (at, _) in text.match_indices("warrant:") {
            assert!(text[at..].starts_with(&id), "{}", &text[at..]);
        }
    }
}
