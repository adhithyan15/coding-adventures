//! Shared fixtures for the brick-kit tests.
//!
//! The two receipts in `tests/fixtures/` are byte copies of the committed K1b fixtures
//! (`ca-assurance-report/tests/fixtures/brick_cite/receipts/brick-ripple-adder.txt` and
//! `brick-mod3-counter.txt`), real `hw_proof::gen` output: a combinational brick with a
//! miter and an exhaustive row, and a sequential brick with a reset, an invariant, a step and
//! an enumerated step row. They are copied (not read across packages) so this crate's tests
//! depend on nothing outside it; K1b's own tests pin the originals byte for byte.
#![allow(dead_code)]

use brick_kit::{Lock, Registration, Registry};
use hw_proof::brick::{CiteLine, ClaimLine};
use hw_proof::BrickKind;

pub const ADDER: &str = include_str!("../fixtures/ripple-adder.txt");
pub const COUNTER: &str = include_str!("../fixtures/mod3-counter.txt");

/// The `brick-claim` line of a fixture receipt.
pub fn claim_of(text: &str) -> ClaimLine {
    let line = text
        .lines()
        .find(|l| l.starts_with("brick-claim "))
        .expect("a brick-claim line");
    ClaimLine::parse(line).expect("the fixture's claim reads")
}

/// A citation of the fixture's claim from module `module`, relying on `relies` (all of the
/// claim's rows when `None`).
pub fn cite_of(text: &str, module: &str, relies: Option<&[String]>) -> CiteLine {
    let c = claim_of(text);
    CiteLine {
        name: c.name.clone(),
        version: c.version,
        params: c.params.clone(),
        module: module.to_string(),
        module_sha: c.module_sha.clone(),
        claim_sha: c.claim_sha.clone(),
        relies: relies.map_or_else(|| c.requires.clone(), <[String]>::to_vec),
    }
}

pub fn adder_cite() -> CiteLine {
    cite_of(ADDER, "adder4", None)
}

pub fn counter_cite() -> CiteLine {
    cite_of(COUNTER, "mod3_counter", None)
}

/// A lock of the given lines, sorted into canonical order first.
pub fn lock_of(mut lines: Vec<CiteLine>) -> Lock {
    lines.sort_by(|a, b| (&a.name, a.version, &a.params).cmp(&(&b.name, b.version, &b.params)));
    Lock::new(lines).expect("a valid lock")
}

/// The registry that matches the two fixtures.
pub fn registry() -> Registry {
    let mut r = Registry::new();
    r.register(
        Registration::new("ripple-adder", 1, BrickKind::Comb)
            .param_set("width=4", "ripple_adder_w4")
            .param_set("width=2", "ripple_adder_w2"),
    )
    .unwrap();
    r.register(
        Registration::new("mod3-counter", 1, BrickKind::Seq)
            .invariant("inv")
            .param_set("states=3", "mod3_counter_s3"),
    )
    .unwrap();
    r
}

/// The module digests of a chip that holds exactly the modules the lock names, each with the
/// digest the lock pins.
pub fn chip_modules(lock: &Lock) -> impl Fn(&str) -> Option<String> {
    let table: Vec<(String, String)> = lock
        .lines()
        .iter()
        .map(|l| (l.module.clone(), l.module_sha.clone()))
        .collect();
    move |m: &str| table.iter().find(|(n, _)| n == m).map(|(_, s)| s.clone())
}

/// Replace the first occurrence of `from` in `text` with `to`, asserting that it occurs.
pub fn replace_once(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "{from:?} not in the text");
    text.replacen(from, to, 1)
}

/// The words of `line` damaged one position at a time: hostile text at the position, the word
/// deleted, doubled, swapped with its neighbour, and an extra word at the end.
pub fn variants(line: &str) -> std::collections::BTreeSet<String> {
    let words: Vec<&str> = line.split(' ').collect();
    let mut out = std::collections::BTreeSet::new();
    let long = "0".repeat(300);
    let zeros = "0".repeat(64);
    for k in 0..words.len() {
        let upper = words[k].to_uppercase();
        let grown = format!("{}x", words[k]);
        let cut = &words[k][..words[k].len() - 1];
        for g in [
            "",
            "-",
            "Z@",
            "v0",
            "v",
            "v4294967296",
            "v01",
            "\u{fc}n\u{ef}",
            "a\0b",
            "a\tb",
            "a\rb",
            "../..",
            "//",
            "1",
            "01",
            "proved",
            "key=value",
            "a,b",
            ",",
            "a,,b",
            "sha256:",
            "hnlf-sha256:",
            long.as_str(),
            upper.as_str(),
            grown.as_str(),
            cut,
            zeros.as_str(),
            &format!("sha256:{zeros}"),
            &format!("hnlf-sha256:{zeros}"),
        ] {
            let mut w = words.clone();
            w[k] = g;
            out.insert(w.join(" "));
        }
        let mut w = words.clone();
        w.remove(k);
        out.insert(w.join(" "));
        let mut w = words.clone();
        w.insert(k, words[k]);
        out.insert(w.join(" "));
        if k + 1 < words.len() {
            let mut w = words.clone();
            w.swap(k, k + 1);
            out.insert(w.join(" "));
        }
    }
    let mut w = words;
    w.push("x");
    out.insert(w.join(" "));
    out.remove(line);
    out
}
